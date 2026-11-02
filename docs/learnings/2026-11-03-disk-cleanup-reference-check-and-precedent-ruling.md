# 磁盘清理批：引用核查面漏扫致误删（不可逆）+ 先例裁定改写待裁项

> 事件：2026-11-03 磁盘清理批（caliber ML，标准管线，F: 盘 95% → 73%）。
> 台账 `.caliber/exec/2026-11-03-disk-cleanup/ruling.md`；plan `docs/plans/2026-11-03-disk-cleanup-plan.md`。
> 交付物：17 条删除候选 / 实收 33.2 GB / 工作区 ~50 GB → 15.3 GB。**本篇记录的是本批踩的坑，不是成功经验。**
> 适用：任何「按目录删产物/删临时件」类操作前；写清理 plan 的引用核查段时；评审他人清理清单时；判断某产物树是否「可弃」时。

---

## 一、坑 1（最贵）：引用核查漏扫 `.campaign/program/` → 误删证据资产，不可逆

### 事实

本批删除 `.gotmp/an07/stop-screen.png`（258,343 B）与 `screen-now5.png`（4,745,310 B）。
其中 `stop-screen.png` 被三处指认：

- `.campaign/program/AN-07-pause-note.md:5`——「已采集 UI 普查资产留存 `.gotmp/ui-survey/`（9 屏 CDP 截图 + metrics.json）与 `.gotmp/an07/stop-screen.png`（系统级截屏）」
- `.campaign/program/AN-08-refinement-ruling.md:7`——「资产 = `.gotmp/ui-survey/`（9 屏 CDP 截图 + metrics.json）+ `.gotmp/an07/stop-screen.png`（系统级截屏）。视口 392×851（dpr 2.75）」
- `.campaign/program/AN-08-refinement-ruling.md:12`——「L4 桌面排版直搬：设置页「标签|值」两栏值侧被挤成 4-6 字竖条（stop-screen/r3 实证）」

`.campaign` 全树 `find` **零副本**。

### 根因（不是「搜得不够」，是「不知道有几处」）

我的引用核查只 grep 了 `docs/` 与 `.campaign/evidence/`，**漏了 `.campaign/program/`**。
本项目文档分布在**四处**：

| 区 | 装什么 | 我是否扫 |
|---|---|---|
| `docs/` | 需求/架构/runbook/plan | ✅ |
| `.campaign/evidence/` | 单元证据档 | ✅ |
| **`.campaign/program/`** | **台账 + 裁定件（brief/result/refinement-ruling/pause-note）** | ❌ **漏** |
| `.caliber/exec/` | caliber 台账 + plan 产物 | ❌ 漏（本批侥幸无命中） |

而「被引用的资产」恰恰只被台账区指认——证据档本身不必然提到它。**只查证据区，等于只查了引用的一半。**

### 代价（不可逆，恢复路径实测全失败）

| 恢复尝试 | 结果 |
|---|---|
| 回收站（Shell.Application 枚举） | 空（`Remove-Item -Force` 不入回收站） |
| **回收站（`$I` 元数据全量扫）** | **零命中**——遍历全部 SID 目录下 `$I*` 元数据（内含原始路径 UTF-16LE），无一条含 `stop-screen` / `an07` / `gotmp`；全回收站无一件 258,343 B。**证：该件从未进过回收站** |
| F: 卷影副本 | `vssadmin list shadows /for=F:` → **零命中**（「找不到满足查询的项目」） |
| 仓内同名/同尺寸副本 | `find` 零命中 |
| F:\backups（1.2 GB） | 与该件无关 |
| F: 全盘精确字节扫描（`-size 258343c`，全深度） | 零命中（exit=0，遍历扫完非中断） |

**恢复路径判定的方法论坑（本次实测踩到）**：`find -size -260k -size +257k` 匹配的是**取整到 1K 块**的区间，不是精确字节——用它搜「同尺寸副本」会产出**假阳性**（本批命中 `page_014.png`，实测 264,473 B，原始路径 `F:\workspaces\fw_esp32_ecosystem\docs\protocol\_pdf_check`，与本项目无关）。
**正确做法**：①用 `-size <N>c`（c = 字节）做精确字节筛选；②对回收站件读配对的 `$I` 元数据（`strings -el` 解 UTF-16LE 原始路径）交叉确认来源；③两者都过才认候选。

**影响面（诚实界定）**：`.gotmp/ui-survey/` 的 9 屏 CDP 截图（`r0`–`r4`/`s0`–`s4`）+ `metrics.json` 全部在盘 → AN-08 证据链「9 屏 CDP 截图 + metrics.json」半边**完整**；丢失的仅是「系统级截屏」这一补充视角（真机系统层状态栏压顶的原生取证）。AN-08-refinement-ruling.md:7 那句「资产 = A + B」现在半边悬空。

### 纪律（已回写 AGENTS.md「引用核查面必须全覆盖」）

1. 「无引用」断言**必须四区全扫**后才可写下——`docs/` + `.campaign/evidence/` + `.campaign/program/` + `.caliber/exec/`。
2. 每个删除候选跑一遍四区 grep，**命中即改判 protected**，不做「主体看起来是临时件」的推定。
3. 跨目录引用**同名不同件**（`stop-screen.png` vs `r3-recv-settings.png`）必须**逐件按路径**核对，不得按主题近似推定二者等价。
4. 删除是终态：判断必须在删**之前**完成。删后才发现引用，只能登记不可逆损失，不能补救。

### 同批的连带教训：审查与执行并行 = 审查窗口消失

独立审查席在删除**执行中**才送达警报（它实测到 `df` 已从 8.0G 变 42G，Tier A/B 已全 gone）。
删除类操作若要独立复核，**审查必须先于执行**，或至少在执行前完成对**剩余项**的复核；边审边删会让审查只能事后追认。
（本次侥幸：审查席复核已执行部分，确认 23 条候选中已执行部分均合规；但 H1 那一项已无法挽回。）

---

## 二、坑 2：同一份文件里的「待裁项」与「裁定结果」冲突 —— 读漏裁定行会误删

### 事实

`.campaign/evidence/android/an08/execution-log.md:62` 写：「deferred（1 条）：T7 一次性锚脚本 an08-t7-anchor.mjs 留 .gotmp/uiforge（T8 真机档复跑同形可用，**随批关账清理**）」。

我据此判定 `.gotmp/uiforge/`、`.gotmp/an08-t8/`、`.gotmp/ui-survey/` 可删。**但同一批次的最终裁定在另一个文件的另一行**：

`.campaign/evidence/android/an08-mobile-ui.md:97`（AN-08 批关账留痕）——「复跑锚脚本**保留** `.gotmp/ui-survey/`+`.gotmp/an08-t8/`（<25M 且为**证据面 reproducibility 指针**，T7『随批关账清理』条**以此裁定改写——证据引用优先**）」。

`:62` 是**待裁项**（deferred，附「随批关账清理」的初始倾向），`:97` 是**裁定结果**（保留）。我读了前者，没读后者。**差 3 行字，结果相反。**

旁证（说明这不是孤例）：`an08-mobile-ui.md:43` + `an08/execution-log.md:87` 两处把这两目录的**脚本路径**登记为证据形组成部分（「证据形=叙述+截图+**脚本路径**」）；`docs/designs/fidelity-report.md:228` 以 `.gotmp/uiforge/an08-desktop-gates.mjs` 为桌面三闸 11/11 PASS 的 harness 引用。

### 纪律

1. 清理前**必查历史批关账留痕**，且要查**裁定件本身**（`*-result.md` / `*-refinement-ruling.md` / `*-pause-note.md`），不只查执行日志。
2. 同一目录内「待裁项」与「裁定结果」冲突 → **以后者为准**；跨批次 → 后批裁定优先。
3. 「证据引用优先」是本项目的默认序：引用一条就足以改判 protected，体量小不是删除理由。

---

## 三、坑 3：runbook 的**交付物台账**登记件 ≠ 临时件

`docs/runbooks/bundle-ops.md:62` 把 `AeroFold_0.1.0_x64-setup.exe`（7,020,403 B + sha256 `5d8535ff…`）列为**安装介质清单条目**。
我初判「v0.1.0 旧 setup.exe，当前版本 v0.3.0+ → 旧版残留可删」。但它是**已登记的交付物**，有字节数 + sha256 双锚。
**版本旧 ≠ 未登记**。runbook/交付台账里出现的件，是交付链的一环。

同理 `.campaign/evidence/.../34-send-leg-v2-md5.txt` 末行「physical file retained at recv-pc-v2/ for re-review; **delete on unit closure**」——
这是证据**自带的删除授权**，且授权条件（AN-07 `unit_end`）已成就 → 该件可删（60 MB）。
同一目录下 `recv-pc-sendleg/` 却被 `26-send-leg-v1-salvage-md5.txt` 以 md5 `2ec17eac…` 引用为**参照物** → 保留。
**同目录同形态两件，一件授权删、一件必须留，判据在证据文本里逐条写明。**

---

## 四、坑 4：交付包的可重打性未验证 → 别删「zip 的打包源」

`.campaign` 未验证 `server/delivery/dist/` 可重打（2026-10-30 报告：仓内**无打包脚本**，`rg "docker save|aerofold-images|delivery"` 零命中；唯一流程记载在 learnings 里，可复现性**未确定**）。
`dist/pkg/` 内 tar.gz 与 `dist/images/` 下**逐字节相同**（md5 `2b377914db7dab06f11f90d0caf7dfe4` 双向实测），
但 `dist/pkg/` 树是「zip 的打包源」这一**自证结构**的一部分（zip 内含 `aerofold-server/` 全树）。
**零引用 + 内容重复 ≠ 可删**：可重打性未验证时，删「源」会断掉自证链。
本批按保守口径保留（体量 177 MB，收益小、风险不对称）。

---

## 五、坑 5：同盘「移 trash」= 回收 0 字节

file-hygiene skill 铁律 2：「永不真删除：一律移 `.file-hygiene/trash/<ts>/`」。
本任务目标是**腾磁盘**，把 20 GB cargo 缓存移到同一 F: 盘的 trash 目录 = **回收 0 字节**，与目标直接冲突。
项目自身的成文纪律（AGENTS.md §工作区清理纪律）对构建树用真删语义（「删三树 `debug/`」）。
**裁定**：构建树按项目纪律真删 + 每批 `df`/`git status` 双验证 + 逐件 `test -e` 复验保留件；
散落小件（体量可忽略）同样真删——其本体已归档或可重下，不需要用 trash 语义换回滚。

**通用判据**：cleanup 工具的「可回滚」设计默认假设 trash 与源**不同卷**；同卷时该设计变成纯开销，须显式裁定覆盖。

---

## 六、附带发现（卫生，非磁盘）

`.gotmp/an07/` 下 10 个原始 log 含**未脱敏明文 8 位钥**（`--key [A-Z0-9]{8}` 命中），
而归档目录 `.campaign/evidence/android/an07-logs/` 同一模式**命中 0**（已脱敏）。
按 `docs/learnings/2026-10-18-tauri-desktop-drive-and-evidence-window-lessons.md` §四 G4 纪律②
「key-scan 范围必须含 scratch（.gotmp）与证据全域」= **scratch 侧明文钥残留**，是 G4 违反。
处置纪律（已回写 AGENTS.md 红线）：删 scratch 前先 key-scan 扫 `.gotmp` + 证据全域，
命中明文钥的件**先轮换钥再删**，不得只删不转。

**推导**：G4 纪律②的存在本身说明「归档已脱敏」**不蕴含**「scratch 已脱敏」——
两者是独立的两份介质，脱敏只发生在归档那一份上。

---

## 七、度量纪律：`du` 逻辑大小 ≠ `df` 实收

计划估算 38.44 GB，实收 **33.22 GB**，差 5.2 GB。原因是 `Get-ChildItem | Measure-Object -Sum Length` 记的是**逻辑大小**，
而 gradle `caches/` 的 `modules-2` / 版本缓存与 cargo `deps/` 内 rlib 与 lib 存在**共享计量与稀疏**。
**验收一律以 `df` 为准**，不做「估算值 vs 实收」的强制对齐——差值本身有解释，别去凑。

---

## 八、批关账清理的执行清单（下次直接照用）

1. `df -h /f` 取基线；`git status --porcelain` 取基线（两件都要，删后要比对）。
2. 枚举候选：按「编译缓存地图」列全产物树（含 Gradle/Go/独立 crate 树，别只记 cargo 三树）。
3. 每候选过三闸：①`git check-ignore -v` ②`git ls-files`（须 0）③**四区引用 grep**（`docs/` + `.campaign/evidence/` + `.campaign/program/` + `.caliber/exec/`）。
4. 命中引用 → protected；命中「先例裁定」→ 保留；命中「交付台账登记」→ 保留；命中「md5 参照物」→ 保留。
5. 只在**证据文本明写授权**（如 "delete on unit closure"）且授权条件已成就时，才可删证据指认的件。
6. **删前**：`tasklist` 核无 cargo/rustc/tauri/gradle/java。
7. 分批删，每批后 `df` + `git status` 双验证。
8. **删后**逐个 `test -e` 复验 protected 清单（含 release 树 / 代理配置 / wrapper / AVD / 交付件 md5 / 证据锚定件）。
9. 独立复核若要发生，**必须先于删除**（见坑 1 末段）。
10. 台账记：删了什么 / 留了什么 / **依据哪一行** / 估算 vs 实收 / 遗留待裁定项。

---

## 遗留（本批未做，待用户裁定）

- `.gotmp/an07/` 10 个 log 的明文钥：需轮换 + 补脱敏后归档，再删 scratch。
- `.gotmp/avd/`（4.78 GB）+ `.gotmp/gradle-home/wrapper/`（0.43 GB）：重建需 SDK 下载 / 7897 代理（AN-01 K2/K4 实证断流）。
- `.gotmp/ui-survey/` chrome profile（0.49 GB）：独立审查席判「可删但需留痕」（裁定对象是锚脚本，profile 是浏览器运行态）。
- `.campaign/evidence/android/an07-logs/` 缺失件说明：为 `stop-screen.png` 悬空引用建落点记录（属新增证据面文件）。
