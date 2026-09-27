# U-R-02 复盘：产品触发链以 server 源码重推 / 单例路由是测试互证的结构性障碍

> 来源：U-R-02 recv-answer 单元（2026-09-27）。两条均有实证出处
> （分支 2026-09-27-u-r-02-recv-answer 各 commit 与
> docs/plans/2026-09-27-u-r-02-recv-answer-plan.md §9-0 彩排 10 发现可复核）。

## 何时需要

- 按「offer/弹窗/accept」类事件顺序设计产品触发链前；写涉及「WS 事件集+server push 时序」的设计前；
- 设计或评审模块级 OnceLock/全局单例路由类引擎模块的可测性时（双实例并发互证面）；
- strict_direct_loop/answer_interop 型双回环测试拆并、共享 mock 提取时。

## 一、产品链真实顺序要以 server 源码为准重推

彩排 F1 抓到 guest 同意链对 server accept 门为**环**：offer 只在 accept 后推 /
弹窗只开在 offer / accept 只发自弹窗——三节点互为前置，生产链死链（plan §9-0
P1-①）。死因不是代码 bug，而是设计期按「offer 先行→弹窗→accept」的想然顺序
钉触发链，未对 server 实文的 accept 门核对。修复=T3 重钉真实链（commit
8ce2ba4）：ws.ts 补 `pair.request` case → AwaitingConsentDialog 开窗源改
`incomingRequest`（不再等 offer）→ acceptSession → guest offer 到达
（connect.session_offer accept 后双推，GET relay-offer 兜底）→ answer_start。

- 机理：想然顺序过得了类型检查与单测（每段局部逻辑各自成立），只在彩排/集成
  期以死链现形；server 的 push 点位是事件顺序的唯一真源，UI/引擎侧任何
  「谁等谁」的箭头都必须能在 server 实文上指出对应 push 行。
- 纪律：**「WS 事件集+server push 时序」实文核对前禁止设计触发链**——先从
  server 源码重推真实顺序（谁推谁、何时推、推给谁），再往下挂 UI 开窗与
  引擎起跑条件；本仓库判例即 U-C-03「WS 鉴权帧构造对照 server 源码硬纪律」
  的时序版推广。

## 二、单例路由是测试互证的结构性障碍

strict_direct 原为模块级 OnceLock pending/gate 单例：同进程第二个引擎腿
（guest）与 host 腿并发即互踩——路由表/触发闸各只有一份，两腿互写对方状态，
「双引擎并发互证」测试在写之前就死（plan §9-0 F4「路由单例互斥」）。T0 裁定
解除为按 session_id 键控的多路表（commit 77dab10，语义更真：生产本就多会话）：
改后 host/guest 各持各腿，异会话串扰**结构性不可达**，而非「测试里别并发」的
纪律性规避；T4 引擎层互证（commit ab6c4e0）双腿并发即靠此立住。

- 机理：单例把「生产常态形态=多会话并存」压扁成「进程内一份」，测试要的第二个
  实例恰恰是生产常态；`#[cfg(test)] reset` 钩子路线只换来「记得 reset」的
  新纪律，键控多路化以相当成本换来串扰不可达。
- 纪律：**把可测性当结构问题不当纪律问题**——选型判据：测试需要的第二个实例
  是不是常态生产形态？是则按自然键（session_id）多路化，不选 reset 钩子；
  评审引擎/路由类模块时把「能否同进程双实例并发跑」列为可测性检查项。
