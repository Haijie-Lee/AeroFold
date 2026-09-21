# AeroFold 状态机 ↔ 数据契约表

> **收编状态（2026-09-21）**：本文件为**派生视图**——接口形状以 API 契约 v1.0 为准（`.campaign/evidence/m0/u02-api-contract.md`，裁决 R-CONTRACT-1），状态语义以 SRS §5.4 为准。勘误见文内 `> 【收编勘误】` 与 `docs/adr/ADR-0001-ui-contract-alignment.md`。

> 前端建 `state/` 与 `api/` 的唯一依据。状态来源：需求 §5.4；接口：§6.5 REST；事件：§6.6 WebSocket。

> 【收编勘误】本文件头部所引「接口：§6.5 REST；事件：§6.6 WebSocket」的锚点已被取代——API 契约 v1.0 是接口**规范源**（裁决 R-CONTRACT-1），SRS §6.5/§6.6 已降级为摘要（ADR-0001 D2）。

> 图例：⟲=服务端二次校验 ⚡=WS 推送驱动 🖥=UI 主动调用

## 1. 会话状态机全量（§5.4）

| 状态 | 语义 | 进入条件 | UI 呈现 |
|---|---|---|---|
| `pending` | 临时密钥待确认 | 临时密钥配对 | 发送端"等待对方确认"；接收端弹确认框 |
| `accepted` | 固定密钥通过（含白名单+在线） | 密钥对+白名单命中+在线 | 直接进入建链 |
| `connecting` | 并行候选竞速建链 | accepted 后 | "正在尝试直连…" |
| `relay_verifying` | 直连全败→中继候选池短探 | connecting 失败 | 骨架"正在测速…"（非可传输态）|
| `awaiting_consent` | 中继达标但<门槛 | 实测∈[1,5)Mbps | **弹知情确认框** |
| `transferring` | 传输中 | 达标/用户确认 | 进度+速率+链路+带宽标注 |
| `paused` | 暂停/对端掉线/断网 | 用户暂停或 `peer_offline` | "等待对端上线·进度保留" |
| `verifying` | 全部分片到位校验 | 传输完成 | "校验中" |
| `completed`/`rejected`/`failed`/`expired`/`abandoned` | 终态 | — | 结果态 |

## 2. 状态 ↔ 接口/事件映射

| 动作/状态迁移 | REST（§6.5） | WS 事件（§6.6） | UI 绑定字段 | 锚点 |
|---|---|---|---|---|
| 密钥校验·取对端在线态 | `GET /pair/prepare` ⟲ | — | `receiver.online` `need_confirm` | FR-4.6a |
| 固定密钥直投 | `POST /pair` ⟲ | 收端 `transfer.incoming`(仅通知) | `session_id` `receiver_candidates` | FR-3.2 |
| 临时密钥→待确认 | `POST /receive/keys` → code | 收端 `pair.request` | 发送方/IP/文件/总大小 | FR-3.4 |
| 接收端接受/拒绝 | `POST /sessions/{id}/accept` ⚡ | 发端 `pair.accepted` | session→accepted | FR-3.5 |
| 离线点发送被拒 | `409 RECEIVER_OFFLINE` ⟲ | — | 发送按钮回退置灰 | FR-4.6c |
| 对端传输中掉线 | — | ⚡ `transfer.paused{peer_offline}` | 进度锁定不丢 | FR-4.6d |
| 重连双向对账续传 | — | ⚡ `resume.state{contiguous_offset,bitmap_ranges}` | "继续发送/自动续传" | FR-6.3/6.15 |
| 中继降级速率验收 | 引擎内部 | ⚡ 状态→`relay_verifying`→`transferring`/`awaiting_consent` | 实测速率 vs 5/1Mbps | FR-10.2/10.4 |
| 回切（中继运行期重探直连） | 引擎内部 | ⚡ 链路 badge 变更 | 每 120s 重探标记 | FR-10.6 |
| 传输完成 | `POST /sessions/{id}/complete` | ⚡ `transfer.completed`(仅元数据) | 完成态+打开目录 | FR-5.5 |

> 【收编勘误】本表「传输完成」行引用的 `POST /sessions/{id}/complete` 在 API 契约 v1.0 中**不存在**——完成仅由 WS 事件 `transfer.completed` 承载。以契约为准（ADR-0001 D1）。

## 3. 建链/路径（流程 0，§4.1）

- 候选并行竞速：局域网→IPv4 UDP 打洞→IPv4 TCP 打洞→IPv6 机会性→中继；**IPv4 独立保证 100%**（C6）。
- 建链总预算 10s（FR-8.9）；**已有体检 path profile（TTL 30min）则跳过重复探测**（FR-8.5）。
- UI 必显：链路类型 `局域网/IPv4直连/IPv6/P2P打洞/中继兜底` + 实测速率 + **是否占服务端带宽**（FR-8.7）。
- 保活双阈值 15s/判死 30s（RFC7675, FR-8.17）；劣化秒级介入（FR-8.18）。

## 4. 链路体检（FR-9）三层递进

| 层 | 触发 | UI 输入 | 输出绑定 |
|---|---|---|---|
| A 本机画像 | 无对端 <1s | — | NAT类型/双层NAT/UDP出站/IPv6 |
| B 候选连通 | 需对端在线 3-10s | 逐条可达/RTT/打洞耗时 | 路径表 |
| C 双向带宽 | 每向10-35s | 分桶0-5/5-15/15-30s 衰减 | 速率+瓶颈+预计耗时 |
- 须同测**中继速率**作回退验收依据（FR-9.8）；明示流量成本、蜂窝深档二次确认（FR-9.11/NFR-2.9）。

## 5. 密钥体系数据（§6.1）

- 固定密钥 `AF-` 26 字符 Crockford Base32，Argon2id 哈希，**仅生成时展示一次**；免确认四条件=全局开+未吊销+**白名单(强制)**+对端在线。
- 临时密钥 8 字符 `AF7K-2M9Q`，TTL 600s 可调，**倒计时自动轮换**(≤120s)+ grace 120s + 手动刷新(宽限0/立即失效)；有 pending/进行中会话时**暂停轮换**（C1/FR-3.6）。
- 白名单绑定设备公钥指纹（非名称/IP）；非白名单降级为人工确认而非拒绝（C2）。

## 6. UI 组件 ↔ 后端边界（§5.2）
UI **不碰**文件读写/打洞/加密；这些在 Rust 引擎。UI 只渲染状态、发起 command、订阅 event、展示实测值。传输历史/接收目录/镜像缓存等本地态由 Agent 持久化（SQLite）。
