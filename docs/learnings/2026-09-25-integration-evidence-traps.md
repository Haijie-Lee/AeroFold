# 2026-09-25 U-UI-03/04 集成录证三坑（WS Origin 403 / 身份自愈 / 页面级实证价值）

> 类型：坑档案（aerofold-ui 程序 U-UI-03 T6 录证期实测；API 侧测试全绿、页面上线即断的三连）
> 触发场景：浏览器/WebView 连 Go websocket 服务；mock/内存服务重启后的客户端韧性；给「OS 合成输入失效」的 WebView 录交互证据

## 1. coder/websocket 的 Accept 默认拒跨源——node 测试全绿、浏览器必 403

`websocket.Accept(w, r, nil)` 默认 CSRF 防护：请求带 `Origin` 头且与 Host 不符即拒 403。node 测试（无 Origin 头）全绿，浏览器经代理（Origin=http://localhost:5173 → Host=127.0.0.1:8091）必 403。

- 修法：`&websocket.AcceptOptions{OriginPatterns: []string{"localhost:5173","127.0.0.1:5173"}}`（dev 白名单，注释锚生产收紧）。
- 危险等级：静默失败类——所有服务端测试照绿，前端只有「重连耗尽」错误。
- 教训：**带 Origin 语义的库，测试矩阵必须含「带浏览器 Origin 头」用例**；前端接 WS 的集成验证至少一条真浏览器链路。

## 2. 内存态服务重启 = 客户端存档身份全线失效，自愈是必需品而非锦上添花

mock（纯内存）重启后，浏览器 localStorage 旧 token/nonce 全 401/4401，而 `ensureDevice` 只在「无存档」时注册 → 死锁。修法：401(DEVICE_AUTH_FAILED) → 清档+重注册+重放原请求恰一次（`retried` 参数防循环）；WS 4401 → 同自愈并重置重连预算。模块缓存与 localStorage 必须同清（只清 LS 会命中内存旧档）。

## 3. 「API 侧测试 + 页面录证」双层实证的分工（OS 合成输入失效的替代法）

本机 OS 级合成输入（SendKeys/mouse_event/CDP）对 WebView2 全失效（U-UI-01 R8）。实测有效的替代：

- **API 侧 node 流测**（flow.mjs）：验证后端语义链（pair→progress→consent 三分支）；
- **应用内 demo 模式**（`?demo=N` 动态 import，页内合成 DataTransfer drop + `data-demo` 属性定位 + `document.title` 步进标记）：走真实组件 handler 的可脚本化交互；
- **ffmpeg gdigrab 桌面定长录制**（`-t N` 自动收尾保证 mp4 完整，禁 kill 截断）+ Playwright 驱动页面：录出可复放的交互证据。

两层各抓过对方抓不到的缺陷：API 侧抓不到 Origin/重启态问题，页面录证恰好是这两类的唯一探针。**页面级实证不是锦上添花，是集成盲区的专用探针**。

## 4. 运维小坑（顺手记）

- `taskkill //F //IM <exe>` 按映像名杀**全部**实例——编排者后台起的服务会被执行者验证流程连带杀掉；长生命周期服务与验证用服务要错时或用 PID 精杀。
- Bash 工具 TaskStop 只杀包装进程，node/vite 子进程存活占端口——清端口用 `netstat -ano | grep :PORT` + `taskkill //F //PID`。
