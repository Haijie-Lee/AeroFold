# U-M2-02 复盘：集成面假绿三连与强度验收纪律

> 来源：U-M2-02 中继生产化（2026-09-24）。7 个过程缺陷中 5 个属「测试全绿但真栈必坏」家族；
> 另有同一二进制在不同部署轮 10 轮 3-4 败曾被单轮 PASS 掩盖。全文证据均可在
> .caliber/review-logs/2026-09-24-u-m2-02-relay-prod-plan.md 与分支 2026-09-24-u-m2-02-relay-prod
> 各 commit 红绿实证中复核。

## 何时需要

- 为「带真库/真网络语义的集成层」写测试与验收时（WS/TLS/并发 attach/进程信号）。
- 部署验收判定「通过」前；评审「测试全绿所以没问题」的结论时。

## 一、集成假绿三连（fake-conn / example / 串行化）

1. **fake conn 不触真库语义**：T3 的 close code 交付用 fakeConn 全绿；真库（coder/websocket
   v1.8.15）对 ctx 取消是 Abrupt close（AfterFunc 强关），「先 cancel 后 Close」的 teardown
   让全部 close code 在真 conn 上永远送不到对端。→ **凡交付面依赖库行为（超时/取消/关闭序），
   至少一条真栈测试**（T5 用真 conn 测 SIGTERM 4007 抓住）。
2. **example/CLI 无测试覆盖**：conformance 的 URL 拼接缺陷（ticket 从不进 query，生产恒 400）
   不在任何测试树里——fake-relay 不走该路径、真 TLS 用例直传完整 URL。→ **验收器的组装代码
   （mk_opts/参数面）要有自己的用例**，哪怕最简单的「捕获升级 URI 断言含 ?ticket=」。
3. **单测串行化屏蔽并发缺陷**：attach 全部串行执行，guest-first 查表竞态（生产 join! 双腿
   并发，guest 先到站即 4003）在全仓 -race 22 包绿下漏网。→ **并发入口要有真并发回归用例**
   （起跑屏障+多轮迭代），串行化绕开竞态=把缺陷留到生产。

## 二、强度验收纪律（调度彩票）

- 同一二进制 daaa36a：单轮部署验收 PASS；换轮重部署后 10 轮 3 败；3f40b33 同法 4 败。
  失败是 µs 级抢锁次序分布问题——**单次 PASS 无证据力**。
- 纪律：真并发/竞争路径的部署验收 **N≥10 轮全 PASS**；且每轮失败形态要归因（同形重复=
  确定性缺陷，偶发=竞态），不许「重跑过了」结案。
- 配套：负载敏感断言（实时 waitFor/整形下界）要么放宽到只保留契约面（防切流契约在上界，
  「数据在流」下界放到 200KB），要么把实时等待上限放宽到纯调度延迟量级（fake-clock 事件
  确定性不耗真实时间，2s→10s 不弱化断言）。

## 三、库语义坑（速查）

- **rustls 0.23 必须 process CryptoProvider**：tokio-tungstenite 的 `rustls-tls-webpki-roots`
  feature 走 tokio-rustls default-features=false → 零 provider → `ClientConfig::builder()`
  直接 panic（双平台确定性）。修法=根 Cargo.toml `[workspace.dependencies]` 显式
  `rustls = { features = ["ring"] }` + 使用方显式声明（feature unification 恰激活一个）。
- **tungstenite 0.30**：默认上限 64MiB/16MiB（须显式 4MiB）；无 permessage-deflate；close()
  仅入队帧且**无内建超时**（须自驱动+自加超时）；读 cancel-safe；WebSocketStream 不是
  AsyncRead/AsyncWrite（须自适配层）。全文见 docs/architecture/wire-contract-relay.md 附录 A。
- **内联 base64 命令须标准填充**：GNU `base64 -d` 拒绝无填充输入（plan 命令里内联 base64
  blob 用 `printf | base64 -w0` 生成后自查长度 %4==0）。
- **coder/websocket 限时写**：`mu.lock(ctx)` 等锁超时只报错不关 conn；`setupWriteTimeout`
  的 AfterFunc 强关只在 writeFrame 内挂——「排队等锁超时=干净丢帧，线上写超时=conn 阵亡」
  两分支后果不同，设计限时写时分别推演。
