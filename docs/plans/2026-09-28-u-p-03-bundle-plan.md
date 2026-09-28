# U-P-03 自用打包 bundle plan（caliber ML · aerofold-proof 单元 5/6）

> program=.campaign/program/aerofold-proof.yaml；分支=2026-09-28-u-p-03-bundle；
> 基线 main=6a6f7eb。目标=面向无开发经验使用者的自用安装包（Win NSIS + macOS dmg）+ 自启 + 配置注入说明 + 覆盖升级 runbook。人工安装冒烟（干净用户视角装-跑-传）=U-P-04 档呈用户，本单元自动化面先行。

## §1 对齐快照（选材侦查实证）

1. **bundle 现状零配置**：tauri.conf.json `bundle.active:false`、icon 仅 icon.ico；icons/ 资产全齐（ico/icns/png×N，mac+win 全覆盖）。tauri-cli 2.11.5 在 devDependencies（`npm run tauri build` 可用）。
2. **配置注入已在产品**（无需新做）：commands.rs:267-282 基址单源=env `AEROFOLD_SERVER_URL` 覆盖→常量 `https://203-0-113-10.sslip.io`；Onboarding.tsx:29 TAURI_DEFAULT_SERVER 同值+C-12 公网入口默认；settings.rs 严格容错+原子写+load-modify-save 单源。
3. **自启缺位**：无 tauri-plugin-autostart；SettingsScreen.tsx 有 strictDirect 开关范式（isTauri() 持久化/浏览器纯演示态 D-24 裁定）；app 自有命令免 ACL（capabilities 仅管 core:/plugin: 面——register_device 等既有命令零条目实证），Rust 侧包插件则 npm JS 包与 capability 均不必加。
4. **macmini 面**：~/AeroFold 仓库在、cargo（rsproxy）在、Xcode CLT 在；**node/npm 缺**（brew 可装）；macmini 有 Clash Verge 代理可用。dmg 交叉编译不可行（须 macOS 本机构建）。
5. **Windows 构建环境**：tauri-cli 打 NSIS 工具链从 github releases 下载——本网 github 直连被切，**构建 env 须全量走 127.0.0.1:7890**（http_proxy/https_proxy/HTTP_PROXY/HTTPS_PROXY，cargo 经此代理同样可用——与「五件套剥代理」不冲突：剥的是死代理 7897，7890 活）。
6. **CI 面**：client-smoke paths 含 client/**（本单元 diff 全触发：fmt `-p aerofold-ui`/clippy -D warnings/test/e2e loop/AC 断言）；不加 bundle 构建 job（NSIS 工具链下载=网络依赖+分钟级时长，裁定：bundle 产物=本机/按需构建，CI 不背——如实记录）。
7. **版本**：0.1.0 维持（自用无语义化需求）。

## §2 GC（红线，逐字有效）

- G4/G6：git add 显式路径，禁 -A/-u；`.campaign/` `.caliber/` 永不入 git；不碰 tools/count_loc.py（用户未跟踪）。
- coder 不 push；工作树写任务串行；Bash >4KB 落盘再执行。
- G3 面：bundle 产物/安装日志如含设备指纹仅 %.8s。
- macmini 装 node=brew 用户级安装（先例：rustup 用户级已授权同性质）；不动 macmini 其他系统面。
- 装机冒烟限本机：NSIS `/S` 静默装→验证→**立即卸载还原**；不装到用户其他机器。

## §3 Review Focus

- T1 配置面：tauri.conf.json 值过 schema（$schema 字段在位；不确定值禁加——languages 类字段宁可缺省）；平台 overlay 文件名恰 `tauri.windows.conf.json`/`tauri.macos.conf.json`。
- T1 自启面：settings.rs 新字段走既有 load-modify-save 单源（禁全量覆写——F5 判例）；命令内 plugin 调用错误面不吞（Result 上抛 emit）。
- UI：SettingsScreen 新开关逐字套 strictDirect 范式（含 aria-checked/键盘翻转）；prettier 过。
- T3 macmini：构建失败如实归档（不假绿）；产物 sha256+大小留档。

## §4 契约矩阵

| 面 | 形状 |
|---|---|
| tauri.conf.json | `bundle.active:true`、`icon:[icons/32x32.png,icons/128x128.png,icons/128x128@2x.png,icons/icon.icns,icons/icon.ico]`、`shortDescription:"AeroFold 文件直传"`、`longDescription:≤2 句`、`bundle.windows.webviewInstallMode:{type:"embedBootstrapper"}`（schema 判别键=type 非 mode，彩排 F1）、`bundle.windows.nsis.installMode:"currentUser"` |
| tauri.windows.conf.json | `{"bundle":{"targets":["nsis"]}}` |
| tauri.macos.conf.json | `{"bundle":{"targets":["app","dmg"]}}` |
| settings.rs | `Settings` 增 `#[serde(default)] pub autostart: Option<bool>`（None=未开）；读写沿既有单源 |
| commands.rs | `#[tauri::command] pub fn toggle_autostart(app: AppHandle, enabled: bool) -> Result<(), CmdError>`：`app.autolaunch().enable()/disable()`（`use tauri_plugin_autostart::ManagerExt;`）+ settings.json autostart 字段 load-modify-save；错误面=`CmdError::internal(e.to_string())`（全仓命令唯一错误落点，禁 String 面——彩排 F8） |
| lib.rs | `.plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))`（Builder 链 notification/dialog 之后；2.6.0 签名第二参=Option<Vec<&str>>，vec![] 必 E0308——彩排 F4；`use tauri_plugin_autostart::MacosLauncher;`）；Cargo.toml 增 `tauri-plugin-autostart = "2"`；**lib.rs generate_handler 列表追加 `commands::toggle_autostart`（漏注册零编译告警=全闸假绿，彩排 F2）** |
| invoke.ts | `Settings` 接口增 `autostart: boolean | null`（serde Option 镜像）；新增 `export function toggleAutostart(enabled: boolean): Promise<void> { return invoke<void>("toggle_autostart", { enabled }); }`（彩排 F3——前端 invoke 单源，禁 SettingsScreen 直调 invoke） |
| SettingsScreen.tsx | 开关表增一行「开机自启」：初值回读 `(s.autostart ?? false)`（null 不能直赋 boolean），翻转调 `toggleAutostart`（isTauri() 持久化/浏览器演示态——同 strictDirect 范式逐字） |

## §5 任务序列（T1 coder；T2-T4 编排者；T5 收口）

- **T1（coder，client 面）**：§4 全列实现+单测——**测试面钉死（彩排 F9）**：settings.rs autostart round-trip + update_with 保 autostart/不抹旧字段用例（复用 ①c 形态）；`toggle_autostart` 命令壳不入单测（AppHandle 壳=commands.rs tests ⑤⑥ 判例）；settings.rs 既有四处 struct literal（:132/:154/:190/:219）补 `autostart: None`（彩排 F5——否则编译红）；验证=src-tauri `cargo fmt --check -p aerofold-ui`+`cargo clippy --all-targets -- -D warnings`+`cargo test` 三绿 + client `npm run format:check`+`tsc`（npm run build 内含）。commit 于分支。
- **T2（编排者，Win 构建+装机冒烟）**：env 全量 7890 代理 → `cd client && npm ci && npm run tauri build`（首次下载 NSIS 工具链）→ 产物 `src-tauri/target/release/bundle/nsis/AeroFold_0.1.0_x64-setup.exe`（大小+sha256 留档；**env 契约（彩排 F7）：本次构建不设 CARGO_TARGET_DIR=用默认 target/ 与产物路径一致，PATH 上 cargo 可达性=tauri-cli spawn 前提**）→ `/S` 静默装 → 验证四件：安装目录在位（**%LOCALAPPDATA%\AeroFold**——currentUser 模板 $LOCALAPPDATA\$PRODUCTNAME 无 Programs 层，彩排 F6）、开始菜单快捷方式、`reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\AeroFold` 卸载项在、exe 版本 0.1.0 → **立即静默卸载还原**（`%LOCALAPPDATA%\AeroFold\uninstall.exe /S`）→ 实录 raw/。装机后首跑 GUI 交互=U-P-04 人工项不在此。
- **T3（编排者，macmini dmg）**：**编排者先 push 分支至 origin（push=编排者面，彩排 F10）** → ssh → `brew install node`（若无）→ repo 同步（git fetch+checkout 对应 commit，分支经 origin）→ `npm ci`（registry 走 macmini 既有代理/rsproxy 镜像）→ `npm run tauri build` → dmg 产物 sha256+大小留档（留在 macmini，附路径）。任一步环境性失败→如实归档+仅交付 T4 runbook 面（不重试超一轮）。
- **T4（编排者，docs）**：`docs/runbooks/bundle-ops.md`：①Win 安装（SmartScreen「更多信息→仍要运行」指引+currentUser 免 UAC 说明）②覆盖升级=直接运行新 setup.exe 覆盖装（identity.json/settings.json 在 appdata 持留不动=设备身份与设置保留）③卸载（控制面板或 uninstall.exe；appdata 残留说明=身份/接收目录选择保留，手工清理路径）④macOS Gatekeeper（未签名：右键→打开，或系统设置→隐私与安全性→仍要打开）⑤配置注入（默认公网服+AEROFOLD_SERVER_URL env 覆盖优先级）⑥开机自启开关（设置屏）⑦产物指纹表（T2/T3 sha256）。
- **T5（收口）**：result 五行 → collect → gate（CI=client-smoke 实绿，bundle diff 触发）→ push+merge main → resume-note 更新（下一=U-P-04；人工安装冒烟清单呈用户）。

## §6 验证总纲

1. T1：三闸+clippy 零新债+prettier/tsc 绿；单测含 autostart round-trip。
2. T2：setup.exe 产出+四件验证全过+卸载还原（`reg query` 卸载项消失）。
3. T3：dmg 产出+指纹；或诚实失败归档（错误形态+缺失前置）。
4. T4：runbook 七节齐+指纹表实值。
5. merge 后 client-smoke run 绿（含 e2e loop+AC 段——client 面 diff 全触发）。

## §7 风险

- NSIS 工具链下载失败（github 经 7890 仍偶断）→ 重试一轮；再败=CLI `--bundles nsis` 改跑 `cargo build --release` 仅产出裸 exe+诚实记录（bundle 面延后呈用户）。
- WebView2 embedBootstrapper 下载（微软 CDN）失败 → build env 已走 7890；再败降 `{type:"downloadBootstrapper"}` 同理。
- macmini brew/node 慢或 Xcode 许可未签 → 如实归档不硬攻（T4 runbook 交付优先）。
- autostart 插件版本与 tauri 2.12 锁链不匹配 → cargo update 单包钉 2.x；clippy/test 兜底。
- 装机冒烟污染本机：uninstaller /S 生态位=NSIS 标准；验证后即卸+复查注册表空。

## §8 skill 映射

- T1=caliber:coder；彩排=caliber:plan-reviewer（本 plan）；独立审查=caliber:code-reviewer（T1 diff）；T2-T4=编排者（docs/构建命令面）；T5 收口=campaign 工具链。

## §9 勘误表

- 彩排 FIX-FIRST（plan-reviewer 2026-09-28，agent_7b6e7239，10 条全回写）：F1 P1 webviewInstallMode 判别键 mode→type（schema 实证）；F2 P1 generate_handler 注册补钉（漏注册=全闸假绿）；F3 P1 invoke.ts 契约行补齐（Settings.autostart+toggleAutostart 包装+?? false）；F4 P2 init 第二参 Option（None 非 vec![]）+两 use；F5 P2 settings.rs 四 literal 补字段；F6 P2 currentUser 安装目录=%LOCALAPPDATA%\AeroFold（NSIS 模板实证）+reg 键+卸载器路径；F7 P2 T2 env 契约（不设 CARGO_TARGET_DIR）；F8 P2 错误面归 CmdError；F9 P3 测试面钉死；F10 P3 T3 前置 push 分支。
