// Package reconcile — U-UI-02 契约对账门（T5）。
//
// registry.go：mock 端点/事件注册表——REST 14 IMPL + 18 EXCLUDED、WS 21 IMPL +
// 10 EXCLUDED、MOCK-ONLY 清单。理由逐字按 U-UI-02 plan T5（docs/plans/
// 2026-09-25-uui-02-mock-contract-reconcile-plan.md；2026-09-26 U-M2-08 T1 补 relay-usage
// 两 EXCLUDED 行对齐 main 契约 32 行）；契约权威 = docs/api/contract-v1.md 只读。
package reconcile

// restEntry — REST 注册行：Impl=true 为 mock 实现（T1-T4 已落地）；false 为排除项（Reason 必填）。
type restEntry struct {
	Method string
	Path   string
	Impl   bool
	Reason string
}

// wsEntry — WS 事件注册行。
type wsEntry struct {
	Name   string
	Impl   bool
	Reason string
}

// restRegistry — REST 全量 32 行逐行注册（IMPL 14 + EXCLUDED 18）。
var restRegistry = []restEntry{
	// ── IMPL 14（T1 health/devices 族、T2 pair 族、T3 sessions 族）──
	{Method: "GET", Path: "/health", Impl: true},
	{Method: "POST", Path: "/devices/register", Impl: true},
	{Method: "GET", Path: "/devices/me", Impl: true},
	{Method: "GET", Path: "/devices/{id}/presence", Impl: true},
	{Method: "POST", Path: "/pair/prepare", Impl: true},
	{Method: "POST", Path: "/pair", Impl: true},
	{Method: "GET", Path: "/sessions/{id}", Impl: true},
	{Method: "POST", Path: "/sessions/{id}/accept", Impl: true},
	{Method: "POST", Path: "/sessions/{id}/reject", Impl: true},
	{Method: "POST", Path: "/sessions/{id}/candidates", Impl: true},
	{Method: "GET", Path: "/sessions/{id}/candidates", Impl: true},
	{Method: "POST", Path: "/sessions/{id}/path", Impl: true},
	{Method: "POST", Path: "/sessions/{id}/resume-state", Impl: true},
	{Method: "POST", Path: "/sessions/{id}/files", Impl: true},
	// ── EXCLUDED 18 ──
	{Method: "POST", Path: "/receive/keys", Reason: "接收端域，发送端 UI 不消费"},
	{Method: "GET", Path: "/receive/keys", Reason: "接收端域，发送端 UI 不消费"},
	{Method: "POST", Path: "/receive/keys/{id}/rotate", Reason: "接收端域，发送端 UI 不消费"},
	{Method: "DELETE", Path: "/receive/keys/{id}", Reason: "接收端域，发送端 UI 不消费"},
	{Method: "GET", Path: "/allowlist", Reason: "接收端域"},
	{Method: "POST", Path: "/allowlist", Reason: "接收端域"},
	{Method: "DELETE", Path: "/allowlist/{sender_device_id}", Reason: "接收端域"},
	{Method: "GET", Path: "/stun/credentials", Reason: "引擎面（可选），UI 不消费"},
	// U-M2-08 T1（2026-09-26）：main 契约 §3.6 relay-usage 两行（U-M2-06 新增），mock 按 EXCLUDED 对账
	{Method: "POST", Path: "/sessions/{id}/relay-usage", Reason: "mock 无账务面实现，U-M2-06 新增端点"},
	{Method: "GET", Path: "/sessions/{id}/relay-usage", Reason: "mock 无账务面实现，U-M2-06 新增端点"},
	{Method: "PATCH", Path: "/uploads/{upload_id}", Reason: "引擎数据面（降级传输），UI 只消费降级确认态"},
	{Method: "HEAD", Path: "/uploads/{upload_id}", Reason: "引擎数据面（降级传输），UI 只消费降级确认态"},
	{Method: "DELETE", Path: "/uploads/{upload_id}", Reason: "引擎数据面（降级传输），UI 只消费降级确认态"},
	{Method: "GET", Path: "/downloads/{file_id}", Reason: "引擎数据面（降级传输），UI 只消费降级确认态"},
	{Method: "GET", Path: "/history", Reason: "MVP 三屏无历史视图"},
	{Method: "POST", Path: "/diag/checks", Reason: "体检 REST 入口，发送屏 MVP 消费 WS 事件面"},
	{Method: "GET", Path: "/diag/checks/{id}", Reason: "体检 REST 入口，发送屏 MVP 消费 WS 事件面"},
	{Method: "GET", Path: "/diag/policy", Reason: "体检 REST 入口，发送屏 MVP 消费 WS 事件面"},
}

// wsRegistry — WS 全量 31 行逐行注册（IMPL 21 + EXCLUDED 10）。
// IMPL 侧 dev 简化照旧：心跳/补发窗不执法等差异在报告注记层表达，不降桶。
var wsRegistry = []wsEntry{
	// ── IMPL 21 ──
	{Name: "device.online", Impl: true},
	{Name: "device.presence", Impl: true},
	{Name: "pair.accepted", Impl: true},
	{Name: "pair.rejected", Impl: true},
	{Name: "pair.timeout", Impl: true},
	{Name: "connect.candidates", Impl: true},
	{Name: "connect.progress", Impl: true},
	{Name: "connect.established", Impl: true},
	{Name: "connect.failed", Impl: true},
	{Name: "path.changed", Impl: true},
	{Name: "fallback.pool_probed", Impl: true},
	{Name: "fallback.verifying", Impl: true},
	{Name: "fallback.verdict", Impl: true},
	{Name: "fallback.node_switched", Impl: true},
	{Name: "path.failback", Impl: true},
	{Name: "degrade.narrative", Impl: true},
	{Name: "transfer.progress", Impl: true},
	{Name: "transfer.paused", Impl: true},
	{Name: "resume.state", Impl: true},
	{Name: "transfer.completed", Impl: true},
	{Name: "transfer.failed", Impl: true},
	// ── EXCLUDED 10 ──
	{Name: "pair.request", Reason: "C→R 接收端推送，mock 无接收端客户端"},
	{Name: "transfer.incoming", Reason: "C→R 接收端推送，mock 无接收端客户端"},
	{Name: "diag.started", Reason: "体检族"},
	{Name: "diag.layer", Reason: "体检族"},
	{Name: "diag.path_result", Reason: "体检族"},
	{Name: "diag.completed", Reason: "体检族"},
	{Name: "diag.failed", Reason: "体检族"},
	{Name: "diag.profile_invalidated", Reason: "体检族"},
	{Name: "key.revoked", Reason: "接收端密钥域"},
	{Name: "key.rotated", Reason: "接收端密钥域"},
}

// mockOnlyRegistry — MOCK-ONLY 清单：非契约面的 dev 控制机制（报告单列，不入对账桶）。
var mockOnlyRegistry = []string{
	"POST /__mock/receiver/online — 接收端在线切换（含 device.presence 广播触发）",
	"POST /__mock/scenario — 场景驱动：happy/degraded/resume/reject/timeout",
	"POST /__mock/consent — 降级确认决策注入（U-UI-03 确认 UI 的 dev 接缝）",
	"GET /__mock/state — 全量内存态 JSON dump",
	"WS device.auth — 首帧 Ed25519 挑战-响应鉴权机制（契约 §4.1 形态的 mock 落地，非独立事件）",
}
