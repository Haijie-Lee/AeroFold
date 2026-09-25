# U-M2-05 复盘：quinn 流公告语义 / 确认方早退半通 / 火绒杀 shim

> 来源：U-M2-05 QUIC 打洞 fast-path（2026-09-25）。三个实证级缺陷+一个环境发现均在
> 执行期由 TDD/终审抓出修复。全文证据可在 .caliber/review-logs/2026-09-25-u-m2-05-quic-punch-plan.md
> 与分支 2026-09-25-u-m2-05-quic-punch 各 commit 红绿实证中复核。

## 何时需要

- 用 quinn 0.11 做 accept_bi/open_bi 流交换、或任何「对端 accept 依赖本端先写」的 QUIC 流语义时。
- 设计 UDP 打洞/请求-应答竞速协议时（确认方退出时序）。
- 本机 cargo/rustup 命令遇 SSL connect error（schannel）而 curl 正常时。

## 一、quinn 0.11：open_bi 不写数据，对端 accept_bi 永不就绪

quinn-proto 的流只在对端**收到首字节**后才进入对端可 accept 集——`conn.open_bi()` 返回的
(Tx,Rx) 在写出一个字节前，服务端 `accept_bi()` 永远挂起。本单元修法=accept_or_open 内嵌
1B 公告字节（client 写/server 消费，协议字节不入应用计数域）。凡是「先建流、后按需用」
的 QUIC 设计都要显式处理这个公告语义，否则 acceptor 侧静默挂死。

## 二、竞速协议的「确认方早退」半通

打洞确认（PUNCH→ACK）若确认方收到 ACK 即退出应答循环，对端最后几发 PUNCH 滞留 socket
缓冲无人应答→对端必然 Timeout——双端结果不对称，表现为「我通你死」。修法=确认后保留
宽限窗（CONFIRM_GRACE=300ms）继续对 PUNCH 回 ACK。这是 U-M2-02「半通挂死」Review Focus
的变体：**退出时序本身就是协议的一部分**，任何「收到即返回」的单侧早退都要补 drain 宽限。

## 三、Windows 火绒按进程杀 rustup shim 的 TLS

症状：`cargo build` 报 `[35] SSL connect error (schannel)`，确定性复现；同期 curl.exe
（同为 schannel）与 PowerShell 全正常——网络路径无恙，是火绒对 `~/.cargo/bin/cargo.exe`
（rustup shim）按进程过滤。绕行=直调工具链本体
`C:\Users\Administrator\.rustup\toolchains\stable-<host>\bin\cargo.exe`（源仍 crates.io
直连，~/.cargo/config.toml 零改动）。根治=用户把 shim 加火绒信任列表（本机清单已建提醒）。
同类症状先比对「同 TLS 后端的其它工具」再下网络结论。

## 四、流程注记（次要）

- plan 期 FPX「先读后写」双端死锁、relay ConnStats 密文域计数假绿——均为 plan-forge 声部
  在进码前抓出的设计级缺陷（详见该审计），证明逐字执行者读者视角的审查在协议类 plan 上
  价值更高。
- `.campaign/` 证据不入 git（c2efa15 裁定）——派工写「commit 证据」步骤前先查该裁定，
  避免执行者上报阻塞。
