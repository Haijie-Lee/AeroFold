# Dual-Instance 本机双客户端测试操作手册

> 实证批：RB-03 S-A 执行（2026-10-01，production exe 双开实测通过）。
> 用途：同机跑两个 AeroFold 实例互发（S-A 类 e2e、双角色演示、收发联调）。
> 服务端用生产 ECS 即可；双实例各自注册独立设备（服务端允许同机多设备）。

## 1. 可行性前提与隔离语义

- **无单实例锁**：未注册 tauri-plugin-single-instance（Cargo.toml 依赖仅
  notification/dialog/autostart）——OS 层双开无阻碍。
- **身份必须隔离，禁共用目录**：`AEROFOLD_IDENTITY_DIR` 每实例独立目录
  （commands.rs resolve_identity_dir：env 非空优先，否则 `{app_data_dir}/aerofold`）。
  identity.json / send-sessions.json / mirror-cache 跟随此目录。
  ⚠️ 两实例共用同一身份目录 = 同 device_id 双 WS 连接 + 两个 keyring 轮换循环
  竞争同一服务端密钥槽位——禁止。
- **接收目录隔离**：`AEROFOLD_RECV_DIR`（recv_answer.rs 优先级链：env >
  settings.recv_dir > `%USERPROFILE%\Downloads\AeroFold`）。
- **settings.json 不隔离**：恒在 app_data_dir 根（settings.rs 头注），双实例共享
  ——auto_resume / strict_direct 等开关全局同源，翻面即全局生效（测试场景切换
  strict 直连/中继时尤其注意）。

## 2. exe 出包要求（最大坑，先读）

- **tauri exe 必须经 tauri CLI 构建**：`cd client && npm run tauri build -- --no-bundle`
  （内嵌 dist，免安装器，release 热缓存下 ~2min）。
- **`cargo build` 直连产物（任何 profile）= dev 模式 exe**：启动导航 devUrl
  `localhost:5173`（tauri.conf.json build.devUrl），dist 不承载——vite 不在就白窗
  「localhost 拒绝连接 ERR_CONNECTION_REFUSED」（2026-10-01 实证，排障烧掉一整轮）。
- 判别法：白窗 + localhost 拒绝连接 = dev 模式 exe，换 tauri CLI 产物，别查 env。

## 3. WebView2 用户数据目录隔离

- Tauri 默认 UDF = `%LOCALAPPDATA%/com.aerofold.app/EBWebView`（按 identifier 共享）。
- 每实例注入独立 `WEBVIEW2_USER_DATA_FOLDER`（如 `wv-r` / `wv-s`）。生效判据：
  渲染进程命令行 `--user-data-dir=` 指向注入目录（Get-CimInstance 可查）。
- 注：dev-exe 时代的双开失败根因是 §2 而非 UDF，隔离是否绝对必要未单独证伪；
  注入无害且杜绝 Chromium 用户目录锁竞争，**默认带上**。

## 4. 启动配方（可整段复制）

⚠️ 引号纪律（实测形态）：**整串 bash 单引号包裹 + PowerShell 内用双引号 + 路径硬编码**。
双引号包裹整串时 `$env:` 会被 bash 提前展开吃掉，实例以默认身份静默起跑（2026-10-01
实证）。要用变量只能在单引号串外拼接，别把 `$` 放进单引号串里。

```bash
BASE='F:\aero-e2e\dual'; mkdir -p /f/aero-e2e/dual/{id-r,id-s,recv-r,wv-r,wv-s}
EXE='F:\workspaces\AeroFold\client\src-tauri\target\release\aerofold-ui.exe'

# R 实例（接收端）——单引号串内全部硬编码
powershell -NoProfile -Command '$env:AEROFOLD_IDENTITY_DIR="F:\aero-e2e\dual\id-r"; $env:AEROFOLD_RECV_DIR="F:\aero-e2e\dual\recv-r"; $env:WEBVIEW2_USER_DATA_FOLDER="F:\aero-e2e\dual\wv-r"; (Start-Process -FilePath "F:\workspaces\AeroFold\client\src-tauri\target\release\aerofold-ui.exe" -PassThru).Id' | tr -d '\r' | tee /f/aero-e2e/dual/pid-r

# S 实例（发送端）：env 换 id-s + wv-s，去掉 RECV_DIR 行；其余同形
```

- **真 Windows PID** 经 `Start-Process -PassThru` 捕获落盘。git bash `$!` 是 msys
  内部 pid ≠ Windows PID（实测复证），按它 taskkill 必 miss，数值撞真实 PID 时
  会误杀无关进程。
- 杀实例：先核映像名再杀，必须带 `//T`（连 WebView2 子树）：
  `tasklist //FI "PID eq $(cat pid-r)" | grep -i aerofold-ui && taskkill //PID $(cat pid-r) //T //F`
- 点 X 关窗只是隐藏到托盘（lib.rs prevent_close）；进程级退出唯一干净通道 =
  托盘菜单「退出」，脚本化一律 taskkill //T //F。

## 5. 健康判据（共享 diag 日志）

路径：`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log/aerofold-debug.log`
（嵌套目录是已知小 bug；多实例 append 共享，按时间戳分窗归属）。

| 现象 | 判读 |
|---|---|
| `[bridge] ws bridge mount` + `[ws] auth frame ok` | 该实例前端全链健康 |
| `[ws] auth frame err=IDENTITY_MISSING` + `retries=n` | **预期**：身份未注册（onboarding 还没点连接）；快速 5×2s 后转 30s 慢节奏**不封顶**，点完连接最多 ~30s 转绿 |
| 页面白窗 + ERR_CONNECTION_REFUSED | dev 模式 exe（回 §2），与 env 无关 |
| 进程在、webview 子进程在、diag 静默 | 先核 exe 是否 tauri CLI 产物；再查 exe 路径是否被 cargo 直连重编译覆盖 |

onboarding 层**每次启动都会弹**（无持久化）：重启实例后需手动「下一步→连接」
（presenceStart 唯一调用点在 Onboarding.tsx）；WS 桥 mount 自连自鉴，身份已存在
时无需重复注册（register_device_core 幂等短路，device_id 不变）。

## 6. 排障速查（本批三坑，按血泪序）

1. **dev 模式 exe**（§2）：所有「实例异常」先查这个——它会把你的注意力完美引向
   env/UDF/CWD 三个无辜变量。
2. **`$env:` 被 bash 吃掉**（§4 引号纪律）：实例静默以默认身份起跑，污染默认身份
   目录；发现即杀，身份目录若已被写入按垃圾处理。
3. **diag 静默 ≠ 实例死了**：先 tasklist/子进程树确认活，再核 exe 构建方式，
   最后才怀疑前端；`webview 子进程=1`（浏览器主进程）属正常形态。
