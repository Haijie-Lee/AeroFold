// Package candidates 实现连接候选的进程内存储与幽灵地址过滤（U-M1-04 Task 2，
// plan §3 Q1/Q2/Q6 + §6 签名段）：Trickle 语义下 per (session, party) 累计去重
// 缓存（上限 MaxCandidatesPerParty=24）与服务端侧 AC-26 幽灵过滤。进程内形态
// 局限（重启丢失、多实例不可用）与挂起⑨同源登记——候选是瞬态转发数据，客户端
// Trickle 会重报；会话终态由 sweeper 调 Drop 清理（Task 4 接线）。
package candidates

import (
	"errors"
	"fmt"
	"sync"
)

// MaxCandidatesPerParty per (session, party) 累计候选上限（plan §3 Q2；数值
// SRS FR-8.16 :324 与 config :2452 candidate_max_count=24 双证）。唯一出处
// 登记于本包（plan §5 写 httpapi/candidates.go，因 Store.Add 须内聚执行累计
// 上限且 httpapi→candidates 的依赖方向不可逆，Task 3 handler 的单批 1-24
// 校验引用本常量保持单一事实源）。
const MaxCandidatesPerParty = 24

// ErrTooMany 累计超限 sentinel（包内错误；handler 层映射 400 VALIDATION_FAILED
// ——GC1 零新错误码，本码不出包进 HTTP 面）。
var ErrTooMany = errors.New("candidates: too many per party")

// 候选 type 四值闭集（SRS :1901/:2116 逐字；shape 校验归 Task 3 handler——
// Q10 两级分离，本包只消费已过 shape 校验的输入）。
const (
	TypeLAN   = "lan"
	TypeSrflx = "ipv4_srflx"
	TypeIPv6  = "ipv6"
	TypeRelay = "relay"
)

// Candidate 单条连接候选（plan §6 逐字形状）。json 标签 = connect.candidates
// WS 载荷与 GET candidates 响应键名逐字（Q9），Task 3 handler 直接复用免二次
// 映射。ProbePort = 体检探针端口（PC-02 C1 可选扩列）：omitempty 使 0（缺席）
// 不序列化——既有载荷线格式零变化（转发/存储零语义变），域校验归 handler shape
// 面（本包只消费已过校验的输入，Q10 两级分离同源）。
type Candidate struct {
	Type      string `json:"type"`
	IP        string `json:"ip"`
	Port      int    `json:"port"`
	Priority  uint32 `json:"priority"`
	ProbePort int    `json:"probe_port,omitempty"`
}

// candKey 去重键（R-M1：type+ip+port，priority 不参与——重报仅变 priority 视
// 重复，保留首条）。结构体键免分隔符歧义（IPv6 字面值含冒号）。
type candKey struct {
	typ, ip string
	port    int
}

func (c Candidate) key() candKey { return candKey{c.Type, c.IP, c.Port} }

// partyState 单 party 累计态（list 按上报序；seen 去重键集合）。
type partyState struct {
	list []Candidate
	seen map[candKey]bool
}

// Store 候选进程内存储（Q1：map + RWMutex；每 session 记两个 party id，Peer
// 取另一 key——Store 不感知 sender/receiver 角色，由调用方传入）。sawIPv6 为
// 会话级 firstIPv6 一次性标记（Q7 口径①「首次出现有效 ipv6 候选的会话数」
// 修订裁定 2026-09-22：per session 恰一次，双端都报不双计）。
type Store struct {
	mu       sync.RWMutex
	sessions map[string]map[string]*partyState // sessionID -> partyID -> 累计态
	sawIPv6  map[string]bool                   // sessionID -> ipv6 已首现
}

// New 建空 Store（plan §6 签名逐字）。
func New() *Store {
	return &Store{
		sessions: make(map[string]map[string]*partyState),
		sawIPv6:  make(map[string]bool),
	}
}

// Add 累计落一批候选（Trickle 批）：批内与跨批按 candKey 去重保留首条，返回
// 新增条数；该 session 任一 party 首次新增 type=ipv6 条目时 firstIPv6 恰 true
// 一次（Q7 口径①会话级——双端都报不双计，handler 据此 CountIPv6CandidateSession）。
// 累计超限（已有 + 本批新键 > MaxCandidatesPerParty）→ ErrTooMany 整批拒绝零
// 副作用（R-I3 同源纪律：拒绝路径不落半批）。前置=批已过 shape 校验与 Filter。
func (s *Store) Add(sessionID, partyID string, batch []Candidate) (added int, firstIPv6 bool, err error) {
	s.mu.Lock()
	defer s.mu.Unlock()

	parties := s.sessions[sessionID] // 对 nil map 读索引合法
	var ps *partyState
	if parties != nil {
		ps = parties[partyID]
	}

	// 先算本批新键集合再做上限判定/写入：ErrTooMany 时不动任何状态
	fresh := make([]Candidate, 0, len(batch))
	var batchSeen map[candKey]bool
	for _, c := range batch {
		k := c.key()
		if ps != nil && ps.seen[k] {
			continue
		}
		if batchSeen[k] { // 批内重复同样保留首条
			continue
		}
		if batchSeen == nil {
			batchSeen = make(map[candKey]bool, len(batch))
		}
		batchSeen[k] = true
		fresh = append(fresh, c)
	}
	if len(fresh) == 0 {
		return 0, false, nil
	}
	// 上限判定不做 ps==nil 短路（Ruling 2026-09-22，U-M1-04 Task 3 范围增量）：
	// held 兜 0——首批即超限同样整批拒绝，防 handler 单批校验失效时 Store 层失守
	held := 0
	if ps != nil {
		held = len(ps.list)
	}
	if held+len(fresh) > MaxCandidatesPerParty {
		// 错误消息不含候选值（Q6 slog 红线同源：地址不入日志面）
		return 0, false, fmt.Errorf("%w: held %d + batch %d > cap %d",
			ErrTooMany, held, len(fresh), MaxCandidatesPerParty)
	}

	if ps == nil {
		ps = &partyState{seen: make(map[candKey]bool, MaxCandidatesPerParty)}
		if parties == nil {
			parties = make(map[string]*partyState, 2)
			s.sessions[sessionID] = parties
		}
		parties[partyID] = ps
	}
	ps.list = append(ps.list, fresh...)
	for _, c := range fresh {
		ps.seen[c.key()] = true
	}
	// 会话级一次性标记先查后置：任一 party 先报均只触发一次（检查 fresh 而非
	// batch——重报的重复 ipv6 条目首存时标记必已置位，二者可观测行为等价）；
	// 位于上限判定之后，ErrTooMany 拒绝路径不触发标记（零副作用）
	if !s.sawIPv6[sessionID] {
		for _, c := range fresh {
			if c.Type == TypeIPv6 {
				s.sawIPv6[sessionID] = true
				firstIPv6 = true
				break
			}
		}
	}
	return len(fresh), firstIPv6, nil
}

// Peer 返回对方 party 的累计候选列表（按上报序去重；Q9 对端语义）。未知
// session 或对端尚未上报 → 空列表（GET 全状态可拉、Drop 后返回空——R-C3 一致
// 面）。返回副本，调用方改写不污染内部态。
func (s *Store) Peer(sessionID, partyID string) []Candidate {
	s.mu.RLock()
	defer s.mu.RUnlock()
	for id, ps := range s.sessions[sessionID] {
		if id != partyID {
			out := make([]Candidate, len(ps.list))
			copy(out, ps.list)
			return out
		}
	}
	return []Candidate{}
}

// Drop 清除该 session 全部候选数据（终态清理，§7 时序 5，Task 4 sweeper 接
// 线）。delete 对不存在的键为 no-op，天然幂等；firstIPv6 标记随 session 一并
// 清理（Drop 后同 session id 复用语义全新）。
func (s *Store) Drop(sessionID string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	delete(s.sessions, sessionID)
	delete(s.sawIPv6, sessionID)
}
