# SRS v0.9 注册表扩容与延迟口径统一 — 实施 plan

- 定级：**M**（影响面命中重）→ 子档 **ML**（用户 2026-09-22 拍板）
- 引擎路由：**exec-forge**（非代码主导：7 项编辑中 6 项是 Markdown/注释）
- 审计路径：`.caliber/review-logs/2026-09-22-srs-v09-registry-and-latency-plan.md`
- 台账：`.caliber/exec/2026-09-22-srs-v09-registry-and-latency-plan/progress.md`

---

## 1. 对齐快照（五段）

### 1.1 目标重推

把 ingest-forge 产出的「裁定落地清单」落进 SRS，出 **v0.9 增量修订**。这不是新设计——7 条编辑全部已由需求方裁定，本 plan 的任务是**逐字落地并闭合登记**。

用户裁定的四项边界（2026-09-22）：
1. 子档 **ML**（走 plan 文档 + 自审 + 彩排，跳过 L 级双声部收敛循环）
2. 报告 HTML **方案 A**：修 `build_report.py` 的 BASE 后重跑，追平 v0.5→v0.9 全部漂移
3. §8.3 验收项 4 写 **48 s**（45 s 判定 + ≤3 s UI 呈现，NFR-3.4 双条款口径）
4. C 编号 **方案 1**：封顶 **C23**；三项登记表卫生裁定不占 C 号，写进 v0.9 头部修订行

### 1.2 道层条款

- **价值排序**：① 同一事实全仓只留一个权威值（本次最大风险是「45 s 散在 6 个文件里」）；② 已裁定的语义零漂移（编辑只改口径与状态，不引入新语义）；③ 冻结归档不回改（已执行 plan / learnings / 台账里的历史叙述保持原样）。
- **不可妥协项**：
  - **禁止一刀切 sed**。全仓 `C1–C16 → C1–C23` 替换会污染 4 份冻结文件，其中 `docs/plans/2026-09-21-ui-handoff-integration-plan.md` 的验证记录 `grep -c 'C1–C16' $SRS → 1` 改了即毁证。
  - **两条 15 s/30 s 定时链严禁互相套改**：presence 层（NFR-3.4 / §6.6 / §6.7 / 附录 A `[client] heartbeat_interval`）与 P2P 路径保活层（NFR-3.7 / FR-8.17 / 附录 A `[connection] keepalive_*` / §8.3 条目 33）是两回事。两处「15 s」数值相同纯属巧合。
  - **`docs/designs/web-ui/` 的收编原件不回改**（sha256 是收编时点原物哈希，改则清单失真）。设计稿里的 15 s 引用改用「勘误指针」处置。
- **失败的形状**：SRS 里 45 s 改了但 `ac-04` 常量还是 15 s → 产品实现后该 AC **确定性失败**，且失败症状不指向根因（文档与代码常量对不上）。

### 1.3 开放决策点 + 方案选定记录

| 决策点 | 选项 | 选定 | 理由 |
|---|---|---|---|
| 45 s vs 15 s | 改数字 / 改机制 | **45 s** | 挑战者独立复核支持，且论证比我原稿更强：NFR-3.5 的**点击时服务端二次校验**保证「误放行率为 0」，置灰时延**不承载正确性**，只是防误点的新鲜度提示；仓库四处（§6.6 / 附录 A / API 契约 u02:173 / 报告 SVG）已是 45 s，收敛即向权威源靠拢。改 15 s 需把心跳压到 5 s（信令与耗电 ×3）或容忍 1 次丢失（presence flap），两笔都是净亏 |
| 验收项 4 写 45 还是 48 | — | **48 s** | NFR-3.4 是双条款（判定 ≤45 s + UI 呈现 ≤3 s），条目 4 测的是 UI 事件，严格端到端最坏 48 s |
| C 编号范围 | 封顶 C23 / 拆 G 表 / 扩到 C26 | **封顶 C23** | 本项目自己的先例：2026-09-21 的 Q16/Q17 改号（同为注册表卫生）未获 C 号。§0.4 标题是「已确认的**需求决策**」，卫生项不属此列 |
| 报告 HTML | 修复重跑 / 冻结 / 手改 | **修复重跑** | 顺带消解 KI-001 + KI-002 两条 open 登记项 |

### 1.4 挂起项（带触发器）

| 项 | 触发器 |
|---|---|
| 工件区物理拆分（13 节 → 7 条车道） | 某条车道（如 architecture.md）需要独立演进时；或 M2 启动前整理 docs 基线时 |
| 设计稿原件内 15 s 引用的**实际修正** | 设计稿需要重新交付/再生成时（本次只加勘误指针） |
| D10 的决策门②（国内多网络打洞率实测） | M1 中继部署完成后 |

### 1.5 前提清单

| # | 前提 | 状态 |
|---|---|---|
| 1 | `python` 可用 | ✅ Python 3.14.3（实测 2026-09-22） |
| 2 | `markdown` 模块可用（`build_report.py` 依赖） | ❌ **未安装** —— T7 步骤 1 必须先 `pip install markdown` |
| 3 | SRS 的 mermaid 块数 = 5（`build_report.py` 有 `assert len(mermaid_blocks)==5`） | ✅ 实测 = 5 |
| 4 | `docs/TODO.md` | 不存在 → 选材第 5 条跳过（已留痕） |
| 5 | 报告 HTML 的 `BASE` 目录 | ❌ 不存在 → 正是 KI-002，T7 修复对象 |
| 6 | 本机 `grep` = ugrep 7.8.4（输出反斜杠路径） | ✅ 所有断言的路径归一化必须处理 |

---

## 2. Global Constraints

1. **只改本 plan 列出的锚点**。逐条用 Edit 的精确串匹配；禁止 sed/全局替换。
2. **冻结归档不回改**。冻结对象 4 份：`docs/plans/2026-09-21-ui-handoff-integration-plan.md`、`docs/learnings/2026-09-21-ui-handoff-ingestion-postmortem.md`、`.caliber/exec/2026-09-21-ui-handoff-integration-plan/progress.md`、`.caliber/review-logs/2026-09-21-ui-handoff-integration-plan.md`——其中出现的 `C1–C16` 与 `15 s` **一律保持原样**。
   - **依据说明（2026-09-22 彩排更正）**：`docs/README.md` §5「引用纪律」的已知例外**只覆盖 `learnings/` 与 `adr/` 两条车道**（原句：「冻结归档（learnings/、adr/）内的历史叙述允许保留旧路径」），**不覆盖 `docs/plans/` 与 `.caliber/`**。故本冻结的权威依据是**本 plan 的 Ruling**（历史叙述与已执行验证记录不可回改，属同一纪律的自然延伸），而非 §5 的例外条款。执行者若被问「谁授权冻结这 4 份」，答本 plan §2 第 2 条。
3. **不改 SRS 正文语义**：只改版本头、状态列、口径数字、交叉指针、编号登记；不新增/删除需求条款。
4. **两条定时链分离**（见 1.2）。改动前后都要能证明 P2P 保活层的 15 s/30 s 未被触碰。
5. **`docs/designs/web-ui/` 原件不动**，只在其 `README.md` 追加勘误行。
6. **扫描类断言的产物必须落在仓库外**（陷阱 C）；断言用的 `grep` 一律带 `MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*'`（环境陷阱）。
7. **含竖线的锚点断言一律用 BRE（不加 `-E`）**（陷阱 B——ERE 下 `|` 是「或」，会让断言假绿命中全文）。
8. **每个任务一个 commit**，message 用中文、前缀 `docs(srs):` / `chore(docs):`。
9. **本 plan 文件自身不在任何断言的扫描范围内**（plan-drafting 自查清单「验证命令的扫描范围是否包含 plan/spec 文件自身」条）。本文件含被断言字符串的**旧值形态**（实测 2026-09-22：`| 待定 |` ×**7**、`C1–C16` ×**11**、`默认 30 s 心跳` ×**4**、`15 s` ×**29**）。因此所有断言必须写**显式文件路径**，**禁止 `grep -rn … .` 形式的仓库级扫描**——否则本 plan 会被自己打成残留。
   - **2026-09-22 彩排更正**：原稿这四个数写作 4 / 7 / 3 / 27，是**凭印象填的、未实测**——这正是「未测量的值不进 plan」要禁的形态。现为实测值。
10. **`grep -c` 传多文件会输出 `文件:计数` 两行**（环境陷阱）。需要跨多文件计数时**逐文件分别调用**，不要一次传多个路径。
11. **`$VAR` 不跨 Bash 调用持久**（环境陷阱）。每条验证命令自带完整路径，或把定义与使用写在同一条命令里。

---

## 3. Review Focus（≤5 条）

| # | 最可能伤真实用户的失效模式 | 钉在哪 |
|---|---|---|
| 1 | **层间误改**：把 §8.3 条目 33 / `ac-33` 的「静默 45 s 存活」当成 presence 指标一起改 | T3 步骤 6 的「防误改清单」+ T8 断言 A6 |
| 2 | **`ac-04` 漏改**：SRS 改了 45 s 而验收脚本常量还是 15 s → AC 确定性失败且症状不指向根因 | T6 步骤 3 + T8 断言 A5 |
| 3 | **一刀切替换毁证**：4 份冻结文件的历史叙述被改 | Global Constraint 2 + T8 断言 A7 |
| 4 | **FR-8.10 修成单阈值**：写成「15 s 心跳」会覆盖 FR-8.17 已确立的双阈值语义，制造新的层内矛盾 | T3 步骤 4（必须写「双阈值」并引用 FR-8.17） |
| 5 | **报告 HTML 重跑后仍与 SRS 不同版**：`build_report.py:819` 的**封面徽章硬编码** `版本 v0.5（回退路径速率验收 + RTC 同业对照）`，只改 BASE 重跑会让 HTML 同时含 `版本 v0.5`（徽章）与 `版本：v0.9`（正文），而正文那条断言**照常通过 → 假绿** | T7 步骤 2b（新增：改徽章）+ T8 断言 A8 |

---

## 4. 契约矩阵

跨任务契约，各任务 Interfaces 块与此逐字一致。

| 契约项 | 值 | 定义于 | 消费于 |
|---|---|---|---|
| 新版本号 | `v0.9` | T1 | T6（README/CONTEXT） |
| v0.9 修订日期 | `2026-09-22` | T1 | — |
| C 编号上界 | `C23` | T2 | T4（C17–C22 引用）、T6（`C1–C23` 计数） |
| C17–C22 归属 | Q3→C17、Q4→C18、Q5→C19、Q6→C20、Q9→C21、Q12→C22 | T2 | T4 |
| C23 含义 | 在线状态判定延迟口径统一 ≤ 45 s | T2 | T3 |
| Q 状态列取值 | `✅ 已确认（Cxx）`（全角括号、C 大写、无空格） | T4 | T2（C 行正文互相引用） |
| presence 判定延迟 | `≤ 45 s` | T3 | T6（ac-04 常量） |
| 验收项 4 端到端 | `48 s` | T3 | — |
| P2P 保活层数值 | `15 s 探测 / 30 s 判死`（**本次不动**） | 既有 | T3 防误改清单 |
| ADR 编号 | `ADR-0002` … `ADR-0008` 对应 §4 决策一~七 | T5 | — |
| 报告 HTML 版本 | 与 SRS 同为 `v0.9` | T7 | T8 断言 A8 |

---

## 5. 任务块

### T1 — SRS 头部升 v0.9 并登记三项卫生裁定

画像: 性质=文档; 难度=机械; 领域词=[SRS 版本头, 修订留痕, 文档治理]

**步骤**

1. 定位 SRS（`docs/AeroFold-需求规格与技术架构方案.md`）第 3 行，把整行替换为：
   `> 版本：v0.9（注册表扩容至 C1–C23 / 在线状态判定延迟口径统一 45 s / §3.4 待定项清零 / D2 关闭与 D10 部分关闭 / §4 七项决策预登记 ADR-0002–0008）`
2. 定位第 5 行 `> v0.8 修订日期：2026-09-21`，在其**下一行**插入：
   `> v0.9 修订日期：2026-09-22`
3. 定位第 6 行 `> 文档性质：需求规格说明（SRS）+ 技术选型调研 + 可落地架构设计`，在其**下一行**插入一行（v0.9 修订叙事，承接 v0.2–v0.5 的既有叙事块体例）：
   `> **v0.9 修订**：① **决策注册表扩容 C1–C23** —— §3.4 原有 6 项待定项经需求方确认落入 C17–C22（Q3 九文件上限为产品约束 / Q4 MVP 不支持文件夹 / Q5 需「已接收」反馈 / Q6 浏览器模式定位为体验受限兜底通道 / Q9 离线会话默认保留 7 天 / Q12 STUN 与中继必须自建），在线状态判定延迟口径统一落入 C23；② **口径统一** —— 该指标在文中有 15 s 与 45 s 两种口径，统一为 **45 s**（15 s 心跳 × 连续 3 次丢失），§8.3 验收项 4 按端到端 **48 s** 写（45 s 判定 + ≤3 s UI 呈现）；③ **三项登记表卫生裁定**（依 2026-09-21 Q16/Q17 改号先例，不占 C 号）—— §3.4 的 Q6↔§10 D4、Q9↔§10 D8 互加交叉指针且裁定权威归 D 表；§10 的 D2 关闭（随 C4）、D10 标记部分关闭（决策门②挂起）；§4 七项决策预登记 ADR-0002–ADR-0008（仅登记编号，物理拆分另案）`

**Interfaces**：Produces = `v0.9`、`2026-09-22`（供 T6 消费）

**验证期望**

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '^> 版本：v0\.9' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '^> v0\.9 修订日期：2026-09-22' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '^> \*\*v0\.9 修订\*\*' docs/AeroFold-需求规格与技术架构方案.md
1
```

---

### T2 — §0.4 决策注册表扩容为 C1–C23

画像: 性质=文档; 难度=机械; 领域词=[决策注册表, C 编号, SRS §0.4]

**步骤**

1. 把 `### 0.4 已确认的需求决策（2026-09-20 评审；2026-09-21 增补 C12–C16）` 整行替换为：
   `### 0.4 已确认的需求决策（2026-09-20 评审；2026-09-21 增补 C12–C16；2026-09-22 增补 C17–C23）`
2. 把 `以下决策由需求方逐项确认（C1–C16），已直接落入本方案后续章节，不再作为待定项：` 整行替换为：
   `以下决策由需求方逐项确认（C1–C23），已直接落入本方案后续章节，不再作为待定项：`
3. 在 C16 行（以 `| C16 | **无障碍要求补入**` 开头的整行）**之后**插入以下 7 行，格式与 C10–C16 行体例逐字一致（5 列：`# | 决策 | 含义 | 主要影响章节`，实为 4 列 + 首尾管道）：

```
| C17 | **单次 9 文件上限为产品约束**（v0.9 新增，Q3 冻结） | 实现为可配置常量 `MAX_BATCH_FILES=9`，非技术限制 | §3.4 Q3、附录 A `max_batch_files` |
| C18 | **MVP 不支持文件夹投递**（v0.9 新增，Q4 冻结） | 按文件展开处理；目录树列为阶段 2 候选 | §3.4 Q4、R11 |
| C19 | **发送端必须看到「接收端已接受」的确认反馈**（v0.9 新增，Q5 冻结） | 经 WebSocket 实时推送 | §3.4 Q5、§6.6 |
| C20 | **浏览器模式定位为「体验受限的兜底通道」**（v0.9 新增，Q6 冻结） | 浏览器内无法做 UDP 打洞与自定义传输语义，只能退化 WebRTC/TURN 或 HTTP 中继，不占直连红利；**该通道是否提供，裁定权威在 §10 D4** | §3.4 Q6、§10 D4 |
| C21 | **离线未完成会话默认保留 7 天**（v0.9 新增，Q9 冻结） | 超期标记 `abandoned` 并清理 `.part` 残留；**保留期的裁定权威在 §10 D8** | §3.4 Q9、§10 D8、R8、附录 A `abandoned_retention_days` |
| C22 | **可复用开源 P2P 库，但 STUN 与中继必须自建**（v0.9 新增，Q12 冻结） | 数据面不出自有基础设施 | §3.4 Q12、R15、附录 A `stun_servers` / `relay_urls` |
| C23 | **在线状态判定延迟口径统一为 ≤ 45 s**（v0.9 新增） | 15 s 心跳 × 连续 3 次丢失 = 45 s 上限；NFR-3.4 / §6.7 / §8.3 条目 4 与 §6.6 / 附录 A 对齐；FR-8.10 残留的「30 s 心跳」回改为双阈值表述 | §3.3 NFR-3.4、§6.7、§8.3、§6.6、附录 A |
```

**Interfaces**：Produces = `C17`–`C23` 编号与归属（供 T4、T6 消费）

**验证期望**

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '^| C1[7-9] |\|^| C2[0-3] |' docs/AeroFold-需求规格与技术架构方案.md
7
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '逐项确认（C1–C23）' docs/AeroFold-需求规格与技术架构方案.md
1
```

> 断言 1 说明（**2026-09-22 实测更正，原稿写反了**）：**BRE 下裸 `|` 是字面量、`\|` 是「或」**（GNU 扩展）——故本模式里的 `\|` 是两条子模式的**连接符**，而两个 `^| C…` 中的裸竖线才是字面量。**实测**：同一串在 BRE 下命中 2（两行 fixture），加 `-E` 后命中 3（裸 `|` 变「或」→ 退化成匹配全文，即陷阱 B 的**假绿**形态）。**结论：本断言必须用 BRE，不得加 `-E`；若必须用 `-E`，须把模式整体改写为转义形态。**

---

### T3 — 在线状态判定延迟口径统一为 45 s（+ FR-8.10 机械修复）

画像: 性质=文档; 难度=机械; 领域词=[NFR 阈值, presence 心跳, 验收项]

**步骤**（严格按序；每步都是 Edit 精确串匹配）

1. **NFR-3.4**（§3.3 表内，以 `| 可靠性 | NFR-3.4 |` 开头的整行）：
   - 旧：`在线状态判定延迟 ≤ 15 s（心跳 15 s，连续 3 次丢失判离线）；状态变更到 UI 呈现 ≤ 3 s`
   - 新：`在线状态判定延迟 ≤ 45 s（心跳 15 s，连续 3 次丢失判离线）；状态变更到 UI 呈现 ≤ 3 s`
2. **§6.7 技术栈清单**（以 `| 在线状态 |` 开头的整行）：
   - 旧：`| 在线状态 | Redis 7 + 15 s 心跳 | 判定延迟 ≤ 15 s，满足 NFR-3.4 |`
   - 新：`| 在线状态 | Redis 7 + 15 s 心跳 | 判定延迟 ≤ 45 s（15 s × 连续 3 次丢失），满足 NFR-3.4 |`
3. **§8.3 验收项 4**：
   - 旧：`4. **接收端离线门控**：接收端退出后，发送端「发送」按钮在 15 s 内变为置灰；`
   - 新：`4. **接收端离线门控**：接收端退出后，发送端「发送」按钮在 48 s 内变为置灰（45 s 判定 + ≤3 s UI 呈现，NFR-3.4 口径）；`
   - **只替换到分号为止**，分号之后的 `` 此时绕过 UI 直接调用 `POST /pair` 必须返回 `409 RECEIVER_OFFLINE`。 `` 保持原样。
4. **FR-8.10**（以 `| FR-8.10 |` 开头的整行）：
   - 旧：`周期性**保活**以维持 NAT 映射（默认 30 s 心跳），映射失效时自动重建连接或切换路径`
   - 新：`周期性**保活**以维持 NAT 映射（**15 s 探测 / 30 s 判死双阈值**，详见 FR-8.17），映射失效时自动重建连接或切换路径`
   - **必须保留「双阈值」字样并引用 FR-8.17**。写成「默认 15 s 心跳」是错的——那是单阈值表述，会与 FR-8.17 冲突。
5. **附录 A 与 §6.6 不动**：`heartbeat_interval = 15       # 秒；连续 3 次丢失判离线（判定延迟 ≤45s）`（注意 `15` 与 `#` 之间是**多个空格**，2026-09-22 实测为 7 个）与 `服务端连续 45 s 未收到心跳判定设备离线` 已是 45 s，**不改**。
6. **防误改清单**（以下位置数值看起来相关但属于**另一条定时链**，一律不动）：
   - §8.3 条目 33：`验证会话在**静默 45 s 以上**仍保持存活（15 s 探测 / 30 s 判死）` —— P2P 路径保活层
   - §8.3 条目 34：`劣化判定时延` —— P2P 层
   - 附录 A `keepalive_probe_seconds = 15` / `keepalive_timeout_seconds = 30` —— P2P 层
   - NFR-3.7、FR-8.17、FR-8.18、§6.2.4、R18、§4.1.11 表第 7 行 —— P2P 层
   - `acceptance/ac-33-keepalive-dual.py`、`ac-31-multi-relay-select.py` —— P2P 层 / 中继短探

**Interfaces**：Produces = `≤ 45 s`（供 T6 ac-04 消费）、`48 s`（验收项 4）

**验证期望**

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '在线状态判定延迟 ≤ 45 s' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '判定延迟 ≤ 45 s（15 s × 连续 3 次丢失）' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '按钮在 48 s 内变为置灰' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '双阈值\*\*，详见 FR-8.17' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '默认 30 s 心跳' docs/AeroFold-需求规格与技术架构方案.md
0
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'keepalive_probe_seconds = 15' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '静默 45 s 以上' docs/AeroFold-需求规格与技术架构方案.md
1
```

> 断言 5 期望 0 是**全文件**计数：`默认 30 s 心跳` 在 SRS 里仅 FR-8.10 一处。
> 断言 6/7 是**防误改哨兵**：改完后 P2P 保活层必须原封不动。

---

### T4 — §3.4 Q 状态回填与交叉指针

画像: 性质=文档; 难度=机械; 领域词=[Q 注册表, 待定项, 交叉指针]

**步骤**

1. **§3.4 引言**（第 407 行整行）：在句末冒号**之前**追加一句，使整行变为：
   `以下为原始需求中**存在歧义或未覆盖**的点。经 2026-09-20 评审，Q1 / Q2 / Q7 已确认；v0.3 评审新增 Q8 / Q11（随 C5 确认）。2026-09-21 注册表卫生修复：Q16 / Q17 曾各出现双行占用（C8 已确认行与待定行同号），两条待定行改号为 **Q18 / Q19**（行内容、D17 / R21 指针不变，语义零改动）。2026-09-22 需求方裁定：本节原有 6 项待定项（Q3 / Q4 / Q5 / Q6 / Q9 / Q12）全部确认，落入 C17–C22；Q15 确认落入既有 C7。**本节待定项清零**：`
2. **逐行改状态列**。对下列每一行，定位**以该 Q 号开头的整行**，把该行**末尾**的 `| 待定 |` 改为对应新值（**不要用全文替换 `| 待定 |`**，有 7 处）：

   | 定位锚（行首） | 新状态列 |
   |---|---|
   | `\| Q3 \|` | `\| ✅ 已确认（C17） \|` |
   | `\| Q4 \|` | `\| ✅ 已确认（C18） \|` |
   | `\| Q5 \|` | `\| ✅ 已确认（C19） \|` |
   | `\| Q6 \|` | `\| ✅ 已确认（C20，定位结论） \|` |
   | `\| Q9 \|` | `\| ✅ 已确认（C21，默认值） \|` |
   | `\| Q12 \|` | `\| ✅ 已确认（C22） \|` |
   | `\| **Q15** \|` | `\| ✅ 已确认（C7） \|` |

   > **锚点形态警告（2026-09-22 彩排抓到）**：**Q13–Q20 的行首是粗体 `\| **Qxx** \|`**，而 Q1–Q12 是非粗体 `\| Qxx \|`（实测：`grep -c '^| Q15 |'` → **0**；`grep -c '^| \*\*Q15\*\* |'` → **1**）。本表 7 行里**只有 Q15 是粗体**。照 `\| Q15 \|` 做 Edit 会 `not found`；若因此跳过 Q15，T4 断言 1 会由 1 变 2、断言 2 由 0 变 1，双双假红。

3. **Q6 行加交叉指针**：在 Q6 行「结论/假设」列的**末尾**追加：
   `（该通道是否提供，**裁定权威在 §10 D4**）`
4. **Q9 行加交叉指针**：在 Q9 行「结论/假设」列的**末尾**追加：
   `（保留期最终值，**裁定权威在 §10 D8**）`
5. **不改** Q1/Q2/Q7/Q8/Q10/Q11/Q13/Q14/Q16–Q20 的状态列（它们已是 `✅ 已确认（Cx）`）。

**Interfaces**：Consumes = T2 的 C17–C22；Produces = Q 状态串（无下游）

**验证期望**

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '| 待定 |' docs/AeroFold-需求规格与技术架构方案.md
1
```

> **为什么期望 1 而不是 0**（2026-09-22 实测，防假红）：`| 待定 |` 在 SRS 内共 **8 处**——7 处是 §3.4 的 Q 行（本任务清零对象），**第 8 处是 §2.1 竞品表的「开源授权」行（行 164）**：`| 开源授权 | Apache-2.0（约 89k stars） | GPL-3.0（约 11k stars） | MIT | MPL-2.0 | 待定 |`。那里说的是「AeroFold 自己的开源授权待定」，与 Q 注册表无关，**不改**。故改完后残留恰为 1。

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep '| 待定 |' docs/AeroFold-需求规格与技术架构方案.md | MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'Q'
0
```

> 第二段断言即「Q 行清零」的直接证据：唯一残留的 `| 待定 |` 行不含 `Q` 字符（竞品表那行是 Apache/GPL/MIT/MPL）。

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '✅ 已确认（C17）' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '✅ 已确认（C1[89]）' docs/AeroFold-需求规格与技术架构方案.md
2
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '✅ 已确认（C2[0-2]' docs/AeroFold-需求规格与技术架构方案.md
3
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '✅ 已确认（C7）' docs/AeroFold-需求规格与技术架构方案.md
2
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '裁定权威在 §10 D[48]' docs/AeroFold-需求规格与技术架构方案.md
4
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '本节待定项清零' docs/AeroFold-需求规格与技术架构方案.md
1
```

> 断言 4 期望 2：`✅ 已确认（C7）` 改完后有 **Q14 与 Q15** 两处（Q14 原本就是 C7）。断言 3 期望 3：Q6→C20、Q9→C21、Q12→C22（C20 的实际串为 `✅ 已确认（C20，定位结论）`，前缀匹配即可）。
>
> 断言 5 期望 **4**（**2026-09-22 自审更正，原稿写 2 是假红**）：`裁定权威在 §10 D[48]` 改完后共 4 处——**§3.4 的 Q6 / Q9 各 1 处**（本任务 T4 步骤 3/4 追加），**§0.4 的 C20 / C21 各 1 处**（T2 插入的 C 行正文含同句）。T2 先于 T4 执行，故 T4 断言跑时四处均已存在。

---

### T5 — §10 D 表状态回填 + §4 ADR 编号预登记

画像: 性质=文档; 难度=机械; 领域词=[待决项注册表, ADR 编号, 状态回填]

**步骤**

1. **D2 关闭**（以 `| D2 |` 开头的整行）：
   - 旧：`| D2 | **桌面端技术栈最终选型** | Rust + Tauri 2（推荐） / Go + Wails / Python + pywebview / Electron —— 建议由 M0 的 2 周 PoC 实测数据定案 | 团队技能、安装包体积、误报治理成本 |`
   - 新：`| D2 | ~~桌面端技术栈最终选型~~ **已关闭（C4）** | Rust + Tauri 2 已经 M0 的 2 周 PoC 实测定案（BLAKE3 吞吐 2043 vs 1372 MB/s、峰值内存 13 vs 33 MB；证据 U-M0-04） | 该决策项关闭 |`
2. **D4 加 Q 指针**（以 `| D4 |` 开头的整行）：把决策点单元格由 `是否提供纯浏览器接收模式？` 改为
   `是否提供纯浏览器接收模式？（对应 §3.4 Q6，**本表为最终裁定权威**）`
3. **D8 加 Q 指针**（以 `| D8 |` 开头的整行）：把决策点单元格由 `接收端 `.part` 残留保留期` 改为
   `接收端 `.part` 残留保留期（对应 §3.4 Q9，**本表为最终裁定权威**）`
4. **D10 部分关闭**（以 `| **D10** |` 开头的整行）：
   - 旧：`| **D10** | **P2P 引擎最终选型** | `iroh`（推荐，内置打洞 + 中继 + E2E） / `quinn` + 自研或 `qtraversal` 打洞层（工作量 +4~6 周，可控性最强） —— 由 M0 的 2 周 PoC 实测数据定案 | 直连成功率、工期、依赖治理 |`
   - 新：`| **D10** | **P2P 引擎最终选型**（**部分关闭**） | **iroh 1.2.0 已经 M0 PoC 选定**（U-M0-05 五项实证）；**决策门②（国内多网络环境打洞成功率实测）仍挂起**，重访触发器 = M1 中继部署完成后 | 直连成功率、工期、依赖治理 |`
5. **§4 ADR 编号预登记**：在 §4 开篇句 `本节是本次调研的核心产出，对每个关键决策给出**备选方案、实测/公开数据、结论与代价**。` 之**后**插入一行：
   `本节七项决策预登记 ADR 编号（`docs/adr/ADR-0001-ui-contract-alignment.md` 已占用 0001）：**决策一 → ADR-0002、决策二 → ADR-0003、决策三 → ADR-0004、决策四 → ADR-0005、决策五 → ADR-0006、决策六 → ADR-0007、决策七 → ADR-0008**。本次仅登记编号，物理拆分另案执行。`

**Interfaces**：Consumes = T4 的 Q 指针（双向）；Produces = `ADR-0002`…`ADR-0008`

**验证期望**

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '已关闭（C4）' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '部分关闭\*\*）' docs/AeroFold-需求规格与技术架构方案.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '本表为最终裁定权威' docs/AeroFold-需求规格与技术架构方案.md
2
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'ADR-000[2-8]' docs/AeroFold-需求规格与技术架构方案.md
3
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -o 'ADR-000[2-8]' docs/AeroFold-需求规格与技术架构方案.md | wc -l
10
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '决策门②（国内多网络环境打洞成功率实测）仍挂起' docs/AeroFold-需求规格与技术架构方案.md
1
```

> **断言 4 的算术（2026-09-22 彩排抓到；原稿写 `7` 是假红）**：`grep -c` 数的是**命中行数**，不是出现次数。要数出现次数必须用 `grep -o | wc -l`。两条都要跑，缺一不可。
>
> **2026-09-22 执行期更正（实测值 3 行 / 10 次，原稿 2 行 / 7 次是假红）**：原稿只数了 T1 的**版本行**与 T5 的 §4 登记行，**漏了 T1 的 v0.9 修订叙事行**——该行的 ③ 分句含 `§4 七项决策预登记 ADR-0002–ADR-0008`（T1 步骤 3 的原文如此，属有意登记）。实测逐行分解：**行 3（版本行）= 1 次**（`ADR-0002–0008` 只匹配到 `ADR-0002`）、**行 8（修订叙事行）= 2 次**、**行 446（§4 登记行）= 7 次**，合计 3 行 / 10 次。三处均属有意登记，**实现无误，是断言期望值算错**，故改期望值而非改实现。

---

### T6 — 同步外围文件（README / CONTEXT / ac-04 / 设计稿勘误指针）

画像: 性质=文档; 难度=机械; 领域词=[索引同步, 验收常量, 溯源清单]

**步骤**

1. **`README.md` 第 11 行**：
   - 旧：`| `docs/` | 需求规格与技术架构（SRS **v0.8**：C1–C16 / Q1–Q20，Q10/Q18/Q19 已冻结）+ 可视化报告 HTML + 报告生成脚本 | 会话目录 `2026-09-20-19-14-14` |`
   - 新：`| `docs/` | 需求规格与技术架构（SRS **v0.9**：C1–C23 / Q1–Q20 全部已确认）+ 可视化报告 HTML（与 SRS 同版）+ 报告生成脚本 | 会话目录 `2026-09-20-19-14-14` |`
   - 注意：原「Q10/Q18/Q19 已冻结」必须删——本批后 20 项 Q 全部确认，该文案已成谎言。
2. **`CONTEXT.md`**：
   - 第 22 行 `（需求规格与技术架构 v0.8）` → `（需求规格与技术架构 v0.9）`
   - 第 52 行 `| C1–C16 | 已冻结的需求决策项（不再作为待定项） | SRS §0.4 |` → `| C1–C23 | 已冻结的需求决策项（不再作为待定项） | SRS §0.4 |`
   - 第 53 行 `| Q1–Q20 | 需求澄清问题清单，已确认者回填为 C 项（Q18→C10、Q19→C11、Q10→C15） | SRS §3.4 / §0.4 |` → `| Q1–Q20 | 需求澄清问题清单，**全部已确认并回填**（Q18→C10、Q19→C11、Q10→C15、Q15→C7、Q3/Q4/Q5/Q6/Q9/Q12→C17–C22） | SRS §3.4 / §0.4 |`
3. **`acceptance/ac-04-offline-gating.py`** 两处（**这是本次最易漏的一处**）：
   - 第 4 行 docstring：`阈值（逐字自 §8.3 正文，进代码常量）：15 s 置灰 / 409 RECEIVER_OFFLINE` → `阈值（逐字自 §8.3 正文，进代码常量）：45 s 置灰 / 409 RECEIVER_OFFLINE`
   - 第 25 行 docstring：`"""探针 + 断言：环境与实现就绪后执行。阈值：15 s 置灰 / 409 RECEIVER_OFFLINE"""` → `"""探针 + 断言：环境与实现就绪后执行。阈值：45 s 置灰 / 409 RECEIVER_OFFLINE"""`
   - **口径说明**：脚本常量取 **45 s**（判定延迟），不取 48 s（端到端含 UI 呈现）。48 s 是 §8.3 条目 4 的**验收上限**，脚本断言按 45 s 判定窗 + 3 s 容差实现——执行时若脚本已有断言逻辑，按 45 s 写常量并在注释注明「+3 s UI 呈现容差」。
4. **`docs/designs/web-ui/README.md`**：在该文件末尾（`> 收编自 …` 引用块之后）追加一行：
   `> **勘误指针（2026-09-22）**：`index.html` 与 `hifi.html` 的 KPI 卡内引用 `NFR-3.4` 处写「判定延迟 ≤ 15 s」；该口径已于 SRS v0.9 统一为 **≤ 45 s**（见 `docs/AeroFold-需求规格与技术架构方案.md` NFR-3.4）。**原件不回改**——依据有二：① 本清单 sha256 为**收编时点原物哈希**，改则清单失真；② `docs/README.md` §2 designs/ 行的收编模型即「**原物入位 + 勘误标注**」（另见 §3 R4 外部文件豁免）。`
   - **`index.html` / `hifi.html` 本身不动。**
   - **2026-09-22 执行期更正（阶段 5 独立审查 P2）**：原稿写「按 `docs/README.md` §5 冻结归档例外保留原样」——**该引用不成立**。§5 行 47 的例外原句是「冻结归档（**learnings/、adr/**）内的历史叙述允许保留**旧路径**」，① 射程不含 `designs/`；② 例外对象是**路径引用**，不是**数值口径**。本 plan 的 GC2 已因同一读法在彩排 F9 中更正过（改挂 plan Ruling），此处属漏改。现改指 §2 designs/ 行与 §3 R4。
5. **不改**：`docs/plans/2026-09-21-*.md`、`docs/learnings/2026-09-21-*.md`、`.caliber/exec/2026-09-21-*/`、`.caliber/review-logs/2026-09-21-*`（冻结归档）。

**Interfaces**：Consumes = T1 的 `v0.9`、T3 的 `45 s`、T2 的 `C1–C23`

**验证期望**

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'C1–C23' README.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'C1–C23' CONTEXT.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'v0\.9' CONTEXT.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '15 s 置灰' acceptance/ac-04-offline-gating.py
0
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '45 s 置灰' acceptance/ac-04-offline-gating.py
2
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '勘误指针（2026-09-22）' docs/designs/web-ui/README.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '判定延迟 ≤ 15 s' docs/designs/web-ui/hifi.html
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '判定延迟 ≤ 15 s' docs/designs/web-ui/index.html
1
```
（**必须逐文件分别跑**——`grep -c` 传多文件会输出 `文件:计数` 两行；实测 ugrep 7.8.4 输出形如 `CONTEXT.md:0`，读不成单个数字。见 Global Constraint 10。）

**冻结哨兵**（数值为 2026-09-22 实测基线；改完后必须**逐字不变**，以此证明没被一刀切替换）：

```
$ cd /f/workspaces/AeroFold
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'C1–C16' docs/plans/2026-09-21-ui-handoff-integration-plan.md
4
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'C1–C16' .caliber/exec/2026-09-21-ui-handoff-integration-plan/progress.md
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'C1–C16' .caliber/review-logs/2026-09-21-ui-handoff-integration-plan.md
2
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'C1–C16' docs/learnings/2026-09-21-ui-handoff-ingestion-postmortem.md
0
```

> **2026-09-22 自审更正**：原稿把前两处都写成 `1`，并假定 learnings 那份含 `C1–C16`——**实测全错**：冻结 plan 实为 **4**（行 301/330/352/354）、progress.md **1**、review-logs **2**、learnings **0**（该文件本就不含此串）。learnings 哨兵期望 0，语义 = 「保持不含」。

---

### T7 — 修复 build_report.py 并重生成报告 HTML

画像: 性质=修bug; 难度=集成; 领域词=[生成脚本, 硬编码路径, HTML 报告]

**步骤**

1. **装依赖**：`python -m pip install markdown`（前提清单第 2 条：当前未安装）。装完验证：
   `python -c "import markdown; print(markdown.__version__)"` → 打印版本号，非 Traceback。
2. **修 `docs/build_report.py` 的路径常量**（第 5–8 行区域）：
   - 旧：`BASE = r"C:\Users\Administrator\WorkBuddy\2026-09-20-19-14-14"`
   - 新：`BASE = os.path.dirname(os.path.abspath(__file__))`
   - **理由**：脚本与 SRS 同目录（`docs/`），用 `__file__` 相对定位，消除对已删目录的硬编码依赖（KI-002）。
   - 同时把 `MD = os.path.join(BASE, "AeroFold-需求规格与技术架构方案.md")` 与 `OUT = os.path.join(BASE, "AeroFold-需求规格与技术架构报告.html")` **保持原样**（两行本来就是 `os.path.join(BASE, ...)`，改 BASE 后自动指向 `docs/`）。
2b. **改封面徽章的硬编码版本号**（第 819 行，**2026-09-22 彩排新增——漏此步会让「同版」断言假绿**）：
   - 旧：`版本 v0.5（回退路径速率验收 + RTC 同业对照）`
   - 新：`版本 v0.9（注册表扩容与延迟口径统一）`
   - **为什么必须改**：该徽章是**硬编码**在模板里的，不随 SRS 走。只改 BASE 重跑，HTML 会**同时**含 `版本 v0.5`（徽章）与 `版本：v0.9`（正文渲染）——于是步骤 4 的断言（`版本：v0.9` → 1）**照常通过**，形成假绿；同时 KI-001 的关闭理由「报告 HTML 与 SRS 同版（v0.9）」与 T6 的 README 文案「可视化报告 HTML（与 SRS 同版）」**双双失实**。
   - **不改**：第 669 行注释里的 `v0.5 起锚点由…` 是**历史注记**（记录锚点变更的由来），保留。
3. **跑一次生成**：`python docs/build_report.py`。期望：退出码 0，`docs/AeroFold-需求规格与技术架构报告.html` 的 mtime 更新。
   - **若 `assert len(mermaid_blocks)==5` 失败**：说明 SRS 的 mermaid 块数变了（前提清单第 3 条实测为 5），停下上报，不要改 assert。
4. **核验 HTML 已追平**：
   - HTML 内**正文**版本行含 `版本：v0.9`（由 SRS 渲染）
   - HTML 内**封面徽章**含 `版本 v0.9` 且 `版本 v0.5` 命中数 = 0（证明步骤 2b 生效）
   - HTML 内 `逐项确认（C1–C23）` 命中数 = 1（旧 HTML 停在 v0.5，无 C9–C16）
   - HTML 内 `在线状态判定延迟 ≤ 45 s` 命中数 = 1
   - **不要用 `| 待定 |` 做 HTML 检查**（2026-09-22 彩排更正）：HTML 由 Markdown 渲染，表格管道已被消费成 `<td>待定</td>`，字面 `| 待定 |` 在 HTML 里**恒为 0**（实测现有 HTML：`| 待定 |`=0 而 `待定`=13）——该检查**没有分辨力**，属空转。要看待定项是否清零，改查 SRS（T4 断言），不查 HTML。
5. **关闭两条 known-issues**：编辑 `docs/known-issues.md`，把 KI-001 与 KI-002 的「状态」列由 `open` 改为 `closed`，并在「发现」列末尾各追加关闭理由：
   - KI-001 追加：`【2026-09-22 关闭】SRS 升 v0.9 后已重跑生成脚本，报告 HTML 与 SRS 同版（v0.9）。`
   - KI-002 追加：`【2026-09-22 关闭】BASE 改为 os.path.dirname(os.path.abspath(__file__))，脚本可在仓库内运行。`
   - **不删除原行**（登记表纪律：关闭 = 改状态 + 补理由）。

**Interfaces**：Consumes = T1–T5 的 SRS 改动（HTML 从 SRS 生成）

**验证期望**

```
$ cd /f/workspaces/AeroFold
$ python -c "import markdown; print('ok')"
ok
$ python docs/build_report.py && echo "exit=$?"
exit=0
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '版本：v0.9' docs/AeroFold-需求规格与技术架构报告.html
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c '逐项确认（C1–C23）' docs/AeroFold-需求规格与技术架构报告.html
1
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'closed' docs/known-issues.md
3
$ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'open' docs/known-issues.md
0
```

> **2026-09-22 自审更正**：原稿此处写 `grep -c 'C1–C23'` → 1，**是假红**——T1 的版本行含「注册表扩容至 C1–C23」、T2 的引言含「逐项确认（C1–C23）」，生成的 HTML 里至少 2 处。改用更具体的 `逐项确认（C1–C23）`（全库唯一）。
>
> **2026-09-22 彩排更正（两处）**：① 断言 3 的 `closed` 期望由 `2` 改为 **3**——`known-issues.md` **第 5 行的治理说明句**本身就含 `` `closed` ``（原句：「关闭 = 状态改 `closed` 并补关闭理由」），实测改前 `closed`=1，关闭两条后 = 1+2 = **3**；`open`→0 仍然正确（改前实测 = 2）。② 断言 4 的 `open` 期望 0 已实测成立。

---

### T8 — 分层验证总表（A1–A8 一次跑完）

画像: 性质=文档; 难度=机械; 领域词=[验证总表, 断言, 哨兵]

> **2026-09-22 彩排新增**：原稿的 Review Focus 与风险登记多处引用「T8 断言 A5/A6/A7/A8」，但**§5 里根本没有 T8**——8 处悬空引用。本任务即为补齐。T1–T7 的验证期望是**逐任务即时核对**；T8 是**收口总跑**，一次给出 PASS/FAIL 全表。

**步骤**

1. 确认 T1–T7 全部执行完毕、各自验证期望已通过。
2. 执行下方脚本（一条命令，自带全部变量定义——`$VAR` 不跨 Bash 调用持久）。
3. 任一行 `FAIL` → 回到对应任务修复，修完**重跑整表**（不要只跑失败项——修复可能带涟漪）。
4. 全 PASS 后把输出粘进台账 `progress.md` 与审计文件。

**断言清单（A 编号与 Review Focus / 风险登记的引用一一对应）**

| 断言 | 含义 | 钉住的失效模式 |
|---|---|---|
| A1.1–A1.3 | SRS 版本头升 v0.9 + 修订日期 + 修订叙事行 | — |
| A2.1–A2.3 | C 注册表扩到 C1–C23（7 行新 C + 引言） | — |
| A3.1–A3.5 | 延迟口径统一 45 s / 48 s / FR-8.10 双阈值 | Review Focus 4 |
| A4.1–A4.6 | Q 表清零 + D 表状态回填 + 交叉指针 | R4 |
| **A5.1–A5.2** | **ac-04 常量同步 15 s → 45 s** | **Review Focus 2** |
| **A6.1–A6.4** | **两条定时链未混改**（P2P 保活层原封不动） | **Review Focus 1 / R5** |
| **A7.1–A7.4** | **4 份冻结文件未被污染** | **Review Focus 3 / R6** |
| **A8.1–A8.4** | **报告 HTML 与 SRS 同版（含封面徽章）** | **Review Focus 5 / R8** |

**验证期望**

```bash
cd /f/workspaces/AeroFold
S=docs/AeroFold-需求规格与技术架构方案.md
H=docs/AeroFold-需求规格与技术架构报告.html
g(){ MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c "$1" "$2"; }
ck(){ [ "$2" = "$3" ] && echo "PASS $1 (=$2)" || echo "FAIL $1: got=$2 want=$3"; }

ck A1.1 "$(g '^> 版本：v0\.9' $S)" 1
ck A1.2 "$(g '^> v0\.9 修订日期：2026-09-22' $S)" 1
ck A1.3 "$(g '^> \*\*v0\.9 修订\*\*' $S)" 1

ck A2.1 "$(g '^| C1[7-9] |' $S)" 3
ck A2.2 "$(g '^| C2[0-3] |' $S)" 4
ck A2.3 "$(g '逐项确认（C1–C23）' $S)" 1

ck A3.1 "$(g '在线状态判定延迟 ≤ 45 s' $S)" 1
ck A3.2 "$(g '判定延迟 ≤ 45 s（15 s × 连续 3 次丢失）' $S)" 1
ck A3.3 "$(g '按钮在 48 s 内变为置灰' $S)" 1
ck A3.4 "$(g '双阈值\*\*，详见 FR-8.17' $S)" 1
ck A3.5 "$(g '默认 30 s 心跳' $S)" 0

ck A4.1 "$(g '| 待定 |' $S)" 1
ck A4.2 "$(MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep '| 待定 |' $S | MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' grep -c 'Q')" 0
ck A4.3 "$(g '已关闭（C4）' $S)" 1
ck A4.4 "$(g '部分关闭\*\*）' $S)" 1
ck A4.5 "$(g '本表为最终裁定权威' $S)" 2
ck A4.6 "$(g '裁定权威在 §10 D[48]' $S)" 4

ck A5.1 "$(g '15 s 置灰' acceptance/ac-04-offline-gating.py)" 0
ck A5.2 "$(g '45 s 置灰' acceptance/ac-04-offline-gating.py)" 2

ck A6.1 "$(g 'keepalive_probe_seconds = 15' $S)" 1
ck A6.2 "$(g 'keepalive_timeout_seconds = 30' $S)" 1
ck A6.3 "$(g '静默 45 s 以上' $S)" 1
ck A6.4 "$(g '15 s 探测 / 30 s 判死' $S)" 4

ck A7.1 "$(g 'C1–C16' docs/plans/2026-09-21-ui-handoff-integration-plan.md)" 4
ck A7.2 "$(g 'C1–C16' .caliber/exec/2026-09-21-ui-handoff-integration-plan/progress.md)" 1
ck A7.3 "$(g 'C1–C16' .caliber/review-logs/2026-09-21-ui-handoff-integration-plan.md)" 2
ck A7.4 "$(g 'C1–C16' docs/learnings/2026-09-21-ui-handoff-ingestion-postmortem.md)" 0

ck A8.1 "$(g '版本 v0\.9' $H)" 1
ck A8.2 "$(g '版本 v0\.5' $H)" 0
ck A8.3 "$(g '逐项确认（C1–C23）' $H)" 1
ck A8.4 "$(g '在线状态判定延迟 ≤ 45 s' $H)" 1
```

> **期望值来源**：A1–A5、A7 的基线全部**实测于 2026-09-22**（A7 四项：4 / 1 / 2 / 0；A2 改前 = 0 / 0；A3.5 改前 = 1；A4.1 改前 = 8）。A6.4 = **4** 是「改前 3 + T3 步骤 4 新增 1」——改前实测 `15 s 探测 / 30 s 判死` = 3，T3 在 FR-8.10 新写的那句含同一子串，故改后为 4。A8.2 有分辨力：`版本 v0.5` 在 SRS 内实测为 **0**，在 HTML 内实测为 **1**（即封面徽章），故该断言专测徽章是否已改。

**Interfaces**：Consumes = T1–T7 全部产出

---

## 6. 执行编排预分配表（exec-forge 路径必产）

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 注入档 | 领域组件 |
|---|---|---|---|---|---|---|---|
| T1 | 文档 | 机械 | inline | 主线程 | `code-reviewer`（独立，审 T1–T5 的 SRS diff，**仅 Spec 轴**） | N/A | `spec-forge`（修订模式：diff 全文 + 涟漪节 + 未触及节抽查）＋ `living-docs-governance`（**仅 §5「update only the role affected」单条指令化注入**） |
| T2 | 文档 | 机械 | inline | 主线程 | 同上 | N/A | `spec-forge`（工序 2 **L2 引用完整性** lint）＋ `living-docs-governance`（§2 单一权威出处） |
| T3 | 文档 | 机械 | inline | 主线程 | 同上 | N/A | `spec-forge`（工序 2 **L3 NFR 缺数值** lint）＋ `living-docs-governance`（§5 阈值变更→更新 Status 角色） |
| T4 | 文档 | 机械 | inline | 主线程 | 同上 | N/A | `spec-forge`（工序 1 第 2 条「Q 表进选材」）＋ `living-docs-governance`（§2「link to the owner rather than copying」） |
| T5 | 文档 | 机械 | inline | 主线程 | 同上 | N/A | `living-docs-governance`（§5 状态回填 ＋「ADR 索引归 History 角色」） |
| T6 | 文档 | 机械 | inline | 主线程 | 同上 | N/A | `living-docs-governance`（**跨文件同步是本任务的核心风险**；§5「update only the role affected」） |
| T7 | 修bug | 集成 | dispatch | `coder` → `general-purpose` | `code-reviewer`（**双轴**：本 plan 唯一的代码 diff） | 指令化 | `living-docs-governance`（§4「生成物与源文档一致性核对」）＋ `code-review` |
| T8 | 文档 | 机械 | inline | 主线程 | `code-reviewer` | N/A | 无 |

> **2026-09-22 彩排更正两处**：
> ① **补上 `spec-forge`**——`.caliber/routing.yaml` 的**第一条** route 就是它（stages 覆盖 plan/implement/review，keywords 含「SRS 增量修订」「NFR 数值阈值口径」「Q 表进选材」「修订模式范围」），是本任务最贴合的领域组件；原稿的预分配表与 §8 裁定节**都没提它**，属编排层漏消费（caliber §动态组合：路由命中候选须在 dispatch 边界消费或显式弃用）。
> ② **`intent-driven-development` 从 implement 移到 review**（见 §8 裁定节）——其自身触发条件明确排除「acceptance conditions are already clear」的情形，而 48 s 已由用户拍板；且它产出**新的 AC 文本**，与 Global Constraint 3 冲突。

**为什么 T1–T6 全 inline**：caliber §动态组合 第 3 条——判断类/组合复杂收回主线程。本 plan 的编辑全部是**精确串匹配 + 上下文判断**（如「只替换到分号为止」「保留双阈值字样」），机械 dispatch 反而增加误改风险；且 7 个任务共享同一份 SRS 的连续行区间，inline 可保证锚点不漂移。**收回不等于免审**——T1–T6 完成后统一派 `code-reviewer` 审 SRS diff（预分配表审查者列已钉）。

**T7 例外为 dispatch**：它是独立的 Python 脚本修复 + 一次生成运行，与 SRS 编辑无共享锚点，且需真实执行（pip install / 跑脚本），适合 dispatch 并保留独立审查。

---

## 7. 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | `markdown` 模块装不上（网络/权限） | T7 无法执行 → 报告 HTML 停在 v0.5，KI-001/KI-002 无法关闭 | 高（可回退到方案 B：宣布冻结 + 加横幅） | 装失败则**停**，上报用户改选方案 B |
| R2 | `build_report.py` 的 SVG 锚点正则与现 SRS 不匹配 | 生成中途异常或产出缺图 | 高（脚本未提交前） | 生成失败则**停**，不手改 HTML；上报用户 |
| R3 | 某条 Edit 的锚点串在文件中**不唯一** | 改错位置 | 高（`git diff` 可查、可 revert） | Edit 报「not unique」即停，改用带上下文的更长锚点 |
| R4 | 执行者用全文替换 `\| 待定 \|` | 7 处 Q 行状态被批量改成同一个值 | 高 | T4 步骤 2 已显式禁止；T8 断言逐 Q 号核对 |
| R5 | 执行者顺手「统一」了 P2P 保活层的 15 s/30 s | 引入真实语义 bug（两条定时链混同） | 高 | T3 步骤 6 防误改清单 + T8 断言 A6 哨兵 |
| R6 | 对冻结文件做全局替换 | 已执行 plan 的验证证据链自相矛盾 | 高 | Global Constraint 2 + T6 冻结哨兵断言 |
| R7 | §2.1 竞品表的「待定」形态恰为 `\| 待定 \|` | T4 断言 1（期望 0）假红 | 高 | T4 断言 1 已附「执行前先跑一次确认」的前置动作 |
| R8 | 报告 HTML 重跑后仍与 SRS 不一致（脚本缓存/路径错） | 留下一个「看起来更新了但实际没有」的产物 | 高 | T7 步骤 4 四项核验 + T8 断言 A8 |
| R9 | `pip install` 需要网络，本机可能受限 | 同 R1 | 高 | 同 R1 |

---

## 8. 技能消费裁定节

来源：plan-forge 工序 4 彩排 Phase 2 技能消费建议表 → 编排者逐条裁定。**预绑定 = 默认消费；dispatch 边界偏离须记 ledger Ruling。**

| 任务 | 彩排建议 | 裁定 | 理由 |
|---|---|---|---|
| T1–T4 | `spec-forge`（修订模式 / 工序 2 L2 / 工序 2 L3 / 工序 1 第 2 条） | **采用** | 路由表第一条命中，是本任务最贴合的领域组件；其四项能力（涟漪节范围、ID 引用完整性、NFR 缺数值 lint、Q 表进选材）与 T1–T4 的动作形态一一对应。**原稿漏消费，本次补上** |
| T1–T6 | `living-docs-governance` | **采用，但收窄为单条注入** | 只取 §2「one canonical owner per fact / link rather than copy」与 §5「update only the role affected」两条，**指令化注入**。**弃用其 §1–§3**（inventory / assign four roles / wire harness）——那是 maintain 期一次性治理动作，本仓库四角色已就位（AGENTS.md + CONTEXT.md + docs/README.md + SessionStart hook），整篇 Read 会把 139 行治理正文灌进编辑任务上下文 |
| T3 | `intent-driven-development`（implement 期） | **弃用（implement），保留为 review 期 rubric** | 其自身触发条件明写「Do not trigger for … implementation requests whose **acceptance conditions are already clear**」，而 48 s 已于 2026-09-22 由用户拍板；且其 Quick Capture / Full Acceptance Brief 都会产出**新的 AC 文本**，与 Global Constraint 3「不新增/删除需求条款」直接冲突。review 期仅取「性能阈值须有测量条件与可观测证据」一条作 rubric |
| T1–T7 | `code-review` | **采用，但仅 Spec 轴** | Spec 轴（requirements asked for but missing/partial + scope creep）正对 Global Constraint 3 的核对。**弃用 Standards 轴**——其对象是代码 hunk，T1–T6 的 diff 是 Markdown 正文，Fowler smell 基线无对象；且该 skill 前置 `docs/agents/issue-tracker.md` 在本仓库不存在。T7 是本 plan 唯一的代码 diff，**双轴全用** |
| T8 | 无 | **无** | 验证总表是机械跑脚本，无组件能力相交 |

**弃用建议（彩排产出，编排者确认）**

| 任务 | plan 已有候选组件 | 弃用理由 |
|---|---|---|
| T3 | `intent-driven-development` | 见上表第 3 行 |
| T1–T6 | `code-review` 的 Standards 轴 | 见上表第 4 行 |
| T1–T5 | `living-docs-governance` §1–§3 | 见上表第 2 行 |
| 全体 | `spec-forge` 的「证据两态标记【证据】/【假设·验证=】」 | 命中但**不适用**：该能力要求往 SRS 正文**追加标记串**，属 Global Constraint 3 禁止的「新增正文」；且本批数值（45 s / 48 s / 7 天 / 9）均已由需求方裁定，不存在「无来源需标假设」的情形 |
| T6 | `spec-forge` 的「引用状态解析（孤儿/悬空引用）」 | 命中但**不适用**：该能力作用于 SRS **内部**引用图（doc_graph），而 T6 改的是 SRS 之外的 4 个文件，无图可解析 |
| T3/T4 | `intent-driven-development` 的「AC-NNN 四要素」 | 命中但**不建议**：把 §8.3 条目 4 重写成「场景/动作/期望/验证方法」四要素属范围蔓延（本任务只改数字与口径） |
