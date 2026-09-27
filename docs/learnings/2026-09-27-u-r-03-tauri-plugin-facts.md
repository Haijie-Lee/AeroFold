# U-R-03 复盘：Tauri 2 插件三面接线缺一即假绿/假死 / server 既有语义优先于客户端组合

> 来源：U-R-03 recv-ui 单元（2026-09-27）。两条均有实证出处
> （T0/T3 commits 71b0fe4/e7ce04e、server/internal/httpapi/keys.go 实文、
> docs/plans/2026-09-27-u-r-03-recv-ui-plan.md §9-0 彩排 15 发现可复核）。

## 何时需要

- 给 Tauri 2 壳接任何官方插件（notification/dialog/tray-icon 等）时；评审「build 绿=接线成立」类结论前；
- 为客户端设计「多步组合既有端点」的写操作方案前（先清点 server 是否已有该语义）。

## 一、Tauri 2 插件三面接线清单：crate+npm 包+capabilities 缺一即假绿/假死

Tauri 2 官方插件的完整接线面有三处：Rust 侧 crate 依赖与 `.plugin(...)`
注册（Cargo.toml/lib.rs）、前端 npm 包（package.json，JS 绑定）、
capabilities 权限条目（capabilities/default.json）。彩排与执行各抓到一面
缺失，失败形态不对称：

- npm 包缺失（彩排 F3：npm JS 包面整体缺失）：JS `import` 无模块可解析，
  build 直接红——**可拦截**，fail loud。
- capabilities 权限缺失（彩排 F8：core:window 权限缺→点击通知假绿死）：
  cargo/tsc 全绿，运行时 invoke 被权限层静默拒绝——**不可拦截**，fail
  silent，功能假死。通知点击聚焦即此案例的延伸：权限修齐后桌面侧仍无
  click 事件可订（@tauri-apps/plugin-notification 2.5.0 桌面无
  onNotificationClicked——T3 实文核对 dist-js/index.d.ts 导出面），点击
  聚焦诉求挂 TODO（docs/TODO.md 2026-09-27 行）。
- 机理：npm 面处在编译期类型检查路径上（缺=模块不存在，红）；capabilities
  是运行时门（缺=invoke 被拒，绿）。两面失败形态不对称，导致「cargo check
  + tsc 全绿」对 capabilities 缺失零检出力——编译级验证对该面是盲的。
- 纪律：**Tauri 插件接线验收必须三面逐项核对**（Cargo.toml/`.plugin`
  注册/package.json/capabilities 条目），「build 绿」不构成接线成立的
  证据；涉运行时行为的插件面（通知点击/托盘交互）在纯编译验证批次只能
  登记 TODO 实测项，不得声称完成。实证=T0 71b0fe4（三面同批接线：
  Cargo.toml+package.json+capabilities/default.json+lib.rs）、T3
  e7ce04e（通知命令面+插件 API 实文核对）。

## 二、server 既有语义优先于客户端组合

彩排 F6 抓到密钥轮换的想然方案：客户端「POST 新钥+DELETE 旧钥」两步式
组合。而 server rotate 端点 `POST /api/v1/receive/keys/{id}/rotate`
body `{immediate:bool}` 本就是 grace/immediate 双态（keys.go:167
`Immediate bool`，缺省 false=宽限轮换）：`immediate:false`=旧钥入
grace 120s+rotated_from 血缘（FR-3.6a 直接映射）；`immediate:true`=旧钥
即刻 revoked（FR-3.6c）。客户端两步式不仅画蛇添足，还引入非原子窗
（POST 成而 DELETE 败=双活钥并存）。

- 机理：客户端视角看不到服务端既有语义是常态（跨仓/跨语言），「用基本
  操作组合出需求」是客户端惯性；组合方案的代价（原子性丢失/语义漂移）
  设计期不可见，只在并发与失败路径现形。
- 纪律：**设计客户端对 server 的写操作前，先全量清点该资源面既有端点及
  其状态机语义**，需求能映射到既有端点单调用就不做客户端组合。实证=
  keys.go 实文+U-R-03 plan §9-0 F6（修后 T1 67c30a3 密钥轮换器走
  rotate 端点 immediate 双态）。
