package candidates

// store.go 单测（plan Task 2 ④，TDD 先红后绿）：Q2 累计上限 24 / 去重键
// type+ip+port 保留首条（R-M1）/ Q7 firstIPv6 一次性标记 / Drop 幂等（§6）/
// Peer 对端语义（Store 记每 session 两 party id，取 map 另一 key）/ 并发 Add
//（-race 面）。纯内存，无 DB 依赖（无 tag 单测）。

import (
	"errors"
	"fmt"
	"sync"
	"testing"
)

// TestStoreAddCap24 累计上限：第 25 条新键 → ErrTooMany，且超限批整批拒绝
// 不落半条（R-I3 同源纪律：拒绝路径零副作用）。
func TestStoreAddCap24(t *testing.T) {
	s := New()
	for i := 0; i < MaxCandidatesPerParty; i++ {
		added, fv, err := s.Add("sess", "a", []Candidate{
			{Type: TypeLAN, IP: fmt.Sprintf("192.168.1.%d", i+10), Port: 5000 + i},
		})
		if err != nil || added != 1 || fv {
			t.Fatalf("Add #%d = (%d, %v, %v), want (1, false, nil)", i+1, added, fv, err)
		}
	}
	// 第 25 条新键 → ErrTooMany（包内 sentinel，HTTP 层 400 映射归 Task 3）
	added, fv, err := s.Add("sess", "a", []Candidate{
		{Type: TypeLAN, IP: "192.168.9.9", Port: 1},
	})
	if !errors.Is(err, ErrTooMany) {
		t.Fatalf("第 25 条 err = %v, want ErrTooMany", err)
	}
	if added != 0 || fv {
		t.Errorf("超限返回 (%d, %v), want (0, false)", added, fv)
	}
	// 整批原子拒绝：已有 24 条，2 新键一批 → ErrTooMany 且零落库
	if _, _, err := s.Add("fresh", "a", genUnique("10.1.", 23)); err != nil {
		t.Fatalf("23 条预载: %v", err)
	}
	added, _, err = s.Add("fresh", "a", genUnique("10.2.", 2))
	if !errors.Is(err, ErrTooMany) || added != 0 {
		t.Fatalf("批超限 = (%d, %v), want (0, ErrTooMany)", added, err)
	}
	if got := len(s.Peer("fresh", "b")); got != 23 {
		t.Errorf("超限批后对端可见 = %d, want 23（零副作用）", got)
	}
	if got := len(s.Peer("sess", "b")); got != MaxCandidatesPerParty {
		t.Errorf("满载后可见 = %d, want 24", got)
	}
	// 上限按 party 隔离：a 满载不影响 b
	if added, _, err := s.Add("sess", "b", genUnique("10.3.", 3)); err != nil || added != 3 {
		t.Fatalf("b party Add = (%d, %v), want (3, nil)", added, err)
	}
}

// TestStoreAddFirstBatchOverCap 首批超限（Ruling 2026-09-22，U-M1-04 Task 3 范围
// 增量）：空 party 直提 25 条新键 → ErrTooMany——上限判定不得因 ps==nil 短路放行
// （held 兜 0；handler 单批 1-24 校验失效或绕过 handler 直调 Store 时仍须拦截），
// 且拒绝路径零副作用（对端可见恒 0）。
func TestStoreAddFirstBatchOverCap(t *testing.T) {
	s := New()
	added, fv, err := s.Add("s", "a", genUnique("10.7.", MaxCandidatesPerParty+1))
	if !errors.Is(err, ErrTooMany) {
		t.Fatalf("首批 %d 条 err = %v, want ErrTooMany", MaxCandidatesPerParty+1, err)
	}
	if added != 0 || fv {
		t.Errorf("超限返回 (%d, %v), want (0, false)", added, fv)
	}
	if got := len(s.Peer("s", "b")); got != 0 {
		t.Errorf("拒绝后对端可见 = %d, want 0（零副作用）", got)
	}
}

// TestStoreDedupKeepsFirst 去重键 = type+ip+port，重复保留首条（R-M1）：
// 同键仅 priority 变化视重复；同 ip 改 type/port 为新键。
func TestStoreDedupKeepsFirst(t *testing.T) {
	s := New()
	first := Candidate{Type: TypeLAN, IP: "10.0.0.1", Port: 5000, Priority: 100}
	if added, _, err := s.Add("s", "a", []Candidate{first}); err != nil || added != 1 {
		t.Fatalf("首报 = (%d, %v), want (1, nil)", added, err)
	}
	dup := Candidate{Type: TypeLAN, IP: "10.0.0.1", Port: 5000, Priority: 999} // 仅 priority 变 → 同键
	added, _, err := s.Add("s", "a", []Candidate{dup})
	if err != nil || added != 0 {
		t.Fatalf("同键重报 = (%d, %v), want (0, nil)", added, err)
	}
	mixed := []Candidate{
		dup, // 同键（批内去重）
		{Type: TypeSrflx, IP: "10.0.0.1", Port: 5000, Priority: 1}, // type 变 → 新键
		{Type: TypeLAN, IP: "10.0.0.1", Port: 5001, Priority: 1},   // port 变 → 新键
	}
	if added, _, err := s.Add("s", "a", mixed); err != nil || added != 2 {
		t.Fatalf("混合批 = (%d, %v), want (2, nil)", added, err)
	}
	peer := s.Peer("s", "b")
	if len(peer) != 3 {
		t.Fatalf("累计 = %d 条, want 3", len(peer))
	}
	if peer[0] != first {
		t.Errorf("首条 = %+v, want %+v（重复保留首条）", peer[0], first)
	}
}

// TestStoreFirstIPv6Once 会话级一次性标记（Q7 口径①修订裁定 2026-09-22：口径①
// = 首次出现有效 ipv6 候选的会话数，per session 恰一次）：任一 party 首报 ipv6
// 触发恰一次，同 session 对端后报不双计；session 间隔离；Drop 重置。
func TestStoreFirstIPv6Once(t *testing.T) {
	s := New()
	if _, fv, err := s.Add("s", "a", []Candidate{{Type: TypeLAN, IP: "192.168.1.1", Port: 1}}); err != nil || fv {
		t.Fatalf("纯 v4 批 fv = %v, want false（err=%v）", fv, err)
	}
	if _, fv, err := s.Add("s", "a", []Candidate{{Type: TypeIPv6, IP: "2606:4700::1111", Port: 1}}); err != nil || !fv {
		t.Fatalf("session 首个 ipv6 fv = %v, want true（err=%v）", fv, err)
	}
	if _, fv, err := s.Add("s", "a", []Candidate{{Type: TypeIPv6, IP: "2606:4700::2222", Port: 1}}); err != nil || fv {
		t.Fatalf("同 party 第二个 ipv6 新键 fv = %v, want false（一次性）", fv)
	}
	// 同键重报（含 ipv6）不改标记
	if added, fv, err := s.Add("s", "a", []Candidate{{Type: TypeIPv6, IP: "2606:4700::1111", Port: 1}}); err != nil || added != 0 || fv {
		t.Fatalf("ipv6 同键重报 = (%d, %v, %v), want (0, false, nil)", added, fv, err)
	}
	// 会话级语义核心：同 session 对端 b 的本 party 首个 ipv6 不再触发（双端都报不双计）
	if _, fv, err := s.Add("s", "b", []Candidate{{Type: TypeIPv6, IP: "2408:8207::1", Port: 1}}); err != nil || fv {
		t.Fatalf("对端 b 首个 ipv6 fv = %v, want false（会话级恰一次）", fv)
	}
	// session 隔离：新 session 首个 ipv6 恰 true，其对端后报不触发
	if _, fv, err := s.Add("s2", "b", []Candidate{{Type: TypeIPv6, IP: "2408:8207::2", Port: 1}}); err != nil || !fv {
		t.Fatalf("s2 session 首个 ipv6 fv = %v, want true", fv)
	}
	if _, fv, err := s.Add("s2", "a", []Candidate{{Type: TypeIPv6, IP: "2408:8207::3", Port: 1}}); err != nil || fv {
		t.Fatalf("s2 对端 a 后报 ipv6 fv = %v, want false（会话级恰一次）", fv)
	}
}

// TestStorePeerReturnsOtherParty Peer 对端语义：返回另一 party 的累计列表
// （按上报序、副本防篡改）；未知 session / 单 party 未满两方 → 空列表。
func TestStorePeerReturnsOtherParty(t *testing.T) {
	s := New()
	aBatch := []Candidate{
		{Type: TypeLAN, IP: "192.168.1.10", Port: 1, Priority: 1},
		{Type: TypeIPv6, IP: "2606:4700::1111", Port: 2, Priority: 2},
	}
	bBatch := []Candidate{{Type: TypeSrflx, IP: "8.8.8.8", Port: 3, Priority: 3}}
	if _, _, err := s.Add("s", "a", aBatch); err != nil {
		t.Fatalf("a Add: %v", err)
	}
	if _, _, err := s.Add("s", "b", bBatch); err != nil {
		t.Fatalf("b Add: %v", err)
	}
	if peer := s.Peer("s", "a"); len(peer) != 1 || peer[0] != bBatch[0] {
		t.Errorf("Peer(a) = %v, want b 的列表", peer)
	}
	if peer := s.Peer("s", "b"); len(peer) != 2 || peer[0] != aBatch[0] || peer[1] != aBatch[1] {
		t.Errorf("Peer(b) = %v, want a 的列表按上报序", peer)
	}
	// 返回副本：改写结果不得污染 Store 内部态
	peer := s.Peer("s", "b")
	peer[0] = Candidate{Type: TypeLAN, IP: "0.0.0.0", Port: 0}
	if again := s.Peer("s", "b"); again[0] != aBatch[0] {
		t.Errorf("Peer 返回非副本，内部态被污染：%+v", again[0])
	}
	// 未知 session / 仅一方上报 → 空列表（GET 全状态可拉、终态 Drop 后返回空的 R-C3 同面）
	if peer := s.Peer("nope", "a"); len(peer) != 0 {
		t.Errorf("未知 session Peer = %v, want 空", peer)
	}
	if peer := s.Peer("solo", "a"); len(peer) != 0 {
		t.Errorf("仅一方 Peer = %v, want 空", peer)
	}
}

// TestStoreDropIdempotent Drop 幂等：清理该 session 全部数据、重复调用与对
// 未知 session 调用均 no-op；清理后同 session 可全新复用（上限重置）。
func TestStoreDropIdempotent(t *testing.T) {
	s := New()
	if _, _, err := s.Add("s", "a", genUnique("10.4.", 5)); err != nil {
		t.Fatalf("Add: %v", err)
	}
	s.Drop("s")
	s.Drop("s") // 幂等：二次调用不 panic
	s.Drop("unknown-session")
	if peer := s.Peer("s", "b"); len(peer) != 0 {
		t.Fatalf("Drop 后 Peer = %v, want 空", peer)
	}
	// 复用：Drop 后上限与 firstIPv6 标记均重置
	if added, fv, err := s.Add("s", "a", []Candidate{
		{Type: TypeIPv6, IP: "2606:4700::1111", Port: 1},
	}); err != nil || added != 1 || !fv {
		t.Fatalf("Drop 后 Add = (%d, %v, %v), want (1, true, nil)", added, fv, err)
	}
}

// TestStoreConcurrentAdd 并发 Add（-race 面）：同 (session, party) 24 goroutine
// 各报 1 新键恰满载全成功；并交错 Peer 读 / 其他 party 写 / 其他 session Drop。
func TestStoreConcurrentAdd(t *testing.T) {
	s := New()
	var wg sync.WaitGroup
	addedTotal := make([]int, MaxCandidatesPerParty)
	for i := 0; i < MaxCandidatesPerParty; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			added, _, err := s.Add("s", "a", []Candidate{
				{Type: TypeLAN, IP: fmt.Sprintf("10.5.0.%d", i+1), Port: 6000 + i},
			})
			if err != nil {
				t.Errorf("并发 Add #%d: %v", i, err)
				return
			}
			addedTotal[i] = added
			// 交错探针：读（Peer）、写（其他 party）、清理（其他 session）
			_ = s.Peer("s", "a")
			_, _, _ = s.Add("s", "b", []Candidate{{Type: TypeLAN, IP: "10.6.0.1", Port: 1}})
			s.Drop("other-session")
		}(i)
	}
	wg.Wait()
	total := 0
	for _, n := range addedTotal {
		total += n
	}
	if total != MaxCandidatesPerParty {
		t.Errorf("并发新增合计 = %d, want 24（键互异须全成功）", total)
	}
	if got := len(s.Peer("s", "b")); got != MaxCandidatesPerParty {
		t.Errorf("并发后 a 累计 = %d, want 24", got)
	}
}

// genUnique 生成 n 条互异 lan 候选（ip 段 + 端口双维错开，测试辅助）。
func genUnique(prefix string, n int) []Candidate {
	batch := make([]Candidate, n)
	for i := range batch {
		batch[i] = Candidate{Type: TypeLAN, IP: fmt.Sprintf("%s%d.%d", prefix, i+1, i+1), Port: 7000 + i}
	}
	return batch
}
