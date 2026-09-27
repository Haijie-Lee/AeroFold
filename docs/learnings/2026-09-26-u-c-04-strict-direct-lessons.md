# U-C-04 复盘：禁中继兜底的控制面/数据面边界 / 回环全环测试形态

> 来源：U-C-04 strict-direct 单元（2026-09-26）。两条均有实证出处
> （progress 台账 .caliber/exec/2026-09-26-u-c-04-strict-direct/progress.md
> 与分支 2026-09-26-u-c-04-strict-direct 各 commit 可复核）。

## 何时需要

- 写/裁「禁中继兜底」「禁降级」类需求（FR-8.8 家族）的排期与实现前；
- 设计严格模式/降级模式并存的协议面（哪些信道允许复用控制面）时；
- 评估「真网才证得了」的测试面、设计回环等价资产时。

## 一、「禁中继兜底」类需求须先钉控制面/数据面语义边界

plan 彩排审查 P1 提出 FPX（指纹交换）走 relay 控制信道是否违反 FR-8.8
「禁中继兜底」——字面读禁令会让 FPX 信道根本不存在（strict 直连前的
指纹交换无替代路径）。裁定 D-C2a：FR-8.8 禁的是**数据面**中继兜底，
FPX 经 relay 控制信道（Noise-E2E 中继信道）承载属控制面复用，不违禁
（progress.md:13）；与架构页 p2p-direct-path.md 信任模型节一致性已核。

- 纪律：**「禁 relay」「禁降级」字面禁令落实现前，先钉死它约束的是
  控制面还是数据面**——信任模型（复用 Noise-E2E 中继信道即端到端可信）
  先于编排放行，否则要么禁令扼杀必要信道、要么实现被字面裹挟绕开审计。
- 同源登记：TODO「严格模式 FPX 信道信任模型注记」行（p2p-direct-path.md
  修订或安全复审时批补注 strict 分支）。

## 二、回环全环测试形态可把「真网才证得了」的面压到回环

T4 回环全环冒烟 487 行一次成立（progress.md:14，commit 9d825f0）：
mock REST（会合协议面）+ prebound_punch_pair（punch 竞速面）+
memory_relay_pair（中继面）+ 壳内移植协议对端（fake_receiver——QUIC
收场语义移植，非降级桩）拼出 send_engine 全链路，strict 三分片路径
（FPX→QUIC 直连→完成）在回环即验真，不依赖真网打洞成功。

- 纪律：**「真网才证得了」的判定要先拆面**——协议正确性/接线完整性/
  状态机迁移通常可在回环证；真网只余「过滤器/ NAT 形态是否放行」一问
  （本单元残面即 KI-018b ClientHello 指纹过滤，换网档执行 U-R-04）。
  配料清单：mock REST + prebound_punch_pair + memory_relay_pair +
  壳内移植协议对端（移植语义而非 stub 吞错）。
