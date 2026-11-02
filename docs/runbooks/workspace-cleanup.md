# workspace-cleanup — 工作区磁盘清理操作步骤

> 何时读：盘占用 >80% 或余量 <15G（全量体检）；构建前余量 <10G（轻量档）；campaign 批关账；e2e 跑完。
> **产物树清单与「可弃/保留」判据的唯一权威 = AGENTS.md「工作区清理纪律（磁盘）」**——本文只写操作步骤，不重复清单。
> 本批踩的坑与实证 = `docs/learnings/2026-11-03-disk-cleanup-reference-check-and-precedent-ruling.md`；台账范式 = `.caliber/exec/<日期>-<主题>/ruling.md`。

---

## 0. 两个档位

| 档 | 触发 | 动作范围 |
|---|---|---|
| 轻量 | 会话收尾 / 余量 <10G | 删三树 `debug/incremental/`（纯增量缓存） |
| 全量体检 | 余量 <15G 或盘占用 >80% | 按本文 §1–§7 全流程 |

## 1. 取基线（两件都要，删后要比对）

```bash
df -h /f                      # 磁盘余量基线
git status --porcelain > /tmp/cleanup-baseline.txt   # 工作树基线
```

**基线不取 = 删后无法证明没误伤**（`git status` 是唯一能证明「只删了 gitignore 覆盖物」的证据）。

## 2. 枚举候选（按 AGENTS.md 地图逐棵走，别只记 cargo 三树）

实测另有 4 棵产物树极易漏：两棵 Android 交叉编译子树（`target/{aarch64,x86_64}-linux-android/`）、Gradle 树（`gen/android/app/build/`）、仓根 `.gocache/`。逐项测体积：

```bash
# 逻辑大小（PowerShell，1MB=1048576B）
powershell -NoProfile -Command "Get-ChildItem -LiteralPath '<path>' -Recurse -Force -File | Measure-Object -Sum Length"
```

## 3. 每候选过三闸 + 四区引用核查

```bash
git check-ignore -v <path>    # 闸①：须被 ignore
git ls-files <path>           # 闸②：须输出 0（无 git 跟踪件）
grep -rn --binary-files=without-match -F "<path>" \
  docs/ .campaign/evidence/ .campaign/program/ .caliber/exec/ 2>/dev/null
                                # 闸③：四区全扫，须零命中
```

**四区缺一不可**：`docs/`（需求/架构/runbook/plan）、`.campaign/evidence/`（单元证据档）、`.campaign/program/`（台账与裁定件）、`.caliber/exec/`（caliber 台账）。
漏 `.campaign/program/` 曾致**不可逆误删**（2026-11-03 删掉被 `AN-07-pause-note.md:5` + `AN-08-refinement-ruling.md:7,12` 指认的证据 PNG，全树无副本）——**「无引用」断言必须四区全扫后才可写下**。

跨目录**同名不同件**（`stop-screen.png` vs `r3-recv-settings.png`）必须逐件按完整路径核对，不得按主题近似推定二者等价。

## 4. 命中即改判 protected

| 命中 | 处置 |
|---|---|
| 任一区有引用 | protected（体量小不是删除理由） |
| 历史批关账**裁定结果**保留 | protected（先例裁定优先，见 §4.1） |
| runbook / 交付物台账登记件（带 sha256/md5 双锚） | protected（版本旧 ≠ 未登记） |
| 证据以 md5/文件名引用为**参照物** | protected |
| 证据文本**明写授权**且授权条件已成就（如 "delete on unit closure" + 单元已 `unit_end`） | 可删 |

### 4.1 先例裁定优先

同一目录内「待裁项（deferred）」与「裁定结果」冲突 → **以后者为准**；跨批次 → 后批裁定优先。
实证：`.campaign/evidence/android/an08/execution-log.md:62`（待裁「随批关账清理」）被 `.campaign/evidence/android/an08-mobile-ui.md:97`（裁定保留）改写——**差 3 行字，结果相反**。查历史留痕时，裁定件本身（`*-result.md` / `*-refinement-ruling.md` / `*-pause-note.md`）必查，不能只查执行日志。

### 4.2 「零引用 + 内容重复」≠ 可删

交付包可重打性未验证时，别删「打包源」：`server/delivery/dist/pkg/` 与 `dist/images/` 内 tar.gz 逐字节相同，但 `dist/pkg/` 是「zip 打包源」这一自证结构的组成部分，删它会断掉自证链。

## 5. 删除前检查

```bash
tasklist | grep -iE "cargo|rustc|tauri|gradle|java"   # 须为空
grep -rnE -- "--key [A-Z0-9]{8}" .gotmp/ .campaign/evidence/ 2>/dev/null
```

- **进程**：有构建进程在跑 → 停。
- **密钥（G4）**：命中明文钥的 scratch 件**先轮换钥再删**，不得只删不转。key-scan 范围必须含 scratch（`.gotmp`）**与**证据全域——「归档已脱敏」**不蕴含**「scratch 已脱敏」，两者是独立介质。

### 5.1 关于 trash 语义的显式裁定

`file-hygiene` skill 铁律是「永不真删除，一律移 trash」。**本项目清理不采用**：同盘（F:）trash = **回收 0 字节**，与「腾空间」目标直接冲突；AGENTS.md 对构建树明确用真删语义（「删三树 `debug/`」）。
**通用判据**：cleanup 工具的「可回滚」设计默认 trash 与源**不同卷**；同卷时该设计变成纯开销，须显式裁定覆盖。

## 6. 分批执行 + 逐批双验证

按体量从小到大分批（先零成本缓存，后 debug 树，最后大件），**每批后立刻**：

```bash
df -h /f
git status --porcelain
```

真删（PowerShell）：

```powershell
Remove-Item -LiteralPath '<path>' -Recurse -Force
```

**独立复核若要发生，必须先于删除**——审查与执行并行 = 审查窗口消失（2026-11-03 实证：审查席在删除执行中才送达警报，已执行部分无法撤回）。

## 7. 删后验收（三项全绿才算完成）

1. `df -h /f` — 余量回升；
2. **protected 清单逐个复验存活**（release 五树 / `gradle.properties` / `wrapper/` / AVD / 证据锚定件 / 交付件 md5）；
3. `git status --porcelain` 与 §1 基线**逐字比对**。

交付件完整性抽验：`md5sum server/delivery/dist/images/*.tar.gz` 与删前同值。

> **度量口径**：`Get-ChildItem | Measure-Object -Sum Length` 记的是**逻辑大小**，`df` 才是实收——两者可差数 GB（稀疏/共享计量）。**验收一律以 `df` 为准**，不要为「对齐估算值」去凑数。
>
> **找「同尺寸副本」时**：`find -size -260k -size +257k` 匹配的是**取整到 1K 块**的区间，会出假阳性（实测命中过一个 264,473 B 的他项目文件）。用 `-size <N>c`（c = 字节）做精确筛选；对回收站件还要读配对的 `$I` 元数据（`strings -el` 解 UTF-16LE 原始路径）确认来源。

## 8. 留痕

台账 `.caliber/exec/<日期>-<主题>/ruling.md` 记：删了什么 / 留了什么 / **依据哪一行** / 估算 vs 实收 / 遗留待裁定项 / 不可逆损失登记。
plan 落 `docs/plans/<日期>-<主题>-plan.md`。

## 9. 本批实证（2026-11-03）

F: 95% → 73%（8.0G → 42G avail），实收 **33.2 GB**，工作区 ~50 GB → 15.3 GB。17 条删除候选，38 项 protected 逐件复验全活，交付 tar md5 未变。
不可逆损失 1 件（§3 的 PNG）——已登记；影响面界定：AN-08 证据链「9 屏 CDP 截图 + metrics.json」半边完整，仅「系统级截屏」补充视角丢失。
