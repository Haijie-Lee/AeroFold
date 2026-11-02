# AGENTS.md — AeroFold

<!-- caliber:docs-map -->
## 文档地图（docs 治理体系；宪法 = docs/README.md）

### 加载时机契约

> 本表与 docs/README.md §1 同源，以 §1 为正主——此处是指针级复述，修订先改 §1。

| 层 | 何时读 | 预算 |
|---|---|---|
| AGENTS.md（本文件） | 每会话自动 | ≤400 行 |
| 组件 AGENTS.md | 进入对应目录工作前（手动读，非自动注入） | 各 ≤80 行 |
| CONTEXT.md | 每会话自动（caliber 插件 hook 注入） | ≤120 行 |
| docs/README.md | 术语/文档位置存疑时 | ≤120 行 |
| docs/architecture/ docs/runbooks/ docs/adr/ | 任务涉及对应域时 | 按需 |
| docs/learnings/ | 追溯 why / 写新 learnings 前查重（先扫 docs/learnings/INDEX.md） | 按需 |
| docs/designs/ | 做 UI/视觉相关任务前 | 按需 |

### 目录树

```
AGENTS.md / CONTEXT.md
docs/
  README.md       治理宪法（分类/命名/生命周期/引用纪律/delete-zone/§9 四层路由）
  learnings/      事故复盘全文 + INDEX.md（日期|文件|何时需要）
  architecture/   域当前真相单页（原地更新 + [MODIFIED 日期]）
  runbooks/       可复现操作步骤
  adr/            定案（含被否方案与重审条件）
  plans/          plan 账本（ML/L 级任务 plan 文档落盘处）
  designs/        外部设计交付物（原物入位 + 勘误标注，权威车道见其 README）
```

### 开工三问（动手前先答）

动哪些目录？→ 读对应组件 AGENTS.md（无则跳过）。动哪些机制（数据格式/协议/配置/启动顺序）？→ 查 docs/architecture/ 对应单页（无则跳过）。涉及长流程/外部系统？→ 读 docs/runbooks/ 对应本（无则跳过）。**三问全有答案才动手**；目录尚空的层答「无」即合法。

### 约定

- 组件 AGENTS.md：≤80 行/份，进目录工作前读；只写「进该目录就会踩」的操作规则。
- docs/plans/：ML/L 级任务 plan 文档归口（YYYY-MM-DD-<主题>-plan.md）。
- 维护节奏：见 docs/README.md §9（会话收尾四层路由，caliber Stop hook 机械提醒）。
- 历史名注：本层曾名「组件 CLAUDE.md」（≤1.2.0 模板），2026-09-14 起改名「组件 AGENTS.md」；已播种项目不回改。
<!-- /caliber:docs-map -->

## 工作区清理纪律（磁盘）

> 起因实证：2026-10-01 F: 盘 99%（150G 仅剩 1.8G），RB-02 构建中 os error 112 链接失败。排查见「编译缓存三树并存」一节。

### 编译缓存地图（三树并存是设计事实，禁再增树）

| 路径 | 角色 | 处置 |
|---|---|---|
| `client/src-tauri/target/` | tauri 构建 + RB 批 cargo test 默认树 | debug **可弃**；`release/`=出包热缓存（F7 判例：bundle 构建不设 CARGO_TARGET_DIR）**保留** |
| `client/src-tauri/target/{aarch64,x86_64}-linux-android/` | Android 交叉编译产物树（A 树**子目录**，非第四棵 target） | `debug/` **可弃**；`release/` 保留（出包热缓存） |
| `target/`（仓根） | crates workspace（engine 库）默认树 | debug **可弃** |
| `.gotmp/rust-target/` | acceptance/e2e harness 共享热缓存（runbook final-verify 钦定 CARGO_TARGET_DIR） | `debug/` **可弃**；`release/` 保留 |
| `client/src-tauri/gen/android/app/build/` | Gradle 产物树（**第 4 棵产物树**，非 cargo target，不触「禁再增树」） | `intermediates/` + `outputs/apk/*/debug/` **可弃**；`outputs/apk/*/release/` 保留（已签 APK 交付物）；**`gen/android/app/src`（42 件 git 跟踪源文件）不动** |
| `.gocache/`（仓根）、`.gotmp/.gocache/`、`.gotmp/gradle-home/caches/` | Go 构建缓存 / Gradle 依赖缓存 | **可弃**（`.gotmp/gradle-home/gradle.properties` 代理配置与 `wrapper/` 发行版**必须保留**——AN-01 K4：gradle 大文件直连断流） |
| `tools/*/target/` | 独立 crate 构建产物（不挂根 workspace） | **可弃** |
| `.gotmp/gocache`、各 `.gotmp/` 内 go-build/gomodcache | Go 构建/模块缓存 | **可弃**（`.gotmp/rb01-smoke/` 脚本、server-linux 等 <25M 件保留） |

规则：**新 harness/脚本必须复用上表既有树，禁止新建第四棵 target**；env 指树时写明复用哪棵。

> 补全记录 2026-11-03（磁盘清理批）：原表只记三棵 cargo target，实测另有 4 棵产物树（两棵 Android 交叉编译子树、Gradle build 树、仓根 `.gocache/`）合计 ~15 GB 未入表 → 已补录，避免下次误判为「非产物目录」而漏清。两棵 Android 交叉编译树是 A 树**子目录**，不构成「第四棵 target」。

### 清理触发与动作

- **构建前**：`df -h /f`；余量 <10G 先清增量缓存再构建（resume-note 环境备忘同源）。
- **会话收尾 / 余量 <10G**：删三树 `debug/incremental/`（增量缓存是大头、纯可再生）。
- **批关账（campaign gate）**：整删三树 `debug/`；清 `.gotmp` Go 缓存；核 `git worktree list` 无残留 worktree（UC-04 实证：worktree release 11G 撑盘）。
- **e2e 跑完即清**：`/f/aero-e2e/` 下载载荷等大文件用后即删，小 fixture 保留。
- **全量体检（2026-11-03 批新增）**：余量 <15G 或盘占用 >80% 时，按上表「可弃」列逐棵走**四区引用核查**（`docs/` + `.campaign/evidence/` + `.campaign/program/` + `.caliber/exec/`，见「引用核查面必须全覆盖」），命中引用或属先例裁定保留的件一律改判 protected。**操作步骤走 runbook `docs/runbooks/workspace-cleanup.md`**。实证：本批实收 33.2 GB（df 8.0G→42G），工作区 ~50G→15.3G；台账 `.caliber/exec/2026-11-03-disk-cleanup/ruling.md`。

### 先例裁定优先（2026-11-03 批确立）

清理前**必查历史批关账留痕**：后写的证据行可能改写先前的「随批关账清理」待裁项。
实证两例：①**待裁项** `an08/execution-log.md:62`（uiforge「随批关账清理」）被**裁定** `an08-mobile-ui.md:97`（保留 `.gotmp/ui-survey/`+`.gotmp/an08-t8/`，「证据面 reproducibility 指针，证据引用优先」）改写——读漏裁定行会误删证据指针；`an08/execution-log.md:69`「前置四检」记 uiforge node_modules 在位，同族保留；②`bundle-ops.md:62` 把 `.gotmp/artifacts/` 的 setup.exe 列为交付物台账条目 → 非临时件。
**判据**：同一目录内「待裁项」与「裁定结果」冲突时，以后者为准；跨批次则后批裁定优先。

### 引用核查面必须全覆盖（2026-11-03 批确立，含一次真实误删）

本项目文档分布在**四处**，引用核查**必须同时扫**：`docs/`、`.campaign/evidence/`、**`.campaign/program/`（台账与裁定件）**、`.caliber/exec/`。
实证误删：2026-11-03 清理批把 `.gotmp/an07/stop-screen.png` 判为「未归档、无引用」而删（258 KB，不可逆丢失）——因只 grep 了 `docs/` + `.campaign/evidence/`，**漏了 `.campaign/program/`**，而该 PNG 正被 `AN-07-pause-note.md:5` 与 `AN-08-refinement-ruling.md:7,12` 三处指认（AN-08 移动 UI 证据链的「系统级截屏」半边，全树无副本）。
**纪律**：①「无引用」断言必须四区全扫后才可写下；②删前对**每个**候选跑一遍四区 grep，命中即改判 protected；③跨目录引用**同名不同件**（如 `stop-screen.png` vs `r3-recv-settings.png`）必须逐件按路径核对，不得按主题近似推定。**逐步操作走 `docs/runbooks/workspace-cleanup.md`**（§3 四区核查 / §5 密钥 / §6 分批双验证 / §7 删后验收）。

### 红线

删除仅限上表「可弃」项；任何 `release/`、`node_modules`、`.git`、源码、`docs` 一律不动；删除前先 `tasklist` 核无 cargo/rustc/tauri 在跑；删后 `df` + `git status` 双验证留痕。

> **密钥卫生（G4）**：`.gotmp` scratch 内可能残留明文临时钥（归档件已脱敏、scratch 未脱敏）。删除 scratch 前先 `key-scan` 扫 `.gotmp` 与证据全域（`docs/learnings/2026-10-18-tauri-desktop-drive-and-evidence-window-lessons.md` §四 纪律②）；命中明文钥的件**先轮换钥再删**，不得只删不转。
