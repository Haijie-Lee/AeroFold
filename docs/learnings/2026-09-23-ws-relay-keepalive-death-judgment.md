# 2026-09-23 WS 中继数据面冒烟（U-M2-01）——保活死判与库语义陷阱

> 类型：验证 trail + 测量装置设计教训
> 触发场景：写任何「饱和自推链路上的保活/死判」逻辑；用 coder/websocket v1.8.15 做吞吐测量；依赖容器日志做判据

## 1. 本次任务是什么

E4 gate 最小 WS 中继（m2relay + m2probe）三网数据面冒烟。自环四例全绿后，真实网络首个 60s 窗即在 25s 处死亡——三轮修复（F1-F3）才暴露完整因果链。两网（hairpin/a-corp）最终 36 conn 全 peer_close，J1 两网 PASS，瓶颈精确定位 ECS 出口带宽帽。

## 2. 核心教训：ping RTT 不是死判据（F1-F3 因果链）

饱和自推（服务端满速推流）下，**本端 ping 排在自己数据帧的写队列后面**（coder/websocket 写互斥串行化），ping 可能根本出不去；pong 回程还要排在 MB 级下行数据后面。实测：hairpin pong RTT 4-9s、a-corp 整窗 0 次 pong 成功。基于「ping 10s 无应答即死」的判死会杀掉**完全健康**的满速传输。

- 正确判据 = 契约原文：「距最近一次收到**任何帧**（数据/pong）≥30s 才判死」（recvDead/lastIn 断流口径）
- 服务端 source（自推）模式**没有可用死判信号**（客户端设计上不发数据 + 本端 ping 出不去）→ 不做 keepalive 判死，写成功即存活证明，异常对端由写超时抓住
- 实证出处：hairpin-dl1 首跑 60s 窗 25s 整 midstream_cut（15+10）；a-corp-dl2 两连杀（25.00s 服务端 keepalive_timeout / 46.8s lastIn 冻结必杀），修 ad9ad42 后同参 PASS

## 3. coder/websocket v1.8.15 库语义（全部读源码实证）

| 语义 | 出处 | 后果 |
|---|---|---|
| 默认读上限 32768 B（SetReadLimit(n) 内部 +1 B 余量） | read.go | 256KiB 帧被打死在半途（`read limited at 32769 bytes`）——收发大帧两端都要 SetReadLimit |
| 任何挂库方法的 ctx 取消 = 硬拆整条 TCP（AfterFunc c.close()） | conn.go/write.go | cancel 挂起的 Reader/在飞 Writer = close 交换无从发生，对端只见 EOF/RST——优雅关连必须「置 closing → 停发新帧 → 等在飞帧落地 → Close → 最后 cancel」 |
| Close(code, reason) 无 ctx 形参，自带 5s+5s 超时 | close.go:88 | v1.17+ 的 Close(ctx,...) 形态不适用 |
| Ping(ctx) 同步阻塞等 pong；pong 仅在读循环内消费 | conn.go:223 | 禁止读泵内联 ping（自锁）；保活必须独立 goroutine |
| 压缩零值即禁用（CompressionDisabled=iota 首值） | compress.go/dial.go/accept.go | 两端 nil 选项 = 不协商 permessage-deflate——吞吐测量前提成立前必须实证此条 |

## 4. 测量装置/流程陷阱

- **自环全绿 ≠ 路径覆盖**：预算型自环天然全走 cap 收口路径，timer 收口（真实测速必然）零覆盖——审查分席抓出 ul/echo timer 收口假 midstream_cut P0。自环例必须覆盖「预算打不满」场景（ul 3s/4000MiB 环回）。
- **docker compose up --build 重建容器 = 清空 logs**：判据依赖容器日志时，源码一改就丢证据。要么挂 logging driver 落盘，要么最终二进制上一次性跑完全矩阵（本次 D6 裁定重跑）。
- **多宿主出口下 ifconfig.me 类服务不可作网络身份判据**：企业宽带境外流量走 HK 线、到 ECS 走 183.14.x——身份以服务端 XFF/remote 为权威（D5）。
- **饱和链路的 close 交换也要排队**：窗末 close 帧等写互斥+回程排队，elapsed_ms 含数秒握手耗时（信息字段，不影响判据但影响 runs 间隔估算）。
- **heredoc 追加台账 ~4.3KB 在 4KB 截断线边缘侥幸存活**：超 4KB 内容坚持用 Write 工具（老陷阱三犯边缘，本次 PostWrite tail 验证）。

## 5. 实测结论（供 M2 决策引用）

- hairpin（ECS 自环）dl 60s = 3.66-3.99 Mbps ≈ a-corp dl 60s = 3.85-3.93 → **两网瓶颈同为 ECS 出口带宽帽（~4Mbps 档）**；ECS 入站不限（a-corp ul 60s = 24.75-25.83 Mbps）
- 中继吞吐上界 = ECS 出口档位；D20 衰减两网均无（60s ≥ 30s×0.8 全过）
- WS bulk 数据面在 hairpin/企业宽带两网均无 midstream 过滤（KI-018 阴性，两网）；蜂窝/B 家宽待测

## 6. 产物落点

- 代码：server/cmd/m2relay（E4 服务端）、tools/m2probe（四模式探针）；分支 2026-09-23-u-m2-01-ws-relay-smoke（dad7e8f→ad9ad42 六 commits）
- 部署：ECS /opt/aerofold/server（m2relay 容器 + Caddy /m2relay* 反代，healthz/404 双断言 PASS）
- 证据：.campaign/evidence/m2/u01-ws-relay-smoke.md（部分完成态）；RAW + 36-conn 规范日志在 .caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/raw/
- B 端包：.caliber/exec/2026-09-23-u-m2-01-ws-relay-smoke-plan/b-side/m2probe-b.zip（含 token，不入 git）
