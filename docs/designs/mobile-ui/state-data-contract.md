# AeroFold 移动屏状态与数据契约（派生视图）

> **定位**：本文件是设计侧派生视图——接口形状以 API 契约 v1.0 为准（`.campaign/evidence/m0/u02-api-contract.md`），状态语义以 SRS §5.4 与 FR-11 为准（`docs/AeroFold-需求规格与技术架构方案.md`）；本文件只登记**移动端增量**，不复制既有内容。
> 消费方：AN-08 UI 实现状态层 + 测试。桌面侧全量状态机见 `docs/designs/web-ui/state-data-contract.md`（收编件）。

## 0. 既有状态机衔接

- 会话状态机（pending/accepted/connecting/relay_verifying/awaiting_consent/transferring/paused/verifying/终态）语义不变，沿 web-ui 同件与 SRS §5.4。
- 移动增量态与既有态的挂接见下章各行「进入条件」列。

## 1. 移动屏状态机契约

| 状态 | 语义 | 进入条件 | UI 呈现 | FR 锚 |
|---|---|---|---|---|
| `share_landing` | 系统分享落地：SEND/SEND_MULTIPLE 深链入发送页文件清单 | 系统分享 intent 到达（FR-11.5）；落位后回 sub-send 清单态 | 分享落地标本段落位确认行（文件数/总大小→发送） | FR-11.5（iOS 对照 FR-11.6） |
| `permission_denied_degraded` | 通知权限拒绝降级：无横幅仍可完整收发 | POST_NOTIFICATIONS 拒绝/撤回（FR-11.8） | 应用内降级横幅；进度应用内可见 | FR-11.8/FR-11.4 |
| `fg_service_notification` | 前台服务持久通知绑定传输 | transferring/paused 且前台服务运行（C24） | 持久通知：进度+取消入口；无权限时降级为应用内进度条 | FR-11.7/FR-11.8 |
| `metered_awaiting_confirm` | 计量网络暂停待确认（含预估流量） | 传输启动前或传输中切入计量网络（FR-11.12） | 计量确认弹窗（WebView DOM 件）：预估流量+继续/取消 | FR-11.12/FR-9.16 |
| `reconnect_debounce` | 网络切换重连去抖：UI 不闪断 | Wi-Fi↔蜂窝切换/连接重建窗（FR-11.10） | 在线态保持显示、不闪断；重连完成后按 FR-6.3 对账 | FR-11.10/FR-11.11 |

## 2. 系统 UI 三件事件映射

| 事件 | 来源 | 迁移 |
|---|---|---|
| SEND/SEND_MULTIPLE intent | 系统分享（系统 UI） | → `share_landing`（落位 sub-send） |
| 权限授予/拒绝 | 系统权限弹窗（系统 UI） | 拒绝 → `permission_denied_degraded`；授予 → 常态 |
| 通知取消入口 | 前台服务通知（系统 UI） | → 终止传输（等效 sub-transfer 取消）；通知本体样式不走 getComputedStyle 对拍 |

> 诚实注：D21 体量阈值裁定中——本契约不含任何体量/缓存上限数字（阈值落定后补行，触发器=移动传输实测批）。
