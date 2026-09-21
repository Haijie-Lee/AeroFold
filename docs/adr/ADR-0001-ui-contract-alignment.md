# ADR-0001 — UI 设计交付物与工程契约的对齐裁定

## 状态

已定案 2026-09-21

## 背景

2026-09-21 收编外部工具产出的 AeroFold Web UI 设计交付物（6 文件），入位 `docs/designs/web-ui/`。收编前源目录为 `aerofold-ui-handoff/`，收编后该目录已删除（非 git 环境，移动不可逆）。以下 6 组 `源 → 目标` 路径为本次移动的追溯依据：

| 源（收编前） | 目标（收编后） |
|---|---|
| `aerofold-ui-handoff/hifi.html` | `docs/designs/web-ui/hifi.html` |
| `aerofold-ui-handoff/index.html` | `docs/designs/web-ui/index.html` |
| `aerofold-ui-handoff/handoff/design-tokens.css` | `docs/designs/web-ui/design-tokens.css` |
| `aerofold-ui-handoff/handoff/design-tokens.json` | `docs/designs/web-ui/design-tokens.json` |
| `aerofold-ui-handoff/handoff/frontend-handoff.md` | `docs/designs/web-ui/frontend-handoff.md` |
| `aerofold-ui-handoff/handoff/state-data-contract.md` | `docs/designs/web-ui/state-data-contract.md` |

设计交付物与工程既有权威文档之间存在 9 处冲突或需用户拍板的点位。**权威基线**：API 契约 v1.0（`.campaign/evidence/m0/u02-api-contract.md`，裁决 `R-CONTRACT-1` 定其为接口规范源，SRS §6.5/§6.6 降级为摘要）；SRS v0.7（`docs/AeroFold-需求规格与技术架构方案.md`；本次收编已同步升至 **v0.8**）为需求基线。设计交付物是**派生视图**，冲突时以上述两者为准；但设计新引入的规格（SRS 未覆盖者）经用户 2026-09-21 裁定后**已补入 SRS §0.4 的 C12–C16**。

裁定原则：**机械冲突 = 设计让位权威文档；新增规格 = 采纳设计并回写 SRS；用户已预裁项 = 解冻确认。**

## 裁定矩阵

| # | 点位 | 类型 | 裁定 | 依据（原文位置 + § 锚点） |
|---|---|---|---|---|
| D1 | `state-data-contract.md` §2「传输完成」行引用 `POST /sessions/{id}/complete` | 机械 | **设计让位**（该端点契约中不存在） | `u02-api-contract.md` §3.6 全量端点表无此项；完成由 `transfer.completed`（同文件收编前基线 :209，§4.2 事件表）承载 |
| D2 | `state-data-contract.md` 头部「接口：§6.5 REST；事件：§6.6 WebSocket」 | 机械 | **改锚点为 API 契约 v1.0** | `u02-api-contract.md` 收编前基线 :4 + :218（§5 定版裁决记录）`R-CONTRACT-1`：§6.5/§6.6 已降级为摘要 |
| D3 | `frontend-handoff.md` §1 建议 `state/`（xstate 或 reducer） | 机械 | **以 SRS 为准 = Zustand** | SRS §6.7 技术栈清单（收编前基线 :2126）；SRS 侧无修订动作（本就是权威） |
| D4 | `frontend-handoff.md` §4「无障碍（需求 §5.3）」 | 机械 + 用户 | 锚点错误（SRS §5.3 实为「关键流程」）；SRS 全文无无障碍需求 → 锚点改为新 **NFR-6.2**。**注意：无障碍规格系设计侧补入，用户未逐字确认**——若用户否认，则 C16 / NFR-6.2 一并撤销 | SRS §5.3（收编前基线 :1490）；`grep -cE "无障碍\|WCAG\|对比度"` = 0（**收编前基线**；T5 补入 C16/NFR-6.2 后该计数已非 0，此为历史取证） |
| D5 | `MirrorCacheSetting` 镜像备份缓存 | 用户 | **采纳设计原样**（非可选开关；含清理策略与「空间不足暂停新会话、不自动降级为无缓存续传」） | 用户 2026-09-21 裁定；设计原文 `index.html` §镜像备份缓存（收编前基线 :764-783） |
| D6 | 主题预设 `["NHS Blue (light)","Dark Clinical","High Contrast"]` | 用户 | **全部采纳**（暗色必须保留） | 用户 2026-09-21 裁定；`design-tokens.json` 收编前基线 :49 |
| D7 | `FixedKeySlotTable`「5 槽位」 | 用户 | **采纳 5 槽位** | 用户 2026-09-21 裁定；`frontend-handoff.md` §2 接收端组件表（收编前基线 :71）、`index.html` §固定密钥槽位管理（收编前基线 :896-925） |
| D8 | Q10（临时密钥自动刷新默认开启）设计已预裁 | 用户 | **解冻 → 确认默认开启** | 用户 2026-09-21 裁定；SRS §3.4 Q 表 Q10 行（收编前基线 :410）状态列原为「待定」 |
| D9 | SRS §6.7 定 Tailwind + Radix Primitives，handoff 未体现 Radix | 设计车道内 | **登记接受**（tokens 可转 Tailwind，不冲突） | SRS §6.7（收编前基线 :2127）；`frontend-handoff.md` §1 建议目录 `components/ui/`（收编前基线 :43，无 Radix 提及） |

## 被否方案与理由

1. **提炼-焚毁路线**（把设计交付物提炼成一份「工程版设计说明」后删除原物）。
   否决理由：设计原物含大量未提炼的交互细节与视觉契约（`design-tokens.css/json` 是组件层唯一色值来源），提炼必然丢失；且非 git 环境下删除不可逆，无追溯手段。原文保留 + 勘误标注可同时保真与纠偏。
   复活条件：若 M2 前端实现完成后确认原物已无参照价值，可另起 ADR 走删除流程。

2. **campaign `ingest-forge` 全程收编**（把 6 文件作为 campaign 工件收入 `.campaign/`，由 campaign 体系管理）。
   否决理由：`.campaign/` 是 M0 程序的过程工件区，语义为「证据/工件」；设计交付物是**长期设计资产**，生命周期长于任何单个 milestone。收入过程区会导致 M0 归档时资产被一并冻结。经 deep-probe 双轨对照，挑战案（收入 `docs/designs/`）胜出。
   复活条件：若工程改以 campaign 工件区为文档主体系（见「重审条件」第 2 条）。

3. **立即落地前端工程**（本轮直接把 `hifi.html` 转写为 React 组件）。
   否决理由：用户裁定本轮融合深度 = **B（先收编登记，编码留 M2）**；且 M1（服务端骨架）无 UI 依赖，抢跑会造成契约未定（API 契约 v1.0 刚定版）下的返工。
   复活条件：M2 里程碑启动且 API 契约 v1.0 冻结。

## 重审条件

1. **若 M2 确认不再需要 html 参照**（前端已按 tokens + handoff 说明重建完成，原型不再被查阅）→ 重审本 ADR 的「原文保留不删」裁定，考虑归档或删除 `hifi.html` / `index.html`。
2. **若工程改以 campaign 工件区为文档主体系**（`docs/` 不再是文档主体系）→ 重审 D1–D9 的落点，`docs/designs/web-ui/` 的资产需随迁。
3. **若 M1 部署完成**（服务端骨架上线，API 契约 v1.0 进入实测校验）→ 重审 D1/D2 的「契约优先」裁定：若实测发现契约本身需要修订，本 ADR 的接口裁定须同步复核。
