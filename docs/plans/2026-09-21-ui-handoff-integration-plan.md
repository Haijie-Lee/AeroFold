# Plan — AeroFold UI 交付包收编 + SRS 增量修订

> 定级 **L** ｜ 引擎路径 **exec-forge**（非代码主导 + 无 git）｜ 起草 2026-09-21 ｜ **v3：轮 1（31 条）+ 轮 2（16 条）审查修复 + 工序 3.5 准出闸口（9 条）全部回写完毕**
> 任务台账：`.caliber/exec/2026-09-21-ui-handoff-integration-plan/progress.md`
> 审查审计：`.caliber/review-logs/2026-09-21-ui-handoff-integration-plan.md`

---

## 1. 对齐快照（deep-probe 阶段 1 产物）

**目标重推**：把 `aerofold-ui-handoff/` 从「游离于工程外的文件集」变成「工程内权威设计资产」——分歧清零、归口唯一、M2 实现有唯一依据；**本阶段只收编与裁定，不写产品代码**。

**道层条款**
- 价值排序：① 分歧清零 > ② 单一长期治理 > ③ 轻量不阻塞 M1 关键路径
- 不可妥协项：模糊/新增需求不代写（必须可追溯到用户裁定）；API 契约 v1.0 与 SRS v0.7 是权威基线；设计资产必须可追溯到原始交付物
- 失败的形状：收编"完成"但分歧未裁定 / 两套文档治理并存漂移 / M2 开工时设计基线已失真

**开放决策点+方案选定记录**
- 方案选定：**宪法路径收编**（挑战案 A 胜出，主轨 ingest-forge 段被否）——依据 `docs/README.md` §2 末行已预留 `designs/` 类别（宪法本意路径），且 campaign 工件区七类枚举与 docs/ 分类不同名会致并行漂移
- 双轨对照结果：收敛点 4；分歧点 4 条全部裁定采纳挑战案；借鉴点 5（原位勘误双写 / sha256 清单 / 三分流 / 删除测试 / `designs/` 预留事实）
- 裁定矩阵 9 项：见 ADR-0001（T3 产出）

**挂起项（带触发器）**
| 项 | 时间 | 否决理由 | 复活条件 |
|---|---|---|---|
| 提炼-焚毁路线 | 2026-09-21 | 102KB 活参照无法无损提炼；代写风险；非 git 不可逆 | M2 确认不再需要 html 作逐组件参照 |
| campaign ingest-forge 全程收编 | 2026-09-21 | 七类枚举与 docs/ 分类不同名 → 并行漂移；执行层/文档层错层 | 工程决定把 campaign 工件区立为文档主体系 |
| 立即落地前端工程 | 2026-09-21 | 用户裁定 B：不阻塞 M1 关键路径 | M1 中继部署完成、后端可 curl 跑通后 |

**前提清单**
1. 用户接受"视觉/交互车道内"的设计决策由工程登记式接受（不逐条问用户）
2. 裁定矩阵按"清单可扩张"设计（复核已从 4 项扩到 9 项）
3. 非 git 环境下移动以「复制 → sha256 校验 → 删原」执行，源/目标路径全记入 ADR
4. `hifi.html`/`index.html` 按交付方自声明（`frontend-handoff.md` §0 末「静态原型不是生产代码……不要直接搬运」）豁免逐行核查

---

## 2. Global Constraints

- **非 git 仓库**：本次完成后用户才 `git init`（T8）。任何删除动作前必须 sha256 校验通过；回滚 = 反向移动 + 文本回退。
- **权威基线**：API 契约 v1.0（`.campaign/evidence/m0/u02-api-contract.md`，裁决 `R-CONTRACT-1`：本文档为接口规范源，SRS §6.5/§6.6 **降级为摘要**）；SRS v0.7（`docs/AeroFold-需求规格与技术架构方案.md`）是需求基线。
- **不代写需求**：所有新增/变更需求必须可追溯到用户 2026-09-21 裁定。
- **原文保留不删（仅对收编原物，即 T4）**：对 `docs/designs/web-ui/` 下两份收编文档的勘误只**追加**标注，不改写被勘误的原文。**活文档（宪法 `docs/README.md`、SRS）的修订不受此约束**，按各任务步骤的「整行替换/改写」执行。
- **行号引用纪律**：本 plan 中所有 `文件:行号` 引用均以 **2026-09-21 收编前基线**为准；执行后行号会漂移，故 ADR 中每条裁定**必须同时给出 § 级锚点**（宪法 `docs/README.md` §5「行号引用失效即删行号」）。
- **引用纪律**：一律相对路径；搬迁后旧路径残留 = 0（白名单见 T6）。
- **字符级纪律（en dash）**：本 plan 的 `C1–C11`、`C12–C16`、`NFR-6.1–6.2` 等区间用 **en dash（U+2013 `–`）**，与日期里的普通连字符 `-` 不同形。`grep` 断言逐字匹配——把 `C1–C11` 敲成 `C1-C11` 会让「残留 = 0」的断言**假绿**（真残留仍在）。编辑时**从本 plan 复制粘贴**，勿手敲。
- **执行环境**：Windows + Git Bash；本机 `grep` 实为 **ugrep 7.8.4 WIN64**（实测），输出路径为**反斜杠**。**所有含前导斜杠的 grep 必须 `MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*'`**（实测假阴性）；比对路径前须把 `\` 归一为 `/`。
- **不阻塞 M1**：收编是文档事件；M1（服务端骨架）无 UI 依赖，两者无文件交集。

---

## 3. Review Focus

spec 隐含但无任务验证覆盖的输入类/失效模式（最可能伤真实用户者在前）：

1. **MSYS 路径转换 + ugrep 反斜杠**：含 `/xxx` 的 grep 未禁转换 → 假阴性；路径未归一 → 白名单比对假红。T6 必须显式禁转换 + 归一后比对。
2. **残留 grep 自伤**：实测 `aerofold-ui-handoff` 全仓仅存于两处——`docs/plans/`（本 plan）与 `.file-hygiene/scan-*.json`（机器快照）。T3 产出的 ADR 与 T2 产出的 README 亦会含该串（溯源/被否方案叙述）→ 必须 `--exclude-dir` 机器目录 + 显式白名单，否则完美执行下假红。
3. **移动中断**：6 文件「复制→校验→删原」中途失败 → 双份或缺失。必须逐文件 sha256 比对通过后才删原，任一失败即停并报告。
4. **SRS 编号冲突与分组归属**：§3.2 **不是单一 FR 表**，是 `#### FR-N` 十个分组子表（实测 :183/:194/:203/:224/:244/:259/:280/:288/:312/:338）——新增 FR 必须落**对应分组子表尾**，落错组而 grep 仍通过 = 静默产出结构错误的权威文档。
5. **NFR 类别↔编号段 1:1 约定**：实测 §3.3 中 平台兼容=NFR-1.x、性能=NFR-2.x、可靠性=3.x、安全=4.x、可运维=5.x，无例外 → 新增 NFR 不得塞进 `NFR-2.x`（详见 T5 与 §9 裁定门 F5）。
6. **无障碍需求归属**：用户确认了"接受视觉设计里的新的规格"，但**未逐字确认无障碍**（其锚点 `§5.3` 还是错的——SRS §5.3 实为「关键流程」）。按 R6 处置。

---

## 4. 契约矩阵

跨任务契约。**本表的「值」列是各任务正文中必须逐字出现的字符串**（凡写进文件的行内容、路径、编号、断言期望值）；各任务 Interfaces 块是散文概述，**与「值」列不是逐字关系**——冲突时以「值」列为准：

| 契约项 | 值 | 定义处 |
|---|---|---|
| 宪法 §2 新增行 | `\| designs/ \| 外部设计交付物收编时（原物入位 + 勘误标注） \| <domain>/ 目录成组 \|` | T1 |
| 宪法 §1 新增行 | `\| designs/ \| 做 UI/视觉相关任务前 \| 按需 \|` | T1 |
| 文档地图新增行 | `  designs/        外部设计交付物（原物入位 + 勘误标注，权威车道见其 README）` | T1 |
| 文档地图加载表新增行 | `\| docs/designs/ \| 做 UI/视觉相关任务前 \| 按需 \|` | T1 |
| 收编目标目录 | `docs/designs/web-ui/` | T2 |
| 收编文件数 | 6（`handoff/` 一层**扁平化**） | T2 |
| 溯源清单文件 | `docs/designs/web-ui/README.md` | T2 |
| ADR 文件 | `docs/adr/ADR-0001-ui-contract-alignment.md` | T3 |
| 裁定矩阵项数 | 9（D1–D9） | T3 |
| 勘误标记串 | `> 【收编勘误】` | T4 |
| 新增 C 条目 | C12–C16（5 条） | T5 |
| 新增 FR | FR-3.13（固定密钥槽位，落 **FR-3 子表尾**）、FR-6.17（镜像备份缓存，落 **FR-6 子表尾**） | T5 |
| 新增 NFR | NFR-6.1（外观主题）、NFR-6.2（无障碍）——**新增「体验」类别，编号段 6.x** | T5 |
| SRS 版本 | v0.7 → **v0.8** | T5 |
| CONTEXT.md 新增行 | `\| 设计基线 \| AeroFold Web UI 设计资产（原型 / 语义 token / 前端交接说明 / 状态机数据契约） \| docs/designs/web-ui/README.md \|` | T6 |
| 残留白名单 | `docs/plans/`、`docs/adr/`（+ T2 的 `docs/designs/web-ui/README.md`） | T6 |

**9 项裁定矩阵（T3 落 ADR-0001；行号以 2026-09-21 收编前基线为准）**

| # | 点位 | 类型 | 裁定 | 依据（原文位置 + § 锚点） |
|---|---|---|---|---|
| D1 | `state-data-contract.md` §2「传输完成」行引用 `POST /sessions/{id}/complete` | 机械 | **设计让位**（该端点契约中不存在） | `u02-api-contract.md` §3.6 全量端点表无此项；完成由 `transfer.completed`（同文件 :209，§4.2 事件表）承载 |
| D2 | 同文件头部「接口：§6.5 REST；事件：§6.6 WebSocket」 | 机械 | **改锚点为 API 契约 v1.0** | `u02-api-contract.md:4` + `:218`（§5 定版裁决记录）`R-CONTRACT-1`：§6.5/§6.6 已降级为摘要 |
| D3 | `frontend-handoff.md` §1 建议 `state/`（xstate 或 reducer） | 机械 | **以 SRS 为准 = Zustand** | SRS §6.7 技术栈清单（收编前 :2126）；**SRS 侧无修订动作**（本就是权威） |
| D4 | `frontend-handoff.md` §4「无障碍（需求 §5.3）」 | 机械 + 用户 | 锚点错误（SRS §5.3 实为「关键流程」）；SRS **全文无无障碍需求** → 锚点改为新 NFR-6.2 | SRS §5.3（收编前 :1490）；`grep -cE "无障碍\|WCAG\|对比度"` = 0 |
| D5 | `MirrorCacheSetting` 镜像备份缓存 | 用户 | **采纳设计原样**（非可选开关；含清理策略与「空间不足暂停新会话、不自动降级为无缓存续传」） | 用户 2026-09-21 裁定；设计原文 `index.html` §镜像备份缓存（收编前 :764-783） |
| D6 | 主题预设 `["NHS Blue (light)","Dark Clinical","High Contrast"]` | 用户 | **全部采纳**（暗色必须保留） | 用户 2026-09-21 裁定；`design-tokens.json:49` |
| D7 | `FixedKeySlotTable`「5 槽位」 | 用户 | **采纳 5 槽位** | 用户 2026-09-21 裁定；`frontend-handoff.md` §2 接收端组件表（收编前 :71）、`index.html` §固定密钥槽位管理（收编前 :896-925） |
| D8 | Q10（临时密钥自动刷新默认开启）设计已预裁 | 用户 | **解冻 → 确认默认开启** | 用户 2026-09-21 裁定；SRS §3.4 Q 表 Q10 行（收编前 :410）状态列原为「待定」 |
| D9 | SRS §6.7 定 Tailwind + Radix Primitives，handoff 未体现 Radix | 设计车道内 | **登记接受**（tokens 可转 Tailwind，不冲突） | SRS §6.7（收编前 :2127）；`frontend-handoff.md` §1 建议目录 `components/ui/`（收编前 :43，**无 Radix 提及**） |

---

## 5. 任务块

> **执行顺序**：T1 → T2 → T3 → T4 → T5 → T6 → T7 → T8。
> T1 先于 T2 是为遵守宪法 `docs/README.md` §7「先改本文件 §2 总表，再动目录」。

### T1 — 宪法修订（`docs/README.md` §1 + §2，`AGENTS.md` 文档地图）

`画像: 性质=文档; 难度=机械; 领域词=[docs 宪法, AGENTS.md, 目录变更流程]`

> **通用失败分支（适用于 T1 步骤 1–5、T4 全部步骤、T5 步骤 5–9、T7 步骤 1–4 的一切 `grep -n` 定位）**：定位命令**无命中**或**多命中**时，**停止并在 `t6-closure.md` 附注区记一行**（格式 `| 附注:<位置> | 定位失败 | 命中 N 行 | 待裁定 | 否 |`），**不得自行猜测锚点**。

**步骤**
1. `docs/README.md` §2 表格内，用 `grep -n '^| adr/ ' docs/README.md` 定位到的那一行**之后**插入：
   ```
   | designs/ | 外部设计交付物收编时（原物入位 + 勘误标注） | <domain>/ 目录成组 |
   ```
2. `docs/README.md` §1 加载时机契约表内，用 `grep -n '^| learnings/ adr/ ' docs/README.md` 定位到的那一行**之后**插入：
   ```
   | designs/ | 做 UI/视觉相关任务前 | 按需 |
   ```
   （依据 `AGENTS.md` §加载时机契约 的明文「本表与 docs/README.md §1 同源，以 §1 为正主——修订先改 §1」）
3. `AGENTS.md` 目录树代码块内，用 `grep -n 'plans/  ' AGENTS.md` 定位到的那一行**之后**插入：
   ```
     designs/        外部设计交付物（原物入位 + 勘误标注，权威车道见其 README）
   ```
4. `AGENTS.md` 加载时机契约表内，用 `grep -n '^| docs/learnings/ ' AGENTS.md` 定位到的那一行**之后**插入：
   ```
   | docs/designs/ | 做 UI/视觉相关任务前 | 按需 |
   ```
5. **消解宪法自相矛盾**：用 `grep -n '^新类别（' docs/README.md` 定位（期望唯一命中），该行为 §2 末行（`新类别（designs/ analysis/ reference/ 等）按 §7 流程修订本表后启用；目录随第一份对应文档出现而建立。`）——`designs/` 已在步骤 1 启用，此处必须把它从"待启用新类别"名单中移除，整行替换为：
   ```
   新类别（analysis/ reference/ 等）按 §7 流程修订本表后启用；目录随第一份对应文档出现而建立。
   ```
   > 不做本步 → 宪法同时宣称「designs/ 已启用」与「designs/ 属待启用新类别」= 正命中道层条款「失败的形状②」

**Interfaces**
- Consumes: 无
- Produces: 宪法 §1/§2 各含 `designs/` 行；AGENTS.md 文档地图含 `designs/` 两处

**验证期望**
- `grep -c 'designs/' docs/README.md` → `2`（§2 新增行 + §1 新增行；§2 末行的 `designs/` 提及已被步骤 5 移除）
- `grep -c 'designs/' AGENTS.md` → `2`（目录树行 + 加载时机表行）
- `grep -n '^## 9' docs/README.md` 仍命中（§9 锚点未被破坏）
- `grep -A1 '^| learnings/ adr/ ' docs/README.md | grep -c 'designs/'` → `1`（邻接断言）

---

### T2 — 建 `docs/designs/web-ui/` 并物理收编 6 文件

`画像: 性质=操作; 难度=机械; 领域词=[docs 收编, 文件移动, sha256]`

**步骤**
1. `mkdir -p docs/designs/web-ui`
2. 对 6 文件**逐一**执行三元组（不得批量）：`cp -p` 源→目标（**`-p` 保留 mtime**，否则下表「原始 mtime」列无意义）→ `sha256sum <源> <目标>`（输出两行，**逐字符比对哈希相同**）→ 相同才 `rm` 源。**哈希不同**：删掉目标文件、保留源、停止上报。源→目标（`handoff/` 一层扁平化）：

   | 源 | 目标 | 原始 mtime |
   |---|---|---|
   | `aerofold-ui-handoff/hifi.html` | `docs/designs/web-ui/hifi.html` | 2026-09-21 11:42 |
   | `aerofold-ui-handoff/index.html` | `docs/designs/web-ui/index.html` | 2026-09-21 11:08 |
   | `aerofold-ui-handoff/handoff/design-tokens.css` | `docs/designs/web-ui/design-tokens.css` | 2026-09-21 11:58 |
   | `aerofold-ui-handoff/handoff/design-tokens.json` | `docs/designs/web-ui/design-tokens.json` | 2026-09-21 11:58 |
   | `aerofold-ui-handoff/handoff/frontend-handoff.md` | `docs/designs/web-ui/frontend-handoff.md` | 2026-09-21 11:58 |
   | `aerofold-ui-handoff/handoff/state-data-contract.md` | `docs/designs/web-ui/state-data-contract.md` | 2026-09-21 11:58 |

3. 写 `docs/designs/web-ui/README.md`，表头逐字 `| 文件 | 原路径 | 交付日期 | sha256 | 权威车道 |`，6 行数据如下（sha256 列执行时用 `sha256sum` 实测填入，其余列逐字）：

   | 文件 | 原路径 | 交付日期 | sha256 | 权威车道 |
   |---|---|---|---|---|
   | `hifi.html` | `aerofold-ui-handoff/hifi.html` | 2026-09-21 | `<实测>` | 视觉/结构参照（非生产代码，前提 4 豁免核查） |
   | `index.html` | `aerofold-ui-handoff/index.html` | 2026-09-21 | `<实测>` | 线框参照（非生产代码） |
   | `design-tokens.css` | `aerofold-ui-handoff/handoff/design-tokens.css` | 2026-09-21 | `<实测>` | **视觉契约权威**（组件禁止写死色值） |
   | `design-tokens.json` | `aerofold-ui-handoff/handoff/design-tokens.json` | 2026-09-21 | `<实测>` | **视觉契约权威**（机器可读，供 Tailwind/Style Dictionary） |
   | `frontend-handoff.md` | `aerofold-ui-handoff/handoff/frontend-handoff.md` | 2026-09-21 | `<实测>` | 交接说明（含 T4 勘误，勘误优先） |
   | `state-data-contract.md` | `aerofold-ui-handoff/handoff/state-data-contract.md` | 2026-09-21 | `<实测>` | **派生视图**（接口以 API 契约 v1.0 为准） |

   表下追加一行：
   ```
   > 收编自 aerofold-ui-handoff/（2026-09-21 由外部工具产出）；原文保留不删，勘误以 > 【收编勘误】 标注。sha256 为**收编时点原物哈希**，T4 勘误后不回写（本清单只记录收编前状态）。
   ```
4. `rmdir aerofold-ui-handoff/handoff aerofold-ui-handoff`（**非** `rm -rf`）。**非空则 rmdir 报错**——此时执行 `ls -la aerofold-ui-handoff/` 与 `ls -la aerofold-ui-handoff/handoff/`，把多出的文件名清单写进 `t6-closure.md` 附注区并停止上报（说明原物不止 6 件，需重新裁定）。

**Interfaces**
- Consumes: `aerofold-ui-handoff/`（6 文件）
- Produces: `docs/designs/web-ui/`（6 文件 + README.md）

**验证期望**
- `ls docs/designs/web-ui/ | wc -l` → `7`
- `ls aerofold-ui-handoff` → stderr 含 `No such file or directory`
- 6 文件哈希比对（**排除 README.md 自身**）：
  `sha256sum docs/designs/web-ui/hifi.html docs/designs/web-ui/index.html docs/designs/web-ui/design-tokens.css docs/designs/web-ui/design-tokens.json docs/designs/web-ui/frontend-handoff.md docs/designs/web-ui/state-data-contract.md`
  输出的 6 个哈希，与 README.md 清单逐字一致
- `grep -c '| 2026-09-21 |' docs/designs/web-ui/README.md` → `6`

---

### T3 — 裁定矩阵 + `docs/adr/ADR-0001-ui-contract-alignment.md`

`画像: 性质=文档; 难度=判断; 领域词=[ADR, 裁定矩阵, 契约对齐]`

**步骤**
1. `mkdir -p docs/adr`
2. 写 `docs/adr/ADR-0001-ui-contract-alignment.md`，H2 节序**恰好 5 个**：`## 状态`（`已定案 2026-09-21`）→ `## 背景` → `## 裁定矩阵` → `## 被否方案与理由` → `## 重审条件`
   > `## 背景` 节内**必须**写入 6 组 `源 → 目标` 路径清单（非 git 环境下不可逆移动的追溯依据，见 Global Constraints 与 R5）——**并入既有 `## 背景` 节，不得新增第 6 个 H2**（否则 `^## ` 计数断言 = 5 会破）
   > **裸行号归属规则**：§4 表内形如 `:209`、`:71`、`:896-925` 的裸行号，一律归属**同一行「点位」或「依据」列中紧邻其前被反引号包裹的文件名**（如 `index.html` §固定密钥槽位管理（收编前 :896-925）→ 归属 `index.html`）。归属不明时按 T1 通用失败分支停止上报。
3. `## 裁定矩阵` 节写入：**表头行 + 分隔行 + 9 条数据行**（即一个完整可渲染表格；§4 的表头已含在内，**不得再重复第二份表头**），每条数据行同时给 `文件:行号`（标注「收编前基线」）**与** § 级锚点
4. `## 被否方案与理由` 含 3 条：提炼-焚毁路线、campaign ingest-forge 全程收编、立即落地前端工程——各带否决理由与复活条件
5. `## 重审条件` 含：若 M2 确认不再需要 html 参照 / 若工程改以 campaign 工件区为文档主体系 / 若 M1 部署完成——各自触发本 ADR 重审

**Interfaces**
- Consumes: §4 裁定矩阵
- Produces: `docs/adr/ADR-0001-ui-contract-alignment.md`

**验证期望**
- `grep -c '^| D[0-9]' docs/adr/ADR-0001-ui-contract-alignment.md` → `9`
- `grep -c '^## ' docs/adr/ADR-0001-ui-contract-alignment.md` → `5`
- `grep -c '收编前基线' docs/adr/ADR-0001-ui-contract-alignment.md` → `9`（每条裁定都带基线标注）

---

### T4 — 原位勘误（两份收编文档）

`画像: 性质=文档; 难度=机械; 领域词=[勘误标注, 权威声明]`

**步骤**（全部为**追加**，不改写原文；以下块文本逐字照抄，勿改写）

1. `docs/designs/web-ui/state-data-contract.md` 的**首行 H1**（文件第 1 行，形如 `# AeroFold 状态机 ↔ 数据契约表`）**之后**插入：
   ```
   > **收编状态（2026-09-21）**：本文件为**派生视图**——接口形状以 API 契约 v1.0 为准（`.campaign/evidence/m0/u02-api-contract.md`，裁决 R-CONTRACT-1），状态语义以 SRS §5.4 为准。勘误见文内 `> 【收编勘误】` 与 `docs/adr/ADR-0001-ui-contract-alignment.md`。
   ```
2. 同文件头部「接口：§6.5 REST；事件：§6.6 WebSocket」的**紧邻下方**插入（D2 专属勘误，与步骤 1 的通用块分列）：
   ```
   > 【收编勘误】本文件头部所引「接口：§6.5 REST；事件：§6.6 WebSocket」的锚点已被取代——API 契约 v1.0 是接口**规范源**（裁决 R-CONTRACT-1），SRS §6.5/§6.6 已降级为摘要（ADR-0001 D2）。
   ```
3. 同文件 §2 表**结束后**（下一个 `##` 标题之前）插入：
   ```
   > 【收编勘误】本表「传输完成」行引用的 `POST /sessions/{id}/complete` 在 API 契约 v1.0 中**不存在**——完成仅由 WS 事件 `transfer.completed` 承载。以契约为准（ADR-0001 D1）。
   ```
4. `docs/designs/web-ui/frontend-handoff.md` 的**首行 H1**（文件第 1 行，形如 `# AeroFold 前端交接说明书`）**之后**插入：
   ```
   > **收编状态（2026-09-21）**：本文件是设计侧交接说明，**含收编勘误**——原文保留，凡与 SRS / API 契约冲突处以勘误与 `docs/adr/ADR-0001-ui-contract-alignment.md` 为准。勘误见文内 `> 【收编勘误】`。
   ```
5. 同文件 `## 1. 应用架构与角色模型` 小节内、**以 `src/` 开头的那一个围栏代码块**（``` 开 ``` 闭）**结束后**插入：
   ```
   > 【收编勘误】上文 `state/` 的「xstate 或 reducer」不采纳——状态管理以 SRS §6.7 为准，用 **Zustand**（ADR-0001 D3）。
   ```
6. 同文件 `## 4. 无障碍（需求 §5.3 + 高保真已实现）` 标题行**之后**插入：
   ```
   > 【收编勘误】上文引用「需求 §5.3」有误：SRS §5.3 是「关键流程」，**SRS 全文无无障碍需求**。无障碍已作为新需求补入 NFR-6.2（ADR-0001 D4）。
   ```

**Interfaces**
- Consumes: `docs/designs/web-ui/state-data-contract.md`、`docs/designs/web-ui/frontend-handoff.md`（T2 产出）
- Produces: 两份文档各含「收编状态」块；勘误标记串 `> 【收编勘误】` 按下方计数落位

**验证期望**
- `grep -c '【收编勘误】' docs/designs/web-ui/state-data-contract.md` → `3`（步骤 1 块内交叉引用串 1 + 步骤 2 的 D2 专属勘误块 1 + 步骤 3 勘误块 1）
- `grep -c '【收编勘误】' docs/designs/web-ui/frontend-handoff.md` → `3`（**步骤 4** 块内交叉引用串 1 + **步骤 5、6** 各 1）
- 两份文件行数**只增不减**：T4 开始前先跑 `wc -l docs/designs/web-ui/state-data-contract.md docs/designs/web-ui/frontend-handoff.md` 并把两值**写进 `t6-closure.md` 附注区**（格式 `| 附注:改前行数 | T4 基线 | <文件名>=<N> | | |`），改后重跑并确认严格大于该基线

---

### T5 — SRS 增量修订（v0.7 → v0.8）

`画像: 性质=文档; 难度=判断; 领域词=[SRS, FR, NFR, C 条目, Q 表]`

> **文件别名**：以下 `$SRS` 一律指 `docs/AeroFold-需求规格与技术架构方案.md`（全路径，勿用裸名）。
> ⚠️ **每条验证命令必须自带定义**（形如 `SRS='docs/AeroFold-需求规格与技术架构方案.md' && grep -c '^| C12 ' "$SRS"`），或直接写全路径——**shell 变量不跨 Bash 调用持久**，逐命令调用时裸 `$SRS` 会退化为空、grep 转而读 stdin（挂起或计 0）→ 假红。

**步骤**
1. **编号查重先行**（逐条跑，任一不符即**停止上报**，不得自行挪号）：
   ```
   SRS='docs/AeroFold-需求规格与技术架构方案.md'
   grep -cE '^\| C11 ' "$SRS"          # 期望 1（C11 存在）
   grep -cE '^\| C1[2-6] ' "$SRS"      # 期望 0（C12–C16 空闲）
   grep -cE '^\| FR-3\.12 ' "$SRS"    # 期望 1
   grep -cE '^\| FR-6\.16 ' "$SRS"    # 期望 1
   grep -cE '^\| 可运维 \| NFR-5\.3 ' "$SRS"   # 期望 1（5.x 组末行）
   grep -c 'NFR-6' "$SRS"               # 期望 0（6.x 段空闲）
   ```
2. 版本行（`$SRS` 第 3 行，`> 版本：v0.7（…）`）整行替换为：
   ```
   > 版本：v0.8（UI 交付包收编增量：C12–C16 / FR-3.13 / FR-6.17 / NFR-6.1–6.2 / Q10 冻结）
   ```
   第 4 行（`> 日期：2026-09-20`）**之后**插入一行：
   ```
   > v0.8 修订日期：2026-09-21
   ```
3. §0.4 已确认需求决策表（表头逐字 `| # | 决策 | 含义 | 主要影响章节 |`）**表尾追加 5 条数据行**（不插表头/分隔行）：

   ```
   | C12 | **镜像备份缓存**：发送端在会话期间缓存已传分片的镜像副本 | 原文件被移动/改名/修改后，断点续传仍可从缓存补发缺失分片；会话进入任一终态（completed/rejected/failed/expired/abandoned）后自动清理，仅留位图元数据；缓存路径不得与接收文件路径共用；空间不足时暂停新会话并提示，**不自动降级为无缓存续传** | FR-6.17、用户裁定 2026-09-21 |
   | C13 | **亮/暗双主题 + 高对比**：提供 `NHS Blue (light)` / `Dark Clinical` / `High Contrast` 三套外观 | 暗色 UI 是现代 UI 设计基础，必须保留，不得为降级实现 | NFR-6.1、`design-tokens.json` `appearancePresets` |
   | C14 | **固定密钥 5 槽位管理**：槽位可启用/禁用、可更换、含暂存区 | 原 FR-3.1 未限量 | FR-3.13、用户裁定 2026-09-21 |
   | C15 | **临时密钥自动刷新默认开启**（Q10 冻结） | TTL 600 s / 提前 120 s 轮换 / 宽限 120 s；用户可在设置中关闭改为纯手动 | §3.4 Q10、用户裁定 2026-09-21 |
   | C16 | **无障碍要求补入**：状态双通道（颜色+形状）、焦点环 3 px、弹窗焦点陷阱、`prefers-reduced-motion`、WCAG AA 对比度、触屏目标 ≥ 44 px、图表 `role="img"` | SRS 原无无障碍需求 | NFR-6.2、`frontend-handoff.md` §4 设计规格（视觉车道内登记接受，前提①；**用户未逐字确认无障碍**，见 §3 Review Focus 6 与 R6） |
   ```

4. §0.4 引言句中的 `（C1–C11）` 改为 `（C1–C16）`
5. **FR-3.13 追加至 `#### FR-3 接收权限与密钥管理（核心）` 子表尾**（该子表最后一行 `| FR-3.12 | … |` 之后）：
   ```
   | FR-3.13 | 接收端固定密钥提供 **5 个槽位**：每槽位可启用/禁用、可更换密钥、显示最近使用；未放入槽位的密钥进暂存区且不生效（C14） | P1 |
   ```
6. **FR-6.17 追加至 `#### FR-6 传输与断点续传（核心）` 子表尾**（该子表最后一行 `| FR-6.16 | … |` 之后）：
   ```
   | FR-6.17 | 发送端在会话期间**缓存已传分片的镜像副本**：原文件被移动、改名或修改后，断点续传/重试仍可从缓存补发缺失分片；会话进入任一终态（completed/rejected/failed/expired/abandoned）后自动清理（仅保留位图等元数据）；缓存路径不得与接收文件路径共用；空间不足时暂停新会话并提示，**不自动降级为无缓存续传**（C12） | P1 |
   ```
7. §3.2 中 `FR-3.1` 行（`grep -n '^| FR-3\.1 |' $SRS` 定位）**描述单元格内**（即第二个 `|` 与第三个 `|` 之间、`| P1 |` 之前）追加：`（槽位管理见 FR-3.13）`
8. §3.3 NFR 表**表尾**（该表最后一行之后）追加 2 行——**新增「体验」类别，编号段 6.x**（依据实测的 类别↔编号段 1:1 约定；见 §9 裁定门 F5）：
   ```
   | 体验 | NFR-6.1 | **外观主题**：提供亮色（默认）与**暗色**两套完整主题，暗色不得为降级实现；另提供高对比主题。三套主题由语义 token 驱动，组件禁止写死色值（C13） |
   | 体验 | NFR-6.2 | **无障碍**：状态指示用颜色+形状双通道（不得只靠颜色）；全局 `:focus-visible` 焦点环 **3 px**；弹窗焦点陷阱 + Esc 关闭 + 破坏性操作二次确认；`prefers-reduced-motion` 下禁用过渡；文本对比度满足 **WCAG AA**；触屏目标 ≥ **44 px**；图表带 `role="img"` 与 `aria-label` 数值摘要（C16） |
   ```
9. §3.4 Q 表 Q10 行（`grep -n '^| Q10 ' $SRS` 定位，唯一）**状态列**由 `待定` 改为 `✅ 已确认（C15）`

**Interfaces**
- Consumes: 无
- Produces: SRS v0.8，含 C12–C16 / FR-3.13 / FR-6.17 / NFR-6.1–6.2 / Q10 冻结

**验证期望**（全部用 `$SRS` 全路径）
- 逐编号 `grep -c` 各 → `1`：`'^| C12 '`、`'^| C13 '`、`'^| C14 '`、`'^| C15 '`、`'^| C16 '`、`'^| FR-3\.13 '`、`'^| FR-6\.17 '`、`-E '^\| 体验 \| NFR-6\.1 '`、`-E '^\| 体验 \| NFR-6\.2 '`（**§3.3 首列是「类别」**；**必须带 `-E`**——BRE 下 `\|` 是「或」会让模式退化成匹配全文，ERE 下 `\|` 才是字面竖线）
- **分组邻接断言**（防 F4 落错子表）：
  - `grep -A1 '^| FR-3\.12 ' $SRS | grep -c 'FR-3\.13'` → `1`
  - `grep -A1 '^| FR-6\.16 ' $SRS | grep -c 'FR-6\.17'` → `1`
  - `grep -A1 -E '^\| 可运维 \| NFR-5\.3 ' "$SRS" | grep -c 'NFR-6\.1'` → `1`（**锚定 5.x 组末行 NFR-5.3**；实测该组共 3 行，用 `[0-9]` 通配会 3 组员各出 2 行致假红）
- `grep -n '^| Q10 ' $SRS | grep -c 'C15'` → `1`
- `grep -cE '^> (版本：)?v0\.8' $SRS` → `2`（**表头两行**：版本行 + 修订日期行。**勿用裸 `grep -c 'v0\.8'`**——C12–C16 的「（v0.8 新增）」版本标记会使其命中 7，断言与「表头已改版」的意图不符）
- `grep -c 'C1–C11' $SRS` → `0`；`grep -c 'C1–C16' $SRS` → `1`
- `grep -c '槽位管理见 FR-3.13' $SRS` → `1`
- **spec-lint L1**（扫描目标 = **SRS 文件内的新增行**，**不是本 plan 文件**——防「规则定义自嵌」自伤）：
   ```
   grep -E '^\| (C1[2-6]|FR-3\.13|FR-6\.17|NFR-6\.[12]) ' "$SRS" | grep -cE '适当|尽量|必要时|按需|尽快|优化|友好'
   ```
   期望 → `0`（词表即本条命令内的 7 词；**本命令只读 SRS 的新增行**，故 plan 自身含词表不会自伤）
- **spec-lint L3**：NFR-6.1 定义行含「三套」（可判定量词）、NFR-6.2 含 `3 px` / `WCAG AA` / `44 px`（数值）→ 各满足

---

### T6 — 接线与验证（含 v0.8 传播）

`画像: 性质=文档; 难度=机械; 领域词=[CONTEXT.md, 残留 grep, 闭环检查]`

**步骤**
1. `CONTEXT.md` §2 术语表**表尾**追加一行（逐字）：
   ```
   | 设计基线 | AeroFold Web UI 设计资产（原型 / 语义 token / 前端交接说明 / 状态机数据契约） | docs/designs/web-ui/README.md |
   ```
2. **v0.8 传播（防"指针文档漂移"——`CONTEXT.md` 由 SessionStart hook 每会话自动注入）**：
   - `CONTEXT.md` 的 `v0.7` **唯一**出现在 §2 术语表**标题下的 SRS 定义行**（`> SRS = [...]（需求规格与技术架构 v0.7）`，用 `grep -n 'v0\.7' CONTEXT.md` 定位；**不在表内 AeroFold 数据行**）→ 改为 `v0.8`
   - `CONTEXT.md` 术语表 `C1–C11` 行 → `C1–C16`
   - `CONTEXT.md` 术语表 `Q1–Q20` 行的 `（Q18→C10、Q19→C11）` → `（Q18→C10、Q19→C11、Q10→C15）`
   - `README.md` 目录导览表 `docs/` 行的 `SRS **v0.7**` → `SRS **v0.8**`，`C1–C11` → `C1–C16`，`Q18/Q19 已冻结` → `Q10/Q18/Q19 已冻结`
3. **残留扫描（必须禁 MSYS 转换 + 排除机器目录）**：
   ```
   MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -rn "aerofold-ui-handoff" . \
     --include=*.md --include=*.html --include=*.css --include=*.json \
     --include=*.txt --include=*.yml --include=*.yaml --include=*.py --include=*.sh \
     --exclude-dir=.file-hygiene --exclude-dir=.caliber --exclude-dir=.campaign
   ```
   > 扩展名已扩至 `.txt/.yml/.yaml/.py/.sh`（Global Constraints 的「残留 = 0」不应因扩展名缺口而假绿）。**无扩展名文件不在范围内**——若已知存在，另用 `grep -rl "aerofold-ui-handoff" .`（不加 `--include`）补扫一次。
   > 比对前把输出路径的 `\` 归一为 `/`，并**剥掉前导 `./`**（`grep -rn … .` 在 Git Bash 下输出形如 `./docs/plans/…`，而白名单前缀是 `docs/plans/`）——本机 grep 为 ugrep WIN64，实测输出反斜杠。
   白名单（按设计保留旧路径作溯源/叙述，**不算残留**）：`docs/plans/`（本 plan）、`docs/adr/`（ADR 被否方案叙述）、`docs/designs/web-ui/README.md`（溯源清单）
4. 裁定矩阵 9 项**逐条闭环**：D1→T4（+T3 登记）；D2→T4；D3→T4；D4→T4+T5(NFR-6.2)；D5→T5(C12/FR-6.17)；D6→T5(C13/NFR-6.1)；D7→T5(C14/FR-3.13)；D8→T5(Q10/C15)；D9→仅 T3 登记接受。任一「无落点」→ 停止上报
5. 闭环检查表落 **T6 自身产物** `.caliber/exec/2026-09-21-ui-handoff-integration-plan/t6-closure.md`，表头逐字 `| 项 | 裁定 | 落点 | 断言 | 通过 |`。**列义定死**：「项」= `D1`…`D9`；「裁定」= 抄 §4 表对应行的「裁定」列；「落点」= 抄 T6 步骤 4 的落点（如 `T4`、`T5(C12/FR-6.17)`）；「断言」= 该落点任务验证期望里的**确切命令原文**；「通过」= 你实际跑完该命令后的 `是` 或 `否`。共 9 行（D1–D9）+ **两行附注占位**（T6 写入，T7 覆写）：
   ```
   | 附注:WorkSpace | T7 回填 | 待回填 | 待回填 | 待回填 |
   | 附注:qwenwork | T7 回填 | 待回填 | 待回填 | 待回填 |
   ```
   （T6 先于 T7 执行，故此处**只写占位**；实际计数由 T7 覆写——见 T7 验证期望）

**Interfaces**
- Consumes: T1–T5 全部产出
- Produces: `CONTEXT.md` 含设计基线指针 + v0.8 基线；`README.md` 基线更新；`.caliber/exec/.../t6-closure.md`

**验证期望**
- `grep -c 'docs/designs/web-ui/README.md' CONTEXT.md` → `1`
- 逐文件分别计数（**不可一次传两个文件**——`grep -c` 多文件会输出 `文件:计数` 两行，读不成单个数字）：`grep -c 'v0\.7' CONTEXT.md` → `0`；`grep -c 'SRS \*\*v0\.7\*\*' README.md` → `0`；`grep -c 'C1–C11' CONTEXT.md` → `0`；`grep -c 'C1–C11' README.md` → `0`
  > **豁免**：README.md 另有一处 `v0.7`（M0 里程碑台账行「SRS 升 v0.7」），属**冻结史实**，不参与断言——故断言用加粗形态 `SRS **v0.7**` 精确匹配导览表行，而非裸 `v0.7`
- 残留扫描输出行**逐行**核对，全部落在白名单 3 前缀内（不得只看计数）
- `.caliber/exec/2026-09-21-ui-handoff-integration-plan/t6-closure.md` 存在且 `grep -c '^| D[0-9]'` → `9`，每行「落点」列非空；`grep -c '^| 附注:'` → `2`（两行占位存在，供 T7 回填）

---

### T7 — 工程入口登记（`README.md`）

`画像: 性质=文档; 难度=机械; 领域词=[README, 程序层登记]`

**步骤**
1. `README.md` 目录导览表**表尾**追加（用围栏代码块给出逐字行，避免嵌套反引号歧义）：
   ```
   | `docs/designs/` | Web UI 设计交付物收编（原型 / token / 交接说明 / 状态机契约 + 溯源清单） | 外部工具产出，2026-09-21 收编 |
   ```
2. `README.md` 内用 `grep -n '^\*\*M1 服务端骨架\*\*' README.md` 定位（期望唯一命中；无命中则按 T1 通用失败分支停止上报），在该行**之后**追加：
   ```
   > M2（发送端 MVP）的 UI 实现输入：`docs/designs/web-ui/`（设计基线 + 勘误后的契约），接口以 API 契约 v1.0 为准。
   ```
3. **失效路径处置（工程侧自决——由 Global Constraints 的引用纪律派生，非 CONTEXT 要求；实测：`WorkSpace` 在 `README.md` 出现 2 次——顶部迁移说明行与「与 campaign 插件的关系」节）**：
   - **「与 campaign 插件的关系」节**（用 `grep -n '^- 插件仓库：' README.md` 定位——**不可用裸 `插件仓库`**，实测该词在 README.md 有 3 处命中 :4/:5/:49，唯 `^- 插件仓库：` 唯一）整行替换为：
     ```
     - 插件与工具：`C:\Users\Administrator\.zcode\cli\plugins\cache\campaign-suite\campaign\0.3.0\`（含 `tools/`、`skills/`、`acceptance/`）；原插件仓库路径已废弃（实测 2026-09-21 不存在）
     ```
   - **顶部迁移说明行**（`grep -n '迁出的是' README.md` 定位）：**保留原路径不改**（属冻结史实叙述），仅在该行末尾追加 `（该路径已不存在；工具现位于插件缓存，见下）`
4. **幽灵目录行处置（裁定门 F10 裁定 = (a)）**：用 `grep -n 'qwenwork' README.md` 定位目录导览表内那一行，**整行替换**为：
   ```
   | ~~`qwenwork/`~~ | 原 UI 设计稿目录，实测 2026-09-21 已不存在；设计资产已收编至 `docs/designs/web-ui/` | 已废止 |
   ```
   > **必须保留 `qwenwork` 作行键**（不可改成 `docs/designs/` 作键）——步骤 1 已在同表追加过一条 `docs/designs/` 行，改键会产生**同键重复行**（来源列互相矛盾：一为「外部工具产出」一为「既有」）
   > 若 `grep -n 'qwenwork' README.md` 无命中（该行已被前述步骤或他人改动），**跳过本步并在 `t6-closure.md` 附注行记一行「qwenwork 行不存在，本步 no-op」**——不得凭空新增该行。
   > **注意**：本步与步骤 1 都会往同一张导览表加/改行，**步骤 1 先执行**（追加），本步后执行（替换既有行），顺序颠倒会导致替换目标错位。

**Interfaces**
- Consumes: T2 产出目录
- Produces: `README.md` 含设计资产入口 + 工具路径更正 + qwenwork 行消歧；**覆写** `t6-closure.md` 的两行附注占位

**验证期望**
- `grep -c 'docs/designs/' README.md` → `3`（导览表新增行 + qwenwork 替换行 + M2 输入行）；**若步骤 4 判 no-op 则 → `2`**
- `grep -c 'WorkSpace' README.md` → `1`（仅顶部迁移说明行保留；「与 campaign 插件的关系」节已清除）
- `grep -c 'qwenwork' README.md` → `1`（替换行内含该词作历史标注）；若步骤 4 判 no-op 则 → `0`
- T7 完成后，把实际 `WorkSpace` 与 `qwenwork` 计数**回填** `.caliber/exec/2026-09-21-ui-handoff-integration-plan/t6-closure.md` 的附注行

---

### T8 — git init 前置与首次提交（用户协作）

`画像: 性质=操作; 难度=机械; 领域词=[git init, gitignore]`

**步骤**（1 为工程侧，2 为**用户执行**——引擎不派工、不进审查门）
> **`.campaign/` 有意不入 `.gitignore`**：它是程序状态与证据层（含 plan 认定的权威基线 `u02-api-contract.md`），应当随仓库提交。T6 步骤 3 把它列为 `--exclude-dir` 仅是为**残留扫描降噪**，不表示它不该入库——两处意图不同，勿混。

1. 建 `.gitignore`，内容逐行：
   ```
   .caliber/
   .file-hygiene/
   __pycache__/
   *.pyc
   poc/**/target/
   ```
2. **用户执行**：`git init` → `git add -A` → 首次 commit（建议 message：`chore: 收编 UI 设计交付包并同步 SRS v0.8`）

**Interfaces**
- Consumes: T1–T7 全部产出
- Produces: `.gitignore`；仓库初始提交

**验证期望**
- `grep -c '\.caliber/' .gitignore` → `1` 且 `grep -c '\.file-hygiene/' .gitignore` → `1`
- （用户执行后）`git status --short` 输出为空；`git status --short | grep -c '\.caliber/'` → `0`

---

## 6. 执行编排预分配表

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 注入档 | 领域组件 |
|---|---|---|---|---|---|---|---|
| T1 | 文档 | 机械 | dispatch | coder → general-purpose | code-reviewer → general-purpose | 指令化 | 无 |
| T2 | 操作 | 机械 | dispatch | coder → general-purpose | code-reviewer → general-purpose | 指令化 | 无 |
| T3 | 文档 | 判断 | inline | 主线程 | plan-reviewer → general-purpose | N/A | 无 |
| T4 | 文档 | 机械 | dispatch | coder → general-purpose | code-reviewer → general-purpose | 指令化 | 无 |
| T5 | 文档 | 判断 | inline | 主线程 | plan-reviewer → general-purpose | N/A | 无 |
| T6 | 文档 | 机械 | dispatch | coder → general-purpose | code-reviewer → general-purpose | 指令化 | 无 |
| T7 | 文档 | 机械 | dispatch | coder → general-purpose | code-reviewer → general-purpose | 指令化 | 无 |
| T8 | 操作 | 机械 | 用户协作 | — | — | — | — |

**依赖顺序**：T1 → T2 → T3 → T4 → T5 → T6 → T7 → T8（T1 先于 T2 遵宪法 §7；T4/T5 依赖 T2 的文件已入位；T6 依赖 T1–T5 全部；T7 依赖 T2）

---

## 7. 风险登记

| # | 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|---|
| R1 | 移动中断致双份/缺失 | 复制或删原失败 | 单文件 | 可逆（源或目标留存） | 逐文件 sha256 校验通过后才删原；失败即停上报（T2 步骤 2） |
| R2 | 残留 grep 自伤假红 | 扫描命中 plan/ADR/README 或机器目录 | 验证结论 | 可逆 | `--exclude-dir` 机器目录 + 白名单 3 前缀 + 逐行核对（T6 步骤 3） |
| R3 | MSYS 路径转换假阴性 / ugrep 反斜杠假红 | 含 `/` 的 grep 未禁转换；路径未归一 | 验证结论 | 可逆 | `MSYS_NO_PATHCONV=1` + 比对前 `\`→`/`（T6 步骤 3） |
| R4 | SRS 编号冲突 / 落错分组子表 | C12–C16 / NFR-6.x / FR-3.13 / FR-6.17 已占用；FR 落错 `#### FR-N` 子表 | 文档自洽 | 可逆 | T5 步骤 1 查重先行 + 分组邻接断言（T5 验证期望） |
| R5 | 非 git 无 revert | 任何删除动作 | 中 | **不可逆** | 删除前 sha256 校验；源/目标路径记入 ADR-0001（停止点：T2 删原前） |
| R6 | 无障碍需求归属误判 | 用户认为无障碍不属"新规格" | 低 | 可逆 | 本 plan 按"含"处理并在 §3 Review Focus 6 显式标注；若用户否认 → C16/NFR-6.2 撤销并改 `docs/README.md` §8 delete-zone 登记 |
| R7 | 收编后旧路径引用漂移 | 白名单外文档仍指 `aerofold-ui-handoff/` | 低 | 可逆 | T6 残留扫描覆盖；白名单外命中即修 |
| R8 | 指针文档基线漂移 | `CONTEXT.md`（每会话注入）/`README.md` 仍写 v0.7 / C1–C11 | **高**（未来每个会话都收到矛盾基线） | 可逆 | T6 步骤 2 显式传播 + 断言 `v0.7`/`C1–C11` 残留 = 0 |
| R9 | ADR 行号在同一执行内失效 | T4/T5 前插行致 T3 写入的行号漂移 | 中（权威决策记录的引用失效） | 可逆 | T3 每条裁定同时给 § 级锚点 + 标注「收编前基线」；宪法 §5 允许失效即删行号 |

**延期决策（带重访触发器）**
- **`program.py --program` 用法注记入 README**：属超范围（本 plan 只做 UI 收编 + 裁定）→ **重访触发器：下次动 campaign 编排入口时补一行**（实测：该参数接 yaml 文件路径而非程序名）
- **UI 产品代码实现**：本 plan 不写一行前端代码 → **重访触发器：M1 中继部署完成且后端可 `curl` 跑通后**

**不可逆操作停止点**
- T2 步骤 2 的 `rm 源` 与步骤 4 的 `rmdir`：执行前须完成 sha256 校验并展示比对结果
- T8 的 `git init`：**由用户执行**，引擎不代跑

---

## 8. 技能消费裁定

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1–T7（全部） | 各任务画像里无 `领域词` 命中 | **不预绑定技能**（保持原样） | 本仓 `.caliber/routing.yaml` **缺席**（实测 2026-09-21），无法把 `领域词` 映射到具体技能名。按「无路由表即不臆造技能名」处置：任务块只保留 `画像:` 行，派工时由 exec-forge 按画像现场选技能。**这是一条显式裁定，不是遗漏。** |
| T8 | 同上 | **不预绑定**（且 T8 本身是用户协作任务，非 agent 派工） | 同上 |

> **依据**：`[ -f .caliber/routing.yaml ]` → false（2026-09-21 实测）。plan-forge 工序 4 彩排 Phase 2（技能消费映射）因输入缺席而**跳过**；跳过经此表显式留痕，避免下游误判为「plan 忘了写」。

---

## 9. 裁定门（**已裁定 2026-09-21**）

| ID | 来源 | 问题 | 裁定 | 落地位置 |
|---|---|---|---|---|
| **F5** | 声部 A F5 | 新增 NFR 的编号段：SRS §3.3 实测「类别↔编号段」严格 1:1（平台兼容=1.x、性能=2.x、可靠性=3.x、安全=4.x、可运维=5.x） | **用户裁定 = (a)**：新增「体验」类别配 **NFR-6.1 / NFR-6.2** | T5 步骤 8；§4 契约矩阵；§4 D4/D6 |
| **F10** | 声部 A F10 | `README.md` 目录导览表登记 `qwenwork/`（UI 设计稿），但该目录**不存在**（实测）；T7 后同表会出现两条"UI 设计"条目，其一指向幽灵目录 | **用户裁定 = (a)**：改指向 `docs/designs/web-ui/` 并标注原目录已不存在 | T7 步骤 4 + 验证期望 |

> 两条 Taste 裁定均已落地；User Challenge 类 = 0。

---

## 10. 选材出处登记

| 事实 | 出处 | 实测日期 |
|---|---|---|
| 工程非 git 仓库 | `[ -d .git ]` → false | 2026-09-21 |
| SRS 版本 v0.7 | `$SRS` 第 3 行 | 2026-09-21 |
| `docs/README.md` §2 末行预留 `designs/` | `docs/README.md` §2 | 2026-09-21 |
| `docs/README.md` §1 加载时机契约表存在 | §1 表（6 数据行） | 2026-09-21 |
| `AGENTS.md` 明文「以 §1 为正主」 | `AGENTS.md` §加载时机契约 引言 | 2026-09-21 |
| `R-CONTRACT-1` 权威裁定 | `.campaign/evidence/m0/u02-api-contract.md` §0 头部 + §5 定版裁决记录 | 2026-09-21 |
| §3.2 为 10 个 `#### FR-N` 分组子表 | `grep -nE '^#### FR-'` → :183/:194/:203/:224/:244/:259/:280/:288/:312/:338 | 2026-09-21 |
| §0.4 表头为 `\| # \| 决策 \| 含义 \| 主要影响章节 \|` | `$SRS` :66 | 2026-09-21 |
| §3.3 表头为 `\| 类别 \| 编号 \| 指标 \|`，类别↔编号段 1:1 | `$SRS` :358-362 起 | 2026-09-21 |
| 编号空间 max：C=C11 / FR-3=3.12 / FR-6=6.16 / NFR-5.x 最大 | 全文 grep 排序 | 2026-09-21 |
| SRS 无主题需求、无无障碍需求 | `grep -cE "暗色\|深色\|高对比\|主题切换"` = 0；`grep -cE "无障碍\|WCAG\|对比度"` = 0 | 2026-09-21 |
| Q10 状态为「待定」，行首为 `\| Q10 ` | `$SRS` :410 | 2026-09-21 |
| `design-tokens.json` 三套预设 | `design-tokens.json:49` | 2026-09-21 |
| 镜像缓存设计原文（含清理策略/空间不足规则） | `index.html` §镜像备份缓存 :764-783 | 2026-09-21 |
| 5 槽位设计原文 | `index.html` §固定密钥槽位管理 :896-925、`frontend-handoff.md:71` | 2026-09-21 |
| 收编原物**不含** `aerofold-ui-handoff` 字面串 | 6 文件 `grep -c` 全 0 | 2026-09-21 |
| `aerofold-ui-handoff` 全仓仅存 2 处（本 plan + `.file-hygiene/scan-*.json`） | `grep -rl` | 2026-09-21 |
| `README.md` 中 `WorkSpace` 出现 2 次 | `grep -n 'WorkSpace' README.md` → 行 4、行 49 | 2026-09-21 |
| `qwenwork/` 目录不存在 | `[ -d qwenwork ]` → false | 2026-09-21 |
| 本机 grep = ugrep 7.8.4 WIN64（输出反斜杠路径） | `grep --version` | 2026-09-21 |
| `C:\WorkSpace\campaign-suite` 不存在 | `[ -d ]` → false | 2026-09-21 |
| program.py `--program` 接 yaml 路径 | 实测报错 `program file not found: aerofold-m0`；`program.py:110-112` | 2026-09-21 |
| `grep -n 'plans/  ' AGENTS.md` 唯一命中 :29（`plans/` 后恰 2 个尾随空格） | `grep -n 'plans/  ' AGENTS.md` → 1 命中 | 2026-09-21 |
| **learnings INDEX 扫描零命中** | `docs/learnings/INDEX.md` 无数据行（0 份 learning） | 2026-09-21 |
| 执行期登记表缺席 | `docs/known-issues.md`、`docs/TODO.md` 均不存在 → 本项跳过 | 2026-09-21 |

---

## 审查审计

> 完整决策审计（共识表 / 逐条裁定 / 零发现留痕 / 各轮结论）见
> `.caliber/review-logs/2026-09-21-ui-handoff-integration-plan.md`。

| 阶段 | 机制 | 发现数 | 处置 |
|---|---|---|---|
| 轮 1 | 双声部（A = plan-reviewer/qwen3.8-max，B = voice-b-reviewer/K2.8 Preview，跨家族） | 31（3×P1 / 13×P2 / 15×P3），交叉命中 6 组 | **全部处置**；4 条修复带涟漪（F4/F8/F18/B1）→ 触发轮 2 |
| 轮 2 | delta 验尸 + 恶意字面执行者 + 完整性批判 | 16（5×P1 / 6×P2 / 5×P3），交叉命中 5 组 | **全部处置**；零涟漪 → 不触发轮 3 |
| 工序 3.5 闸口 | fresh 独立全局复审（目标漂移 / 事实再核查 / 假设链连贯性） | 两轮共 19（首轮 9，修补后重过 10） | **全部回写** |
| 工序 4 成型 | fresh 零背景基线 agent 真实彩排（confusion-hunt） | 48 个困惑点 | **全部消解**（见审计文件） |
| 裁定门 | Taste 类升级用户裁定 | 2（F5 / F10） | **已裁定并落地**：F5=(a) → T5 步骤 8；F10=(a) → T7 步骤 4（见 §9） |

累计发现 **114 条**（31 + 16 + 19 + 48）｜ 分类 Mechanical 110 / Taste 4 / User Challenge 0 ｜ **未决项：无**

> **收口判据**：双声部收敛（轮 2 零涟漪）→ 过 3.5 闸口（19 条回写）→ 过 4 彩排（48 困惑点消解）→ **plan 达可交付态**，进入阶段 4 执行。
