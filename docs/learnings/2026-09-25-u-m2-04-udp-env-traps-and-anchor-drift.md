# U-M2-04 复盘：UDP 环境两陷阱与 plan-program 锚漂移

> 来源：U-M2-04 diag NAT 分类（2026-09-25）。三个坑中两个在 plan 期被双声部审查抓出（未入码），
> 一个在 gate 首跑暴露（机械事实源漂移）。全文证据可在 .caliber/review-logs/
> 2026-09-25-u-m2-04-nat-classify-plan.md、分支 2026-09-25-u-m2-04-nat-classify 各 commit
> 与 .campaign/program/U-M2-04-result.md 复核。

## 何时需要

- 写/审 UDP 打洞、STUN 探针、NAT 判型、任何「等异源端口回包」的网络代码时。
- 容器内自测双端口 STUN/打洞语义时。
- 编排 campaign 单元 plan 中任务产物落盘路径时（gate 锚对齐）。
- 复核 RFC 属性定义位置时（防按记忆引节）。

## 一、已连接 UDP socket 的 OS 层源过滤（探针禁 Dial 形态）

`net.Dial("udp", …)` 后内核只放行同源地址+端口的回包——兄弟口（3479）回包被静默丢弃，
`ReadFrom` 永远等不到且无报错。STUN CHANGE-PORT 语义（从另一端口回包）在 Dial 形态下
**结构性不可测**。探针/打洞代码必须 `net.ListenPacket` + `WriteTo` + `ReadFrom` 后判源地址。
实证：plan R1 声部 A 抓出（T4 落码前）；ECS 自测以 ListenPacket 形态 nat2/ok 五行命中。

## 二、docker-proxy 的 connected-UDP 语义（容器内自测须打网关地址）

compose 端口映射默认经 userland docker-proxy，它对后端容器用**已连接** socket——
外部从宿主 127.0.0.1 发入的包，经兄弟口返回的回包在 proxy 层被吞。容器内自测双口
STUN 须把探针目标指向 docker0 网关（172.17.0.1）而非 127.0.0.1，或改 host 网络。
实证：fresh 闸口 5 P2 之一（T6② 127.0.0.1→172.17.0.1），否则 ServeAlt respond_alt 腿
在 compose 环境必假阴——「测试绿但语义没测到」家族的网络版（前篇 false-greens 同源）。

## 三、plan 自造产物路径 vs program.yaml gate 锚（机械事实源漂移）

plan T7 自造证据文件名 `u04-nat-classify.md`；program.yaml 的 gate 字段写
`u04-diag-nat.md`。gate 机械校验只认 program.yaml → 首跑 MISSING。修复=重命名+三处
引用同步（result/台账/plan §8 勘误行）。**教训：plan 期任务产物的落盘路径必须照抄
program.yaml 对应字段（gate/产物锚），plan 作者无权自造命名**——编排者与 plan 审查
清单都应加「落盘路径与程序事实源一致」核对项。

## 四、RFC 5780 属性定义位置（防记忆引节）

CHANGE-REQUEST(0x0003)/CHANGE-IP(0x0004)/CHANGE-PORT(0x0002)/OTHER-ADDRESS(0x802c 旧
RESPONSE-ORIGIN 等) 定义在 **RFC 5780 §7.2**（属性注册节），不在 §4（那是行为描述）。
RESPONSE-ORIGIN/OTHER-ADDRESS 的 0x802b/0x802c 取值经 WebFetch 对原文证实后才进常量。
另：单 IP 观测下三维判型的保守边界（EIF|ADF→nat2、ADM|EIM→stable、ADPM→nat4、
挂起项触发器=第二公网 IP）已钉在 C.12/矩阵注——后续判型工作先读那两处再动手。
