# U-C-01 复盘：跨包 Sweep 竞态 / ClientHello 指纹键控 / 验证面结构性绕过

> 来源：U-C-01 invoke 骨架+契约批（2026-09-26）。四个过程坑均有实证出处（progress 台账
> .caliber/exec/2026-09-26-u-c-01-invoke-contract/progress.md 与分支
> 2026-09-26-u-c-01-invoke-contract 各 commit / CI run 可复核）。

## 何时需要

- 写/评审 CI 集成测试（共享库固件、跨包并行、守护协程泄漏）时；
- 客户端真链验证或「TLS 挂死」归因时（rustls 指纹过滤判别）；
- 设计「内核可测 + 壳层胶水」的可测性切分时（胶水层覆盖谁来承担）；
- git push 报 TLS 错后决定重试策略前。

## 一、跨包共享库 Sweep 竞态（CI 36234430027 实证）

`go test -tags=integration ./...` 包级并行 + 全包共享一个 `aerofold` PG 库：
httpapi 包 sweeper 测试以 `base := time.Now()` 为 fakeClock 基座（sessions_integration_test.go:134）、
`StartSweeper(context.Background(), ...)` 永不取消（KI-013 泄漏点），Advance 触发
`sweepOnce → Sweep(ctx, 真实当下)` 打共享库——session 包固件 deadline 锚在固定过去
（itNow=2026-09-22），全部 overdue，被并发包抢先迁移 → TestSweepBuckets
`ConfirmExpired=[]`（绿绿红彩票，session 包零改动）。

- 修法：CI integration 命令加 **`-p 1` 包级串行**（commit 59d1948）——杀整个跨包
  共享库竞态类，非仅本例。KI-013「跨 fixture 无共享、休眠无害」判断就此证伪：
  泄漏本身低危，但共享库下任何并发包的真时间 Sweep 都是迁移源。
- 纪律：**凡共享库集成测试，包级串行是默认形态；守护协程的 clock 基座不得用
  time.Now() 打共享固件域**。

## 二、KI-018 机制收窄：过滤器键控 TLS ClientHello 指纹

U-C-01 T10 真链冒烟（live_smoke.rs）：rustls 客户端 POST /api/v1/devices/register
同形两连败（0.33s/0.16s 连接层断、无 HTTP 状态码），**同时刻同机** openssl TLS1.3
GET /api/v1/health = 200，ECS caddy 零 register 痕迹（未达后端）。
KI-018 终态「普通 HTTPS 对照全通」系 **openssl 指纹**结论——过滤器实为键控
ClientHello 指纹（rustls 形态即切），与协议流类型无关（KI-018b）。

- 推论：自有客户端（rustls 全栈）在本企业宽带下控制面+数据面全断——U-R-04
  三网档矩阵必须带换网预案；指纹伪装（uTLS 类）超出私人工具裁剪锤，知情接受。
- 判别纪律：**「TLS 挂死」归因先跑指纹差分（openssl vs rustls 同时刻对照）**，
  别只验可达性——可达性结论随客户端指纹翻转。

## 三、验证面结构性绕过（独立审查 P1 实证）

T9 的 Onboarding 健康探测 fetch 在 isTauri() 分流**之前**无条件执行：Tauri 壳内
webview 跨源 + 服务端零 CORS 头 → 探测必挂 → invoke 链从 UI 永不可达。
两层验证面恰好都结构性绕过了这行：live smoke 按设计直调内核（F-1 切分），
tauri dev 冒烟被裁定移交（WebView2 合成输入失效）——**内核可测性切分越干净，
壳层胶水越成为无人区**。

- 修法：isTauri() 保序翻转（探测沉浏览器分支，壳内可达性=内核自检），commit 0dd1f1f。
- 纪律：**壳/核切分的单元，独立审查必须含「最终用户视角可达性推演」**——逐行问
  「这行在真实壳内跑得到吗」，内核测试全绿不能为壳内胶水作证。

## 四、工程杂坑（速查）

- **本地 Go 验证闸三连盲区**：errcheck（golangci-lint 独有）、gofmt、CI-only 依赖——
  本地 `go vet`/`go build` 全绿不等于门禁绿；本地闸须含 `gofmt -l .`=0 +
  golangci-lint（缺装则接受 CI 取证延迟并早跑 workflow_dispatch）。
- **git push 报 schannel 错≠未送达**：U-C-01 实证首次报错的 push 实际已落远程
  （gh api 核对 head 证实）——**报错后先 `gh api ...branches/... --jq .commit.sha`
  核对再重试**；gh CLI 通道在干扰窗口内稳定，git TLS 间歇性被切（KI-018 家族）。
- **编排者越界无例外**：一行级工作树修改（gofmt -w、workflow 一行）也是实现，
  必须派 caliber:coder——program-forge D2 不设「机械修复」豁免（用户裁定 2026-09-26）。

## 落地动作（本单元已完成）

- CI `-p 1` 根治 + KI-018b 登记 + TODO 三行（flaky STUN/format 既有面/……）+
  plan §9 勘误 17 条 + 编排者违例台账登记。
