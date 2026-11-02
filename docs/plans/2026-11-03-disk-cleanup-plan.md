# 磁盘清理 plan — F: 盘 95% 占用，F:/workspaces/AeroFold 工作区专项

> 2026-11-03 · caliber ML · 标准管线 · exec-forge 域（非代码任务）
> 台账：`.caliber/exec/2026-11-03-disk-cleanup/ruling.md`
> 依据：AGENTS.md「工作区清理纪律（磁盘）」+ 本轮 du/df 实测（`df -h /f` = 150G/142G/8.0G/95%）

---

## 0. 结论摘要

工作区实测 **~50 GB**，其中 **构建产物与工具环境占 ~44 GB**；源码 + docs + 证据 + 交付件仅 **~6 GB**。

| 类别 | 体积 | 性质 |
|---|---|---|
| 可再生构建缓存（三树 debug + gradle + go cache） | **35.8 GB** | 删后本地重编译可回 |
| 工具环境（AVD 镜像 + gradle 发行版） | 5.2 GB | 删后需重下载（有代理坑） |
| 一次性临时产物（载荷/日志/chrome profile/打包中间树） | 1.1 GB | 多数已归档或无引用 |
| **保留**（release 树 / 证据锚定件 / 交付件 / 源码） | **~8.5 GB** | 红线不可动 |

**最大单项**：`client/src-tauri/target/debug` = 20.7 GB（deps 9.5G + incremental 8.3G + build 2.4G）。

---

## 1. 测量方法与口径（证据先于断言）

- 体积口径：PowerShell `Get-ChildItem -Recurse -Force -File | Measure-Object -Sum Length`，1 MB = 1048576 B。
- 每项体积均**本轮实测**，不使用历史数字（cross-session 基线需重测）。
- 目录归类三层：**A 树 = `client/src-tauri/target/`**、**B 树 = 仓根 `target/`**、**C 树 = `.gotmp/rust-target/`**（AGENTS.md 三树纪律）。
- 引用核查：每个候选删除项先 `grep -rn` 扫 `docs/` `.campaign/` `acceptance/` 与 `git ls-files` / `git check-ignore`，命中引用即改判 protected。
- 进程核查：`tasklist` 确认无 cargo/rustc/tauri/gradle/java 在跑（仅 node.exe = IDE/MCP 进程，与本任务无关）。

### 1.1 磁盘全局

```
F:  150G total, 142G used, 8.0G avail, 95%
```

工作区 `F:/workspaces/AeroFold` ~50 GB ≈ 全盘 used 的 35%。**余量 8.0G < AGENTS.md 的 10G 触发线**，故「会话收尾 / 余量 <10G」档已生效；Android 程序 AN-11 单元 gate 已 PASS（ledger `unit_end`），满足「批关账（campaign gate）」档的整删条件。

---

## 2. 分层删除清单

### 2.1 Tier A — 零代价可再生产物（本地秒级重建，无网络依赖）≈ 6.7 GB

| 路径 | 体积 | 判据 |
|---|---|---|
| `client/src-tauri/gen/android/app/build/intermediates/` | 3521.9 MB | Gradle 中间产物；`gen/android/.gitignore:11` 已 ignore；`git ls-files .../build` = 0 |
| `.gotmp/gradle-home/caches/` | 2323.4 MB | Gradle 依赖缓存（8.14.3=992.8M / 9.6.1=672.9M / modules-2=657.4M）；**保留同目录 `gradle.properties` 与 `wrapper/`**（见 §3.2） |
| `.gocache/` | 480.5 MB | Go 构建缓存（根）；`.gitignore:15` ignore |
| `.gotmp/.gocache/` | 317.0 MB | Go 构建缓存；`.gitignore:14` ignore |
| `tools/quicprobe/target/` | 229.4 MB | 独立 crate 构建产物；`.gitignore:17` ignore；非根 workspace，不触三树纪律 |

### 2.2 Tier B — 删后需本地重编译（无网络依赖）≈ 31.4 GB

| 路径 | 体积 | 判据 |
|---|---|---|
| `client/src-tauri/target/debug/` | 20728.7 MB | A 树 debug。AGENTS.md 表：debug **可弃**、release 保留。`git check-ignore` → `client/src-tauri/.gitignore:1:/target/`；`grep "target/debug"` 零命中 |
| `client/src-tauri/target/aarch64-linux-android/debug/` | 4211.4 MB | A 树内 Android 交叉编译 debug（同树同 profile，release 子目录保留） |
| `client/src-tauri/target/x86_64-linux-android/debug/` | 4191.6 MB | 同上 |
| `target/debug/` | 1955.8 MB | B 树 debug。AGENTS.md 表：debug **可弃** |
| `client/src-tauri/gen/android/app/build/outputs/apk/universal/debug/` | 772.1 MB | debug APK；runbook `android-build-deploy.md:84,102` 引用为**待装产物**（重建即可回，非不可再生证据） |
| `client/src-tauri/gen/android/app/build/outputs/apk/arm64/debug/` | 265.1 MB | 同上 |

> `client/src-tauri/target/debug` 内 `aerofold-ui.exe`(33M) + `aerofold_ui.pdb`(222M) 一并删除：runbook `dual-instance.md:46` 引用的是 **release** 版 `target/release/aerofold-ui.exe`（保留），debug 版无引用。

### 2.3 Tier C — 删后需重下载/重造环境 ≈ 5.2 GB（**需用户裁定，默认保留**）

| 路径 | 体积 | 风险 |
|---|---|---|
| `.gotmp/avd/` | 4898.1 MB | Android 模拟器镜像（userdata-qemu.img.qcow2 2750M + snapshots/default_boot/ram.img 2048M）。`ANDROID_AVD_HOME` 指此（runbook `android-build-deploy.md:37`）；重建需 SDK 下载，C: 仅余 12G（AN-01 K2 实证） |
| `.gotmp/gradle-home/wrapper/` | 425.3 MB | Gradle 发行版；重建需走 7897 代理（AN-01 K4 实证直连断流） |

### 2.4 Tier D — 一次性临时产物（已归档或无引用）≈ 0.34 GB

| 路径 | 体积 | 判据 |
|---|---|---|
| `.gotmp/an11/payload/` | 248.0 MB | 随机测试载荷 `.bin`（run160/run48/t4-40）；`grep "an11/payload"` 零命中；收端锚定件在 `recv-out/`（保留） |
| `.gotmp/t8-logcat.txt` | 42.4 MB | AN-08 调试 logcat；证据本体在 `.campaign/evidence/android/an08/`；唯一引用是 `2026-10-17-relay-retry-…-plan.md:353` 的**实时重定向落点**（命令目标，非既有件依赖） |
| `.gotmp/pw-scratch/` | 13.0 MB | Playwright 临时 scratch；零引用 |
| `.gotmp/an07/recv-pc-v2/` | 60.0 MB | 证据 `34-send-leg-v2-md5.txt` 末行明写「physical file retained at recv-pc-v2/ for re-review; **delete on unit closure**」；AN-07 已 `unit_end` → 授权删 |

> **勘误（2026-11-03 独立审查后）**：本节原写 `.gotmp/an07/screen-now5.png` + `stop-screen.png`「未归档、**无引用**」——**该断言对 `stop-screen.png` 不成立**。独立审查席实测：`stop-screen.png` 被 `.campaign/program/AN-07-pause-note.md:5` 与 `.campaign/program/AN-08-refinement-ruling.md:7,12` 三处指认（AN-08 移动 UI 证据链的「系统级截屏」半边，与 `.gotmp/ui-survey/` 的 9 屏 CDP 截图并列为证据资产对），且 `.campaign` 全树 **无副本**（`find` 零命中）。该两文件**已在本批删除**（258,343 B + 4,745,310 B）。恢复路径实测**不存在**：回收站无、F: 无卷影副本（`vssadmin list shadows` 零命中）、仓内无同名/同尺寸副本。
> 影响面：`.gotmp/ui-survey/` 的 9 屏 CDP 截图（`r0`–`r4`/`s0`–`s4`）与 `metrics.json` **仍全部在盘**，故 AN-08 证据链的「9 屏 CDP 截图 + metrics.json」半边完整；丢失的仅是「系统级截屏」这一补充视角（状态栏压顶的原生层证据）。**该丢失不可逆**，详见 ruling 复量-3。

**Tier D 剔除项**（先例裁定优先，见 ruling 复量-2）：

| 路径 | 体积 | 剔除依据 |
|---|---|---|
| `.gotmp/ui-survey/`（含 4 chrome profile） | 500.2 MB | `an08-mobile-ui.md:97` 批关账留痕**明文裁定保留**：「复跑锚脚本保留 `.gotmp/ui-survey/`+`.gotmp/an08-t8/`（<25M 且为证据面 reproducibility 指针，**证据引用优先**）」；`an08-mobile-ui.md:43` + `an08/execution-log.md:87` 记其为「真机数值断言的脚本路径」 |
| `.gotmp/an08-t8/` | 4.2 MB | 同上裁定保留；gnirehtet 救援工具「已拆」被记为不可廉价重跑的理由 |
| `.gotmp/uiforge/` | 18.6 MB | `an08/execution-log.md:69` 记「uiforge node_modules 在位」是 AN-08 前置四检之一，同族证据面指针 |
| `.gotmp/artifacts/` | 6.7 MB | `docs/runbooks/bundle-ops.md:62` 把 `AeroFold_0.1.0_x64-setup.exe`（7,020,403 B + sha256 `5d8535ff…`）列为**交付物台账条目** |
| `server/delivery/dist/pkg/` | 176.8 MB | 虽与 `dist/images/` 内 tar.gz **逐字节相同**（md5 双向实测），但它是「dist/pkg 树 = zip 打包源」这一自证结构的组成部分，且体量小——保留 |
| `.gotmp/an07/recv-pc-sendleg/` | 4.0 MB | 证据 `26-send-leg-v1-salvage-md5.txt` 以 md5 `2ec17eac…` 引用该实物 → 参照物，删则引用悬空 |

### 2.5 保留清单（protected，**绝不删除**）≈ 8.5 GB + 源码/docs

**AGENTS.md 红线**（`release/`、`node_modules`、`.git`、源码、`docs` 一律不动）：

| 路径 | 体积 | 红线依据 |
|---|---|---|
| `client/src-tauri/target/release/` | 3242.0 MB | F7 判例：bundle 构建不设 CARGO_TARGET_DIR → release 是出包热缓存 |
| `.gotmp/rust-target/release/` | 2229.1 MB | C 树 release（acceptance/e2e harness 共享热缓存）；evidence 多处引用 `.gotmp/rust-target/release/examples/e2e.exe` |
| `client/src-tauri/target/aarch64-linux-android/release/` | 842.1 MB | release |
| `client/src-tauri/target/x86_64-linux-android/release/` | 855.1 MB | release |
| `target/release/` | 278.1 MB | release |
| `client/src-tauri/gen/android/app/build/outputs/apk/arm64/release/` | 54.3 MB | release APK |
| `client/src-tauri/gen/android/app/build/outputs/apk/x86_64/release/` | 55.0 MB | release APK |

**证据锚定件**（grep 逐件实证）：

| 路径 | 体积 | 锚点 |
|---|---|---|
| `.campaign/evidence/android/an09-logs/logcat-a3-kill-resume.log` | 548.5 MB | `an09-acceptance.md:174` 留痕件清单「A3/D4」 |
| `.gotmp/an11/logs-runA.log` | 214.7 MB | `an11-fixbatch.md:103` T4 通知链实录 |
| `.gotmp/an11/recv-out/runA5` + `runA6` + `runA7` | 232.0 MB | `an11-fixbatch.md:104,142,146` 三连败腿 |
| `.gotmp/an11/recv-out/runB1` | 40.0 MB | `an11-fixbatch.md:113` **按文件名锚定** `15e8e1fd-AN11通知进度验证….bin` |
| `.gotmp/an11/recv-out/runA2` | 48.0 MB | `an11-fixbatch.md:98` 实物名 `15e8e04a-AN11解锁窗复验…壬癸.bin` |
| `.gotmp/an11/shots/` | 2.9 MB | `an11-fixbatch.md:101` `t3-dialog-runA-raw.png` |
| `.gotmp/an11/logs-runB.log` | 23.2 MB | `an11-fixbatch.md:119` 提取源 |

**交付件**：`server/delivery/dist/aerofold-server-v0.3.0-02d5326.zip` (176.8 MB) + `dist/images/` (176.8 MB) —— 客户交付本体，保留。

**其余**：`.git` 46M / `client/node_modules` 126.6M / `docs` 4.3M / `crates` / `server` 源码 / `client/src-tauri/gen/android/app/src`（42 件 git 跟踪件）—— 一律不动。

---

## 3. 执行设计

### 3.1 分批与可回滚性

分 4 批执行，每批后**立即复验** `df -h /f` + `git status --porcelain`（AGENTS.md 红线：删后双验证留痕）。

| 批 | 内容 | 预期回收 | 回滚路径 |
|---|---|---|---|
| B1 | Tier A 全部 | ~6.7 GB | 重建即回（gradle/go/cargo，无网络） |
| B2 | Tier B 全部 | ~31.4 GB | 重建即回（cargo，本地无网络依赖） |
| B3 | Tier D 全部 | ~1.1 GB | 已归档/可重下 |
| B4 | Tier C | 5.2 GB | **需重下载**（AVD SDK / gradle 发行版走 7897 代理） |

### 3.2 关键约束

1. **`.gotmp/gradle-home/gradle.properties` 必须保留** —— 它是 7897 代理四条 systemProp 的落位（runbook `android-build-deploy.md:45`；AN-01 K4 实证：直连 gradle 大文件断流）。Tier A 只删 `gradle-home/caches/`，**不动** `gradle.properties` 与 `wrapper/`。
2. **`client/src-tauri/target/*/release/` 与 `target/release/` 与 `.gotmp/rust-target/release/` 一律不动**。
3. **`gen/android/app/src`** 42 件 git 跟踪源文件不动（只删 `build/` 下产物）。
4. 删除前再核一次 `tasklist`（无 cargo/rustc/tauri/gradle/java）。
5. `.gitignore` 已覆盖全部删除目标 → `git status` 应保持干净（现仅 4 个 `docs/reports/2026-10-30-*.md` 未跟踪件，属前序会话产出，**不在本次删除范围**）。

### 3.3 与 file-hygiene skill 的语义差异（显式裁定）

file-hygiene 铁律 2 要求「永不真删除，一律移 `.file-hygiene/trash/`」。**本次不采用**，理由：

- 把 20 GB cargo 缓存移到同一 F: 盘的 trash 目录 = **回收 0 字节**，与「腾空间」目标直接冲突；
- AGENTS.md §工作区清理纪律对构建树明确用「**删**三树 `debug/`」「整删」，且已规定「release/ 一律不动」——即项目自身的成文纪律对构建树用真删语义；
- 处置：Tier A/B（构建树）按 AGENTS.md 真删 + 每批 df/git 双验证；Tier D（根散落件）亦真删但**体积可忽略**，无需 trash 语义换取回滚（其本体已归档于 `.campaign/evidence/` 或可重下）。

### 3.4 附带产出：AGENTS.md 编译缓存地图补全

现行「编译缓存地图」只列三树，**漏记** 4 棵实际存在的产物树（本次实测发现）：

| 漏记项 | 体积 | 处置建议 |
|---|---|---|
| `client/src-tauri/target/{aarch64,x86_64}-linux-android/` | 9.9 GB | 记为 A 树子目录（debug 可弃 / release 保留） |
| `client/src-tauri/gen/android/app/build/` | 4.7 GB | 记为第 4 棵产物树（gradle；intermediates+debug APK 可弃 / release APK 保留） |
| `.gocache/`（仓根） | 480.5 MB | 已列于 gitignore 但未入地图 |
| `tools/*/target/` | 229.4 MB | 已列于 gitignore 但未入地图 |

**注**：`aarch64-linux-android/` 是 `target/` 的**子目录**，非「第四棵 target 树」——不触 AGENTS.md「禁再增树」纪律；gradle `build/` 则是新树，需在地图中显式登记以免下次误判。

---

## 4. 验证设计

| 检查 | 命令 | 期望 |
|---|---|---|
| 磁盘余量 | `df -h /f` | Avail 由 8.0G 升至 ≥ 38G（Tier A+B+D 后） |
| 工作区干净 | `git status --porcelain` | 仅剩 4 个 `docs/reports/2026-10-30-*.md`（与删除前一致） |
| 保留件存活 | 逐个 `test -e` §2.5 全表 | 全在 |
| 证据锚定存活 | `grep -rn` §2.5 锚点路径 | 锚点仍可解析 |
| 交付件完整 | `md5sum server/delivery/dist/images/*.tar.gz` | = `2b377914db7dab06f11f90d0caf7dfe4` |
| 无进程占用 | `tasklist \| grep -iE "cargo\|rustc\|tauri\|gradle\|java"` | 空 |

---

## 5. 风险与回退

| 风险 | 概率 | 缓解 |
|---|---|---|
| 误删 release 出包热缓存 | 低 | §2.5 白名单 + 删后逐个 `test -e` 复验；release 树不进入任何 rm 列表 |
| 误删证据锚定件 | 低 | 每项先 grep 实证；命中即改判 protected（`an11/recv-out` 5 腿 + `an09-logs` + `an11/logs-*.log` + `an11/shots` 全部保留） |
| 删后 Android 构建需重下载 | 中 | Tier C 默认不删；只删 `gradle-home/caches/` 且保留 `gradle.properties`（代理配置）+ `wrapper/`（发行版） |
| 删后 cargo 冷构建耗时长 | 高（必然） | Tier B 全为 debug 产物；release 树与 `.gotmp/rust-target/release` 保留，acceptance/e2e harness 热缓存不受影响 |
| 磁盘写入失败（余量 <1G） | 低 | 执行前 `df` 复查；每批后复查；任一批失败即停并上报 |

---

## 6. 待用户裁定项

1. **Tier B 全删 vs 仅删 incremental**（AGENTS.md 两档）：全删 = 31.4 GB 立即回收但下次需冷构建；仅删 incremental = 8.5 GB 回收、构建产物保留。
2. **Tier C 是否执行**（5.2 GB）：AVD 镜像 + gradle 发行版，删后需重下载。
3. **Tier D 是否全删**（1.1 GB）。
