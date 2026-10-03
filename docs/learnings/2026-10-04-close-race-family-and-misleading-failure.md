# 收尾竞态家族：同一修复不覆盖全腿型 / 失败 UI 吞掉判别信息

> 来源：PC-02 验收批 GUI 实测（2026-10-04）。现象、证据链与修复全过程见
> .caliber/exec/2026-10-03-pc02-link-checkup/debug-send-false-fail.md（debugger 席）
> + progress.md 生产部署段；修复 = main fb93a85（RecvConfig.close_grace_ms + SessionCard
> 错误码行）。用户原话「这个问题上一轮 campaign 已经修好了，怎么现在又出现了」即本篇
> 的题目。

## 何时需要

- 修任何「连接/会话收尾」类 bug 时——先枚举全部腿型（relay/strict-QUIC/未来的多路径），
  确认修复覆盖面，禁「修一处=修一族」的默认假设；
- 用户报「某端显示失败但数据其实到了」类幻影失败时——先拉 server 权威账做三端对账，
  再定哪端说谎；
- 设计失败 UI 的错误呈现时（错误码是诊断的第一证据，不是装饰）；
- 用 e2e 复现 GUI 问题时——先确认 e2e 模式参数与用户实际设置一致（模式/开关/路径）。

## 一、现象与误导性（三方各执一词）

5MB 传输（strict 直连，本机双实例↔生产 ECS）：接收端「传输完成」、发送端「传输失败」
（红字无详情）、server DB `state=completed, transferred=total=5212309`。
三方矛盾，但**数据一个字节不少**——纯收尾误判。

用户记忆「上一轮已经修好」指向真实存在的修复：2026-10-01 recv/session.rs 的「收尾
Io 误报根因修复」（VERIFY 已入写管道时直接 drop 会令 RelayConn 写泵被 abort、帧被
close 超车丢弃→发端 VerifyWait 收 4002→SendError::Io 误报；修法=wr.shutdown() 排干
写管道再 close）。**该修复只覆盖 relay 腿的「写泵 abort」一跳**。

## 二、漏面：strict 直连腿的 connection 层超车（同族不同跳）

strict 直连腿的收尾语义完全不同：

1. R 完成 → VERIFY 写出 + `wr.shutdown()`（quinn SendStream finish = FIN，stream 层
   保序，这一步没问题）；
2. `run_recv` 返回 → spawn 闭包结束 → **QuicConn/Endpoint Drop**（发送侧 frame 层修
   够不着）→ quinn 发 CONNECTION_CLOSE；
3. FIN 与 CONNECTION_CLOSE 背靠背出发，对端 quinn 栈收到 CONNECTION_CLOSE 后未读的
   stream 数据随 reset 丢弃 → S 端 VerifyWait 读到连接终结而非 VERIFY；
4. S 判 Err → send-report error → UI「传输失败」。

铁证链（三端对账+时序定界）：

- server 权威账：completed + 全量字节 + relay-usage POST `reported_at=11:51:40.969`
  且 bytes=5212309=**全量已确认**——失败是即时的（发完 DONE 后 <1s），不是 15s
  Timeout（区分「连接终结类」vs「超时类」的定界证据）；
- m2relay 日志双 conn `close=clean_peer` + hub `PEER_GONE`：排除 KI-039 同族的按流
  RST 干扰（环境说），也排除「R 端异常断连」——clean close 是 decide_connect 确立
  直连后的正常清理；
- e2e 反证分模式：`selfloop --mode relay` 5MB ×10 **全 ok**（relay 腿修复在位 +
  hub G5 尾块保序）；`--mode strict` ×5 全 `punch_timeout`（同机双设备打洞环境性
  失败，到不了传输段）——**e2e 只跑 relay 模式时对 strict 腿零覆盖**。

## 三、修复与设计要点（fb93a85）

- `RecvConfig.close_grace_ms`（默认 2000）：Ok 收尾 `wr.shutdown()` 后持连宽限，
  等对端 VerifyWait 读走终帧再放行 Drop；**仅 Ok 路径生效**（Err 路径对端已判败，
  宽限无意义）；测试面 28 处 `test_cfg()` 注 0 免拖慢。
- 备选修复（本轮未做，记档）：S 端 VerifyWait 内连接终结且 acked==total 时查 server
  终态降级为 Ok——服务端权威账兜底，兼收 KI-040 族（完成补报冲突类）。
- UX 代价：接收端「传输完成」卡延迟 ~2s 出现（shutdown 在 report emit 之前）——
  可接受；若未来不可接受，方案 = run_recv 签名改借出 conn/内核内延迟 drop。

## 四、教训（可复用纪律）

1. **收尾竞态是家族不是点**：relay 腿（pipe 写泵 abort + ws close）与 QUIC 腿
   （stream FIN + Connection drop 的 CONNECTION_CLOSE）语义不同源，任何一处的
   「close 超车」修复必须问一句——*其他腿型的同位跳是什么语义*？多路径架构
   （PathController fallback）只会让腿型更多。
2. **quinn 语义钉子**：Connection drop = 隐式 CONNECTION_CLOSE，对端未读 stream
   数据随 reset 丢失；graceful 收尾 = 全部 stream finish 后**持连宽限**再 drop，
   等待窗要覆盖对端 RTT+处理时间。
3. **三方对账是幻影失败的首选判据**：server 权威账（DB 终态+usage bytes）与两端
   UI 矛盾时，先对账再改码——本次若先信「发送失败」去修发送链就南辕北辙。
4. **失败 UI 必须显错误码**：本次失败卡红字无详情（SessionCard 只对 strict 三分类
   显示 reason），唯一判别信息被抹掉，诊断被迫绕行 e2e 复现+日志考古。修复后
   lastReason 变体码原样小字直显（G4 纪律内：变体名级，无 sid/路径）。
5. **e2e 复现先对齐模式参数**：用户的 `strict_direct: true` 是第一事实，e2e 默认
   relay 模式十连绿不能给 strict 腿背书——复现前先读 settings/开关实况。
