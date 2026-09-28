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
| tauri.conf.json | `bundle.active:true`、`icon:[icons/32x32.png,icons/128x128.png,icons/128x128@2x.png,icons/icon.icns,icons/icon.ico]`、`shortDescription:"AeroFold 文件直传"`、`longDescription:≤2 句`、`bundle.windows.webviewInstallMode:{mode:"embedBootstrapper"}`、`bundle.windows.nsis.installMode:"currentUser"` |
| tauri.windows.conf.json | `{"bundle":{"targets":["nsis"]}}` |
| tauri.macos.conf.json | `{"bundle":{"targets":["app","dmg"]}}` |
| settings.rs | `Settings` 增 `#[serde(default)] pub autostart: Option<bool>`（None=未开）；读写沿既有单源 |
| commands.rs | `#[tauri::command] pub fn toggle_autostart(app: AppHandle, enabled: bool) -> Result<(), String>`：`app.autolaunch().enable()/disable()` + settings.json autostart 字段 load-modify-save；plugin 错误上抛字符串面 |
| lib.rs | `.plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, vec![]))`（Builder 链 notification/dialog 之后）；Cargo.toml 增 `tauri-plugin-autostart = "2"` |
| SettingsScreen.tsx | 开关表增一行「开机自启」：初值回读 settings.autostart，翻转调 `toggle_autostart`（isTauri() 持久化/浏览器演示态——同 strictDirect 范式逐字） |

## §5 任务序列（T1 coder；T2-T4 编排者；T5 收口）

- **T1（coder，client 面）**：§4 全列实现+单测（settings.rs autostart round-trip；commands toggle 纯函数面——plugin 调用 mock 边界留集成）；验证=src-tauri `cargo fmt --check -p aerofold-ui`+`cargo clippy --all-targets -- -D warnings`+`cargo test` 三绿 + client `npm run format:check`+`tsc`（npm run build 内含）。commit 于分支。
- **T2（编排者，Win 构建+装机冒烟）**：env 全量 7890 代理 → `cd client && npm ci && npm run tauri build`（首次下载 NSIS 工具链）→ 产物 `src-tauri/target/release/bundle/nsis/AeroFold_0.1.0_x64-setup.exe`（大小+sha256 留档）→ `/S` 静默装 → 验证四件：安装目录在位（%LOCALAPPDATA%\Programs\AeroFold）、开始菜单/桌面快捷方式、`reg query` 卸载项在、exe 版本 0.1.0 → **立即静默卸载还原**（uninstaller /S）→ 实录 raw/。装机后首跑 GUI 交互=U-P-04 人工项不在此。
- **T3（编排者，macmini dmg）**：ssh → `brew install node`（若无）→ repo 同步（git fetch+checkout 对应 commit，分支经 origin）→ `npm ci`（registry 走 macmini 既有代理/rsproxy 镜像）→ `npm run tauri build` → dmg 产物 sha256+大小留档（留在 macmini，附路径）。任一步环境性失败→如实归档+仅交付 T4 runbook 面（不重试超一轮）。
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
- WebView2 embedBootstrapper 下载（微软 CDN）失败 → build env 已走 7890；再败降 `downloadBootstrapper` 同理。
- macmini brew/node 慢或 Xcode 许可未签 → 如实归档不硬攻（T4 runbook 交付优先）。
- autostart 插件版本与 tauri 2.12 锁链不匹配 → cargo update 单包钉 2.x；clippy/test 兜底。
- 装机冒烟污染本机：uninstaller /S 生态位=NSIS 标准；验证后即卸+复查注册表空。

## §8 skill 映射

- T1=caliber:coder；彩排=caliber:plan-reviewer（本 plan）；独立审查=caliber:code-reviewer（T1 diff）；T2-T4=编排者（docs/构建命令面）；T5 收口=campaign 工具链。

## §9 勘误表

- 空（选材 2026-09-28 深夜：bundle 现状/基址单源/SettingsScreen 范式/capabilities 语义/macmini 环境五面实证）。
