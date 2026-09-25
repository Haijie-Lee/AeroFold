// Package diag 实现 link_checks 链路体检信令持久化（plan §6 diag 段 + §7 diag
// 三时序，Task 1）：发起 = INSERT 五列 + path_results='{}'；上报 = 谓词复检 →
// 配额判定 → 条件 UPDATE（nil/空串字段不更新）；快照 = 只读派生 status/est_seconds。
// IP Check 与 mbps/闭集/JSON 校验归端点层（httpapi，Task 3）——本包只承接已校验值
// （SubmitInput 各字段注释逐字 plan §6），哨兵 ErrQuotaExceeded/ErrNotFound/ErrConflict
// 由 httpapi 映射 429/404/409。
package diag

import (
	"context"
	"crypto/rand"
	"encoding/json"
	"errors"
	"fmt"
	"log/slog"
	"strconv"
	"time"

	"github.com/jackc/pgx/v5"

	"github.com/Haijie-Lee/AeroFold/server/internal/relayquota"
	"github.com/Haijie-Lee/AeroFold/server/internal/store"
)

// 三哨兵（plan §6 逐字）：HTTP 层以 errors.Is 映射——ErrQuotaExceeded →
// QUOTA_EXCEEDED/429、ErrNotFound → SESSION_NOT_FOUND/404、ErrConflict →
// SESSION_STATE_CONFLICT/409（GC1 零新码；session 包三哨兵同构）。
var (
	ErrQuotaExceeded = errors.New("diag: relay probe quota exceeded")
	ErrNotFound      = errors.New("diag: check not found")
	ErrConflict      = errors.New("diag: check already completed")
)

// 常量（plan §5 常量与命名段 = 数值唯一出处，其余一律引用常量名——R-CONTRACT-4）。
const (
	// SRS §8 成本表参数精确积：quick = 10s × 12 Mbps × 2 向 ÷ 8（SRS「≈110 MB/向」
	// 为粗约，取精确积）；deep = 30s × 30 Mbps × 2 向 ÷ 8。
	EstQuickBytes   = 30_000_000
	EstQuickSeconds = 10
	EstDeepBytes    = 225_000_000
	EstDeepSeconds  = 30
	// Q9：2 GiB = 2^31 精确值；24h 滚动窗。
	RelayQuotaBytes = 2_147_483_648
	QuotaWindow     = 24 * time.Hour
	// D17 + SRS :2532 + 契约 :161（GET /diag/policy 响应逐字载体）。
	DefaultProfile          = "quick"
	RelayBaselineDefault    = false
	CellularConfirmRequired = true
)

// Policy GET /diag/policy 响应的服务层投影（plan §6 逐字；端点层零映射转 JSON）。
type Policy struct {
	DefaultProfile          string
	RelayBaselineDefault    bool
	RelayQuotaBytes         int64
	CellularConfirmRequired bool
}

// DefaultPolicy §5 常量纯函数（函数名避让 type Policy——同包重名 = 编译错，plan §6 注）。
func DefaultPolicy() Policy {
	return Policy{
		DefaultProfile:          DefaultProfile,
		RelayBaselineDefault:    RelayBaselineDefault,
		RelayQuotaBytes:         RelayQuotaBytes,
		CellularConfirmRequired: CellularConfirmRequired,
	}
}

// NewCheckID 生成 UUIDv4 字符串（36 字符带连字符；crypto/rand 手写——go.mod 无
// google/uuid，Q7 禁引新依赖）。列型 UUID PRIMARY KEY 的应用侧生成端。
func NewCheckID() (string, error) {
	raw := make([]byte, 16)
	if _, err := rand.Read(raw); err != nil {
		return "", fmt.Errorf("diag: read random: %w", err)
	}
	raw[6] = (raw[6] & 0x0f) | 0x40 // version 位高 4 位置 0100（RFC 4122 §4.1.3）
	raw[8] = (raw[8] & 0x3f) | 0x80 // variant 位高 2 位置 10（RFC 4122 §4.1.1）
	return fmt.Sprintf("%x-%x-%x-%x-%x", raw[0:4], raw[4:6], raw[6:8], raw[8:10], raw[10:16]), nil
}

// EstBytesFor 发起响应的 est 估算（bytes, seconds, ok；unknown profile → false）。
// bytes 随 includeRelay 翻倍（relay 基线双向再测一遍）、seconds 恒 profile 对应值
// 不翻倍（§4.2 est 裁定：relay 基线不延长展示时长）；standard 沿用 quick 参数
// （Q8 Ruling）。
func EstBytesFor(profile string, includeRelay bool) (int64, int, bool) {
	var bytes int64
	var seconds int
	switch profile {
	case "quick", "standard":
		bytes, seconds = EstQuickBytes, EstQuickSeconds
	case "deep":
		bytes, seconds = EstDeepBytes, EstDeepSeconds
	default:
		return 0, 0, false
	}
	if includeRelay {
		bytes *= 2
	}
	return bytes, seconds, true
}

// needConfirm Q14：仅 deep 需蜂窝确认（保守化裁定；§9 断言矩阵消费）。
func needConfirm(profile string) bool { return profile == "deep" }

// statusOf completed 统一谓词（§4.2）：四字段任一非空/非 NULL → "completed" 否则
// "in_progress"。Submit 复检与 Snapshot 派生同式（单一出处，两处口径不漂移）；
// mbps 传 DB 读回的 ::text 串指针、结论传空串归一的 string（NULL → ""）。
func statusOf(uplink, downlink *string, bottleneck, recommendedPath string) string {
	if uplink != nil || downlink != nil || bottleneck != "" || recommendedPath != "" {
		return "completed"
	}
	return "in_progress"
}

// quotaExceeded Q9 谓词：sum24h+incoming > quota 严格大于——恰 100 边界不拒
// （§9 配额断言注入点；负值在端点层已拒，此处不防冲抵）。
func quotaExceeded(sum24h, incoming, quota int64) bool { return sum24h+incoming > quota }

// Service 链路体检服务（对齐 files/session.Service 模式：只持 DB，SQL 直跑 store.Pool）。
// RelayQuota 可选（U-M2-06 T1）：非 nil 时 Submit 提交后并账 relayquota 统一月账
// （C10 核销并入统一账；诊断账与月账独立判定并存——Submit 既有 24h 配额判定不动）；
// nil → 跳过并账（既有单测/既有装配不受影响）。注入点 = main.go diag 装配处，与
// httpapi sessionDeps.RelayQuota 同一实例（R2-A2）。
type Service struct {
	DB         *store.Pool
	RelayQuota *relayquota.Service
}

// NewService 装配入口（main.go Task 3 消费；plan §6 逐字）。
func NewService(db *store.Pool) *Service { return &Service{DB: db} }

// StartInput 发起输入（plan §6 逐字）：profile/peer_device_id 闭集与非空校验、peer
// 存在性（Q16 → 400）均端点层事，本包信任入参。
type StartInput struct {
	Profile              string
	IncludeRelayBaseline bool
	PeerDeviceID         string
}

// StartResult 发起响应投影（plan §6 逐字；端点层零映射转 JSON 201 面）。
type StartResult struct {
	CheckID     string
	EstBytes    int64
	EstSeconds  int
	NeedConfirm bool
}

// Start 落一行体检发起（§7 diag Start 的 Service 半段）：EstBytesFor → NewCheckID →
// INSERT 五列 + path_results='{}'（测量列全部留 NULL、计量列依赖 DEFAULT 0）。
// now 注入 started_at（GC5：测试零 sleep）；include_relay_baseline 不落表（发起
// 响应瞬时值，客户端自存——无列）。
func (s *Service) Start(ctx context.Context, deviceID string, in StartInput, now time.Time) (StartResult, error) {
	estBytes, estSeconds, ok := EstBytesFor(in.Profile, in.IncludeRelayBaseline)
	if !ok {
		// 端点层闭集校验已保证；到达此处属契约破坏（500 级上抛，非 400 面）
		return StartResult{}, fmt.Errorf("diag: unknown profile %q", in.Profile)
	}
	checkID, err := NewCheckID()
	if err != nil {
		return StartResult{}, err
	}
	if _, err := s.DB.Exec(ctx,
		`INSERT INTO link_checks (check_id, device_id, peer_device_id, started_at, profile, path_results)
		 VALUES ($1, $2, $3, $4, $5, '{}')`,
		checkID, deviceID, in.PeerDeviceID, now, in.Profile); err != nil {
		return StartResult{}, err
	}
	return StartResult{
		CheckID:     checkID,
		EstBytes:    estBytes,
		EstSeconds:  estSeconds,
		NeedConfirm: needConfirm(in.Profile),
	}, nil
}

// SubmitInput 上报输入（plan §6 逐字；各字段「空值 = 不更新该列」的三态语义靠
// 指针/空串承载——部分上报合法，测量结论允许只报子集）：
//   - NATType/Bottleneck/RecommendedPath：空串 = 不更新；非空已过端点层闭集校验；
//   - *bool/*int64：nil = 不更新（int64 零值无法表达「不更新」——分段上报二报
//     省略 probe_bytes 时防首报计量被清零）；
//   - mbps：十进制串原串落库（端点层 validateMbps 校验格式+Q15 上界后原串传递，
//     规避浮点精度——pgx 编码面限制见 Submit 内注释）；
//   - PathResults：nil/空 = 不更新（保持发起时 '{}'）；非空已过端点层合法 JSON 校验。
type SubmitInput struct {
	CheckID              string
	NATType              string
	CGNAT                *bool
	MultiLayerNAT        *bool
	UDPOutbound          *bool
	IPv6Present          *bool
	IPv6InboundReachable *bool
	UplinkMbps           *string
	DownlinkMbps         *string
	ProbeBytesUp         *int64
	ProbeBytesDown       *int64
	ProbeBytesViaRelay   *int64
	PathResults          json.RawMessage
	Bottleneck           string
	RecommendedPath      string
}

// Submit 落一次测量上报（§7 diag Submit 的 Service 半段）：事务内行归属复检 →
// completed 谓词复检 → 配额判定 → 条件 UPDATE（nil/空串字段经 COALESCE 保留原值；
// WHERE 重申 completed 谓词即乐观锁）。哨兵映射：行不存在/归属不符 → ErrNotFound、
// 已 completed → ErrConflict、超配额 → ErrQuotaExceeded（不落表）。
func (s *Service) Submit(ctx context.Context, deviceID string, in SubmitInput, now time.Time) error {
	tx, err := s.DB.Begin(ctx)
	if err != nil {
		return err
	}
	defer func() { _ = tx.Rollback(ctx) }()

	// 行归属校验（check_id+device_id，404 面）+ completed 复检投影。mbps 以
	// ::text 读回（NUMERIC → 十进制串；列可空 → NULL 直扫 *string 为 nil）。
	// adopted_by_session（0004 列，U-M2-06 T1 扩读）：会话收养键——并账 relayquota
	// 月账的会话侧幂等键来源（R1-F2：SubmitInput 无 SessionID，禁传空串——空串
	// 会让 PK=("","diag") 全局碰撞）。*string 承接 NULL（未被会话收养 → 跳过并账）；
	// 只读不写：本列写入方属后续单元，禁越界（plan T1 来源钉死）。
	var uplink, downlink, bottleneckCol, recommendedCol *string
	var adoptedBySession *string
	if err := tx.QueryRow(ctx,
		`SELECT uplink_mbps::text, downlink_mbps::text, bottleneck, recommended_path, adopted_by_session
		   FROM link_checks WHERE check_id = $1 AND device_id = $2`,
		in.CheckID, deviceID).Scan(&uplink, &downlink, &bottleneckCol, &recommendedCol, &adoptedBySession); err != nil {
		if errors.Is(err, pgx.ErrNoRows) {
			return ErrNotFound
		}
		return err
	}
	if statusOf(uplink, downlink, strVal(bottleneckCol), strVal(recommendedCol)) == "completed" {
		return fmt.Errorf("%w: check %s already completed", ErrConflict, in.CheckID)
	}

	// 配额判定（Q9）：24h 滚动窗内本设备 via_relay 累计 + 本次上报 > 2 GiB →
	// 429 不落表（§7：ErrQuotaExceeded 先于 UPDATE）；ViaRelay 为 nil 时 incoming 按 0 计
	var sum24h int64
	if err := tx.QueryRow(ctx,
		`SELECT COALESCE(SUM(probe_bytes_via_relay), 0) FROM link_checks
		  WHERE device_id = $1 AND started_at >= $2`,
		deviceID, now.Add(-QuotaWindow)).Scan(&sum24h); err != nil {
		return err
	}
	incoming := int64(0)
	if in.ProbeBytesViaRelay != nil {
		incoming = *in.ProbeBytesViaRelay
	}
	if quotaExceeded(sum24h, incoming, RelayQuotaBytes) {
		return ErrQuotaExceeded
	}

	// 空值归一：空串/nil → SQL NULL，经 COALESCE($n, col) 保留原列值（nil/空串
	// 字段不更新——session.ReportPath 的 COALESCE($4, path_measured_mbps) 现成正解）
	var natTypeVal, bottleneckVal, recommendedVal any
	if in.NATType != "" {
		natTypeVal = in.NATType
	}
	if in.Bottleneck != "" {
		bottleneckVal = in.Bottleneck
	}
	if in.RecommendedPath != "" {
		recommendedVal = in.RecommendedPath
	}
	var cgnat, multiLayerNat, udpOutbound, ipv6Present, ipv6Inbound any
	if in.CGNAT != nil {
		cgnat = *in.CGNAT
	}
	if in.MultiLayerNAT != nil {
		multiLayerNat = *in.MultiLayerNAT
	}
	if in.UDPOutbound != nil {
		udpOutbound = *in.UDPOutbound
	}
	if in.IPv6Present != nil {
		ipv6Present = *in.IPv6Present
	}
	if in.IPv6InboundReachable != nil {
		ipv6Inbound = *in.IPv6InboundReachable
	}
	// pgx v5.11 numeric 编码面只收 float64/int64（pgtype/numeric.go PlanEncode 无
	// string 分支）——mbps 串须 ParseFloat 还原；端点层 validateMbps 已保证数值
	// 形态与 Q15 上界，解析失败属契约破坏按 500 级上抛；FormatFloat 最短往返串
	// 保证 "999999.99" 写 NUMERIC(8,2) 不舍入溢出（session.ReportPath 同坑同解）
	var upVal, downVal any
	if in.UplinkMbps != nil {
		f, perr := strconv.ParseFloat(*in.UplinkMbps, 64)
		if perr != nil {
			return fmt.Errorf("diag: parse uplink_mbps %q: %w", *in.UplinkMbps, perr)
		}
		upVal = f
	}
	if in.DownlinkMbps != nil {
		f, perr := strconv.ParseFloat(*in.DownlinkMbps, 64)
		if perr != nil {
			return fmt.Errorf("diag: parse downlink_mbps %q: %w", *in.DownlinkMbps, perr)
		}
		downVal = f
	}
	var probeUp, probeDown, probeRelay any
	if in.ProbeBytesUp != nil {
		probeUp = *in.ProbeBytesUp
	}
	if in.ProbeBytesDown != nil {
		probeDown = *in.ProbeBytesDown
	}
	if in.ProbeBytesViaRelay != nil {
		probeRelay = *in.ProbeBytesViaRelay
	}
	var pathResults any
	if len(in.PathResults) > 0 {
		pathResults = in.PathResults
	}

	// 条件 UPDATE：WHERE 重申 completed 谓词（四列全 NULL）即乐观锁——并发双上报
	// 恰一落库（session.Transition 判例）；占位符 $1/$2 在 WHERE、$3-$16 在 SET，
	// PG 按编号绑定不依赖文中顺序
	tag, err := tx.Exec(ctx,
		`UPDATE link_checks SET
		        nat_type = COALESCE($3, nat_type),
		        cgnat = COALESCE($4, cgnat),
		        multi_layer_nat = COALESCE($5, multi_layer_nat),
		        udp_outbound = COALESCE($6, udp_outbound),
		        ipv6_present = COALESCE($7, ipv6_present),
		        ipv6_inbound_reachable = COALESCE($8, ipv6_inbound_reachable),
		        uplink_mbps = COALESCE($9, uplink_mbps),
		        downlink_mbps = COALESCE($10, downlink_mbps),
		        probe_bytes_up = COALESCE($11, probe_bytes_up),
		        probe_bytes_down = COALESCE($12, probe_bytes_down),
		        probe_bytes_via_relay = COALESCE($13, probe_bytes_via_relay),
		        path_results = COALESCE($14, path_results),
		        bottleneck = COALESCE($15, bottleneck),
		        recommended_path = COALESCE($16, recommended_path)
		  WHERE check_id = $1 AND device_id = $2
		    AND uplink_mbps IS NULL AND downlink_mbps IS NULL
		    AND bottleneck IS NULL AND recommended_path IS NULL`,
		in.CheckID, deviceID,
		natTypeVal, cgnat, multiLayerNat, udpOutbound, ipv6Present, ipv6Inbound,
		upVal, downVal, probeUp, probeDown, probeRelay, pathResults,
		bottleneckVal, recommendedVal)
	if err != nil {
		return err
	}
	if tag.RowsAffected() == 0 {
		// 条件 UPDATE 0 行：并发败者或行不存在。read committed 下 UPDATE 会等
		// 并发写者提交后才判定，事务内重查必见新版本——据以区分两种错误
		var one int
		if qErr := tx.QueryRow(ctx,
			`SELECT 1 FROM link_checks WHERE check_id = $1 AND device_id = $2`,
			in.CheckID, deviceID).Scan(&one); errors.Is(qErr, pgx.ErrNoRows) {
			return ErrNotFound
		} else if qErr != nil {
			return qErr
		}
		return fmt.Errorf("%w: check %s already completed", ErrConflict, in.CheckID)
	}
	if err := tx.Commit(ctx); err != nil {
		return err
	}
	// 并账统一配额账（U-M2-06 T1，C10 核销并入）：仅 relay 探针字节 >0 且已收养
	// 才 Record——0 字节先占 (session,diag) 幂等键会吸收后续真实上报（C10 并账
	// 系统性归零陷阱）；未收养（NULL）无会话键可挂。事务已提交，记账失败只 warn
	// 不回滚 Submit（少算=安全向，plan T1 逐字）；同会话多 check 首报钉键=少算方向
	//（安全向）。G4：日志不带 sid/device_id 明文。
	if s.RelayQuota != nil && in.ProbeBytesViaRelay != nil && *in.ProbeBytesViaRelay > 0 && adoptedBySession != nil {
		if _, rErr := s.RelayQuota.Record(ctx, deviceID, *adoptedBySession, "diag", *in.ProbeBytesViaRelay, now); rErr != nil {
			slog.Warn("diag submit relay usage record failed", "err", rErr)
		}
	}
	return nil
}

// Snapshot 快照响应投影（plan §6 逐字）：RecommendedPath/Bottleneck/UplinkMbps/
// DownlinkMbps 以 *string 承接（NULL → nil，JSON null——in_progress 态常态呈现）；
// NATType 同 nullable 口径（U-M2-04 补的读投影：未上报列 NULL → nil；无 json tag
// 与全结构体一致——本包是传输无关投影，tag 归 httpapi 响应体）；计量三列 *int64
// 读出恒非 nil（NOT NULL DEFAULT 0）。
type Snapshot struct {
	CheckID            string
	Status             string
	RecommendedPath    *string
	Bottleneck         *string
	UplinkMbps         *string
	DownlinkMbps       *string
	EstSeconds         int
	ProbeBytesUp       *int64
	ProbeBytesDown     *int64
	ProbeBytesViaRelay *int64
	NATType            *string
}

// Snapshot 快照投影（plan §6 逐字）：Status 为 completed 统一谓词派生值（非列），
// EstSeconds 为 EstBytesFor(row.profile, false) 的 seconds（表无 est 列、无 relay
// 标志列）；mbps 以 ::text 读出十进制串（NULL → nil，JSON null——in_progress 态
// 常态呈现）；nat_type 直读可空列（未上报 NULL → nil，U-M2-04 读投影）；计量三列
// NOT NULL DEFAULT 0，读出恒非 nil。
func (s *Service) Snapshot(ctx context.Context, checkID, deviceID string) (Snapshot, error) {
	var sn Snapshot
	var profile string
	if err := s.DB.QueryRow(ctx,
		`SELECT check_id, profile, recommended_path, bottleneck,
		        uplink_mbps::text, downlink_mbps::text,
		        probe_bytes_up, probe_bytes_down, probe_bytes_via_relay, nat_type
		   FROM link_checks WHERE check_id = $1 AND device_id = $2`,
		checkID, deviceID).Scan(
		&sn.CheckID, &profile, &sn.RecommendedPath, &sn.Bottleneck,
		&sn.UplinkMbps, &sn.DownlinkMbps,
		&sn.ProbeBytesUp, &sn.ProbeBytesDown, &sn.ProbeBytesViaRelay, &sn.NATType); err != nil {
		if errors.Is(err, pgx.ErrNoRows) {
			return Snapshot{}, ErrNotFound
		}
		return Snapshot{}, err
	}
	sn.Status = statusOf(sn.UplinkMbps, sn.DownlinkMbps, strVal(sn.Bottleneck), strVal(sn.RecommendedPath))
	// profile 受 DDL CHECK 约束恒在三值闭集内，ok 恒 true；includeRelay=false——
	// est 展示口径与发起时 relay 基线无关（§4.2：seconds 恒 profile 对应值）
	_, sn.EstSeconds, _ = EstBytesFor(profile, false)
	return sn, nil
}

// strVal NULL 归一空串（*string → string；statusOf 结论形参口径）。
func strVal(s *string) string {
	if s != nil {
		return *s
	}
	return ""
}
