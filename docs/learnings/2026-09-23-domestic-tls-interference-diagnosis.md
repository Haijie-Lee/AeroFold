# 2026-09-23 境内家宽到目标主机 TLS 干扰判别链（Win10 curl 结果不可作服务端 TLS 健康判据）

来源：AeroFold U-M1-06 T4 取证位判别（2026-09-23）。本机 Windows 10 19043 → 阿里云 ECS 中继目标（sslip.io 域名）可达性诊断，走完 9 步判别链定性「路径选择性干扰」。**网络性质注记（2026-09-23 修正）**：诊断当时未确认本机接入性质，本文初稿「家宽」为未核实标注；用户口径本机 = 企业宽带，U-M1-07 T2 步 0 复核为准。

## 现象族

- curl(schannel) 直连与 `--resolve` 钉 IP 均 exit 35「failed to receive handshake」；hosts 钉 IP 不解；走本机普通代理也不解（mihomo/Clash 按 `GeoIP,CN` 规则把国内 IP 直连，代理路径 ≡ 直连同一条路）。
- 服务端完全无责：ECS hairpin 对同 IP TLS 1.2/1.3 双通；无辜 SNI 有 alert 80 响应；MTU DF 1472 全通。

## 判别链（每步一个可判分叉；证据全文 .campaign/evidence/m1/u06-relay-stun-deploy.md §10）

1. **对照组先判本机栈**：baidu 直连 200 → 本机 TLS 栈健康，故障特定于目标路径。
2. **DNS 分叉**：`nslookup <域> 223.5.5.5`（公共 DNS 秒答）vs 默认解析器（超时）→ DNS 是次要问题非主因；`curl --resolve` 钉 IP 后仍败 → 彻底排除。
3. **openssl 版本分叉（定性关键步）**：默认（TLS 1.3）全链验证通过 vs `-tls1_2`「unexpected eof」→ 路径按版本选择性掐断，非 IP 级封锁。
4. **无辜 SNI 对照**：同 IP 发 `example.com` SNI → Caddy alert 80 响应到达 = 路径对「该 IP+443+TLS」无笼统封锁，服务端活着。
5. **MTU 分叉**：`ping -f -l 1472` 全通 → 排除大包（LE 证书链 ~3.5KB）丢包假设。
6. **服务端痕迹反证（中流切断定性）**：rustls 客户端超时的同时，relay 容器 ERROR 行（`did not reach established state within timeout`）时间戳与本地探针运行时刻逐秒吻合 + metrics `http_connections_errored_total` 与失败次数一致 → 本地连接**穿过了 TLS 终结到达后端**、死于 established 前 = 「放行握手、中流切断」型干扰，而非握手指纹掐杀。

## 平台事实（可复用）

- **Win10（≤1904x）schannel 不支持 TLS 1.3**，上限 1.2。Win10 上 curl 的 TLS 失败 ≠ 服务端不健康——必须用 openssl（Git Bash 自带）或独立栈复测后才可下服务端结论。
- rustls 生态（hickory 解析器）对默认 DNS 超时敏感；hosts 钉 IP 对其**不保证生效**（hickory 是否读系统 hosts 无契约），「hosts 钉完还超时」不能反推 DNS 无辜——需 curl --resolve 等独立证据。
- Clash/mihomo 系代理按 GeoIP 规则直连国内 IP：**「走代理测试国内目标」与直连是同一条路径**，不构成独立对照。
- IP 形态域名（sslip.io/nip.io）在境内路径上疑似触发形态相关干扰（本例 rustls 中流切断 + 默认解析器超时均独见于该域）；生产域名选型避开 IP 形态（项目内处置：docs/known-issues.md KI-017/KI-018）。

## 何时翻这份

- 境内家宽/ECS 间「能 ping 通、TCP 能连、TLS 挂死」类可达性诊断；
- Win10 上 curl TLS 报错要下「服务端证书/TLS 有问题」结论前；
- 中继/长连接类部署的验收取证位设计（本地视角可能被路径干扰污染，需 hairpin/服务端痕迹三角定位）。
