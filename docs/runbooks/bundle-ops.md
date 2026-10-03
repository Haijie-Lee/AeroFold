# bundle-ops runbook——AeroFold 自用安装包操作本（U-P-03 T4，2026-09-28）

> 产物：Windows NSIS 安装包（未签名）+ macOS dmg（未签名/未公证）。面向无开发经验使用者分发：随包附本文对应节选。版本 0.3.0（2026-10-04 起，0.1.0-0.2.3 指纹留档）；产物指纹表见文末（构建即更新）。

## 0. 0.3.0 发布说明（2026-10-04，PC-02 链路体检批）

- **测试传输通道入口**：发送页新增「测试传输通道」（对端在线才可用；正式传输进行中自动置灰——防体检与传输争带宽双向失真）。
- **三层体检**：Layer A 本机网络画像（网卡/MTU/默认出口/UDP 出站/NAT 类型 RFC5780 分类/CGNAT 与多层 NAT 启发）→ Layer B 候选连通探测（逐候选可达性/RTT/打洞耗时预测，未公告探针口的候选如实归因「未公告」）→ Layer C 直连双向带宽实测+中继对照腿。
- **体检报告**：直连与中继同卡并列呈现（不排序美化）；瓶颈归属归因（上行受限/QoS/下行）+预计耗时；分桶速率曲线文本化+一键复制（JSON+人读双段）。受限场景如实标注（如受运营商限速影响）。
- **档位**：快速/深度两档——待发总量 <50MB 默认快速档、≥50MB 默认深度档（可手改）；深度档结束后 5 秒冷却期内拒绝二次起跑。
- **成本明示**：起跑前流量预估文案；蜂窝网络（含系统无法判别时按蜂窝从严）下深度档需二次确认；体检中继流量计入月度中继配额（服务端独立 'checkup' 口径单列，不挤占正式传输计量口径但同池扣额）。
- **设置页自检**：仅本机网络画像（Layer A，无需对端在线）。

## 1. Windows 安装

1. 双击 `AeroFold_0.1.0_x64-setup.exe`。
2. **SmartScreen 蓝条**（未签名必现）：点「更多信息」→「仍要运行」。
3. 安装模式=currentUser（免管理员/UAC），落位 `%LOCALAPPDATA%\AeroFold`；开始菜单出现 AeroFold 快捷方式。
4. WebView2 运行时缺失时安装包自动引导安装（embedBootstrapper 形态，需联网，从微软官方源获取）。
5. 首启：onboarding 选角色（发送端/接收端）→ 服务器地址已默认公网服（见 §5），可直接下一步。

## 2. 覆盖升级（新版本 setup.exe 直接装）

- 直接运行新版本 `AeroFold_x.y.z_x64-setup.exe`，NSIS 覆盖安装同目录。
- **设备身份与设置保留**：identity.json（设备身份/密钥）与 settings.json（严格直连/接收目录/密钥 TTL/自启开关）存于 appdata 目录，不在安装目录——覆盖装/卸载均不动。升级后无需重新配对，白名单/对端认知不变。
- 降级安装未测试：不建议（appdata schema 兼容面无保证）。

## 3. Windows 卸载

- 控制面板「应用」→ AeroFold → 卸载；或直接运行 `%LOCALAPPDATA%\AeroFold\uninstall.exe`。
- 卸载**不删** appdata（身份与设置残留=重装即恢复）；彻底清理：手工删除 `%APPDATA%\com.aerofold.app\`（settings/identity）与接收目录内 `.part` 残留（如有中断传输）。
- 开机自启若开启，卸载前先在设置屏关闭（否则残留 HKCU Run 注册项指向已删 exe——重新安装会自动覆写修复）。

## 4. macOS 安装（Gatekeeper）

1. 双击 dmg，将 AeroFold 拖入 Applications。
2. **首次打开**（未签名/未公证必现拦截）：在访达中**右键** AeroFold.app →「打开」→ 弹窗再点「打开」；或系统设置 → 隐私与安全性 → 底部「仍要打开」。
3. 升级=覆盖拖入新 .app；身份/设置同 §2 逻辑（`~/Library/Application Support/com.aerofold.app/`）。

## 5. 配置注入（服务器地址）

- 默认=公网服务器 `https://203-0-113-10.sslip.io`（产品内置常量，Onboarding 预填，基址单源 commands.rs `TAURI_DEFAULT_SERVER`）。
- 覆盖：环境变量 `AEROFOLD_SERVER_URL=<http(s)://host:port>`（优先级 env > 内置默认）——自建服务器场景在启动前设 env（Windows：系统环境变量；macOS：`launchctl setenv AEROFOLD_SERVER_URL …`）。

## 6. 开机自启

- 设置屏「开机自启」开关（发送端设置页）。开启=写 OS 登录自启（Windows：HKCU Run / macOS：LaunchAgent）+设置镜像落档。
- 接收端建议常开（在线可收）；关闭=拨回开关。
- 已知边缘（审查 P3 记档）：若 OS 注册项被外部清理（手工/杀软），关闭开关可能报内部错误且开关回弹——处置：先开再关两击即恢复。

## 7. 产物指纹表（T2/T3 构建实值回填）

| 产物 | 平台 | 大小 | SHA-256 | 构建机/时间 |
|---|---|---|---|---|
| AeroFold_0.2.3_x64-setup.exe | Windows x64 | 7,230,066 B | 7ee75a40183900b7d2da31f8cc29a6380302cc1f41cc81b16878f8d0ce7e064f | 本机 / 2026-10-01 |
| AeroFold_0.2.3_aarch64.dmg | macOS arm64 | 8,989,364 B | 4f7c3643ebefbe8a1cd1f4fffc32e0ea0bd50a99bfd206979c8b4bfa3655a0c4 | macmini / 2026-10-01（hdiutil UDZO；源=main e79ed69 批0 merge） |
| AeroFold_0.2.2_x64-setup.exe | Windows x64 | 7,192,258 B | f500cca2f672e65efe175f3d22bf656c11094ad2a372148169163c9ad6bd9583 | 本机 / 2026-09-29 |
| AeroFold_0.2.2_aarch64.dmg | macOS arm64 | 8,960,477 B | 05bc5f4560c4d7656c256146b007942751ce77f05fcf48e813378417e0b7afb8 | macmini / 2026-09-29（hdiutil UDZO；源=uc-04-resume-a 与 merge 79d9911 同源） |
| AeroFold_0.2.1_x64-setup.exe | Windows x64 | 7,177,273 B | d2d54bb98564ffb527c88b4b8aa94fd9fb975a2a507bdf6916f3ae57f32fb7a4 | 本机 / 2026-09-29 |
| AeroFold_0.2.1_aarch64.dmg | macOS arm64 | 8,919,010 B | e9319e05bc10bfe421af2a925c5497f01c4ae4fb8a6a5a54f41003e22b67f900 | macmini / 2026-09-29（hdiutil UDZO，staging 含 Applications 软链） |
| AeroFold_0.2.0_x64-setup.exe | Windows x64 | 7,154,653 B | d7da4d6246ff23be977ef3d94db2987cd114c7b40745bd39f2712fb2184915a9 | 本机 / 2026-09-29 |
| AeroFold_0.1.0_x64-setup.exe | Windows x64 | 7,020,403 B | 5d8535ff8534407416f971b35e0961a64f929460caa26fb3ac18c84f87303623 | 本机 / 2026-09-28 |
| AeroFold_0.1.0_aarch64.dmg | macOS arm64 | 7.9 MB | 3c042d54d2043237427cda43051b0b732101f8fbd48f436562e221218d7e60eb | macmini / 2026-09-28 |

装机冒烟实录（本机 2026-09-28）：静默装 `/S` 四件验证全过（目录+快捷方式+HKCU 卸载项元数据全量+DisplayVersion 0.1.0）→ 静默卸载零残留（注册表/目录/快捷方式三空）。实录 .caliber/exec/2026-09-28-u-p-03-bundle/raw/。

> 构建方法：`cd client && npm run tauri build`（Windows 出 NSIS；macOS 出 app+dmg；平台 targets 由 tauri.{windows,macos}.conf.json overlay 控制）。构建机前置：node≥20+npm ci。
> **macOS dmg SSH 无 GUI 会话路线（UC-02 实证 2026-09-29）**：`npm run tauri build -- --bundles app`（绕开 bundler 的 dmg AppleScript 步）→ staging（AeroFold.app + ln -s /Applications Applications）→ `hdiutil create -volname AeroFold -srcfolder <staging> -ov -format UDZO x.dmg`——零第三方依赖免 create-dmg，hdiutil 无 GUI 会话约束。
> **UC-04 补充（2026-09-29）**：①macmini 非交互 SSH 不载 profile，`node: command not found`——脚本首行 `export PATH=/opt/homebrew/bin:$PATH`（homebrew node v26 ≥20 达标；nvm 里 v18 不可用）。②macmini 克隆有 tar 同步残留 untracked 文件会挡 `git checkout` 分支——脚本用 `git checkout -f`。③Windows worktree 里全新 release target ≈11G（F 盘曾被撑到 2.5MB 剩余，os error 112）——release 出包一律在主仓热缓存增量构建（合并后），worktree 只跑 dev 测试。
>
> **本网络构建要领（2026-09-28 实证）**：①tauri-cli 的 NSIS/WebView2 工具链下载器不吃 env 代理、github/go.microsoft 直连均拒——预置缓存三件到 `%LOCALAPPDATA%	auri\`：`NSIS\`（nsis-3.11.zip 解压后**扁平**置于 NSIS/ 根，makensis.exe 与 Bin/ 同层；nsis_tauri_utils.dll 放 `NSIS\Plugins-unicodedditional\`，sha1=75197FEE…）+ `MicrosoftEdgeWebview2Setup.exe`（fwlink 2124703）；注意缺任一必需文件会触发 bundler 整目录删除重建。②Git Bash 下静默安装必须 `MSYS_NO_PATHCONV=1`（`/S` 会被 MSYS 改写成路径，安装器进 GUI 挂起）。③SSH 驱动 macOS 打 dmg 时 create-dmg 的 Finder AppleScript 必超时（无 GUI 会话）——用 `--sandbox-safe` 且 staging 内勿预建 Applications 软链（脚本自建，重复即 ln 报错）。
