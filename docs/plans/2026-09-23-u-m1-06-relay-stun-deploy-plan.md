# U-M1-06 Plan — STUN 与自建中继部署（境内）

> 引擎: exec-forge（操作/部署主导）｜定级: L｜预算: 36000s｜前序: U-M1-01..05 complete
> 研究证据: `.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/research-iroh-relay.md`（下称 RESEARCH，引理均带来源与置信度）
> 台账: `.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/progress.md`
> 术语注（执行者必读）：RESEARCH A-I = 上列研究文件的节编号；KI-xxx = `docs/known-issues.md` 登记项编号；D10/D20 = M1 草案（`.campaign/program/aerofold-m1-draft.md`）登记的待裁定决策门编号；SRS :nnnn = `docs/AeroFold-需求规格与技术架构方案.md` 行号；「声部 A/B」「闸口 G/F 编号」= 编排审查流程的留痕指针，不承载执行动作；LEAKS = 证据脱敏自检计数（对脱敏后文本 grep 密钥类字段残留，命中即计数，非零退出——见 T4 步骤 8）。任务台账（progress.md）由编排者维护，执行者只写自己的任务 report：`<ws>/task-<N>-report.md`（ws = `F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/`）。

## 1. 对齐快照

### 1.1 目标重推

在境内阿里云 ECS `ecs-prod`（203.0.113.10，Ubuntu 22.04，Docker 29.8.1）上与既有 AeroFold 栈同机部署自建 `iroh-relay`（STUN/QAD 地址发现 + 中继兜底），经既有 Caddy 做 TLS 终止，7842/UDP 单独直连。gate = `.campaign/evidence/m1/u06-relay-stun-deploy.md`（境内 STUN 反射实录 + relay 建连实录 + HTTPS 可达）。资源前提已由用户裁定解除（无自有域名 → sslip.io 路线；固定带宽 → FR-8.11 照做；见 §4 Q1）。

### 1.2 道层条款

- C22：可复用开源 P2P 库，但 STUN 与中继必须自建（数据面不出自有基础设施）——禁用 n0 公共中继（`presets::N0`）。
- FR-8.11：中继兜底默认启用，但使用量可观测、可限额、可关闭。
- SRS §7.1 :2188 同机警告：iroh-relay 默认占 80/443 → Caddy 做 TLS 终止反代内部端口，**7842/UDP 单独直连保留**（承载 QUIC 地址发现，被反代后打洞辅助失效）。
- 失败的形状：relay 公网不可达；QAD 反射失败；relay 内部明文端口/metrics 暴露公网；证据文档缺脱敏；ECS 既有业务容器（fb-* 系列）被触碰。

### 1.3 开放决策点 + 方案选定记录（Q1-Q10 见 §4）

全部见 §4 澄清裁定 Q1-Q10（含用户裁定 1 条、编排者裁定 9 条）。

### 1.4 挂起项（带重访触发器）

| 挂起项 | 重访触发器 |
|---|---|
| 生产自有域名（替代 sslip.io） | 公网发布 / M2 域名采购时（→ known-issues 登记） |
| relay 鉴权 token（access config） | U-M1-07 中继限速裁决（D10/D20）或公网暴露面扩大前 |
| per-device 中继流量配额 enforcement | U-M1-07（FR-8.11 完整面；本单元只交付可观测/限额/可关闭三件） |
| KI-008 三分支 401 不 Record（限流盲区） | U-M1-07 前置：API 公网暴露前补 Record(false)+断言 |
| 证书续期后 relay 重启自动化 | LE 续期临近（签发后 ~60d）或 M2 部署硬化轮 |
| KI-006（Config.Auditor 收而不用） | 其触发器名义写「U-M1-06 装配轮」，本单元无 httpapi 装配面 → 不命中，顺延至下次装配轮（§4 Q8） |

### 1.5 前提清单

1. **安全组放行（✅ 2026-09-23 已解除）**：用户已在安全组 `sg-2zeiu0s4geyhvin7kq95` 放行入方向 `80/TCP`、`443/TCP`、`7842/UDP`（源 0.0.0.0/0，纯增量未动既有规则）。编排者复核：本地 `curl http://203.0.113.10/` → `308`（Caddy 应答）；443 TCP 通（TLS 暂失败 = 内部证书预期态，签发后即通）；7842 无监听待部署后探针实录。
2. ECS 栈 @ 86051f1 四容器 healthy（server/postgres/redis/caddy），迁移 0001-0004，部署根 `/opt/aerofold/server`（= repo `server/` 树拷贝；compose 文件名 `compose.yaml`）。
3. ECS Docker 29.8.1，daemon 已配 3 个 registry mirrors（docker.m.daocloud.io / docker.1ms.run / docker.xuanyuan.me，实测 2026-09-23）。
4. Caddy 现状：`{$ACME_DOMAIN:localhost}` site → `reverse_proxy server:8080`；`.env` 无 ACME_DOMAIN 键（实测）；caddy_data 卷在 `/data`，证书存储根 `/data/caddy/certificates`（实测现仅 `local` 内部证书目录）。
5. CI `server-ci.yml` compose-smoke **有**一条经 Caddy 443 的断言（:48 `$C -k https://localhost/api/v1/health | grep -q '"version"'`——字面不含 caddy 字样，编排者首轮 grep 漏检、工序 3.5 闸口实核纠正）→ Task 1 须同步改该断言为新口径（经 Caddy 的 API 路径应 404），否则 Task 1 提交后 CI compose-smoke 必红。
6. sslip.io 解析：`nslookup 203-0-113-10.sslip.io 223.5.5.5` → 203.0.113.10（实测 2026-09-23）。
7. 本地无 cargo/rustc（实测）→ 探针交叉编译路线（§4 Q6）。
8. 本地无 docker（实测 2026-09-23，Git Bash 与 cmd `where docker` 双查均无）→ Task 1 验证 1/4 在 ECS 侧执行；本地探针验证仅依赖 exe 直接运行。本地 Python 3.14.3（实测，`tomllib` 可用，T1 验证 2 可跑）。
9. ECS 出网实测（2026-09-23）：`static.crates.io` HTTP 200（Task 1 源码抽取可达）；`rsproxy.cn` HTTP 200（Task 2 crates 镜像可达）；`docker pull n0computer/iroh-relay:v1.2.0` 成功（17.4s，走加速器）与 `docker pull rust:1-bookworm` 成功——R4 镜像梯实测消解、Task 2/3 镜像就位。

## 2. Global Constraints（逐字复制给每个 reviewer）

- D1 事实源：状态只认落盘文件。
- D2 不实现：程序层只编排。
- D3 门：证据齐才迁移。
- D4 不稀释：不折叠 caliber 停止点。
- 证据红线：token/密钥/个人信息不进 docs 与证据文档；`.campaign/`、`.caliber/` 不入 git；证据生成必须过脱敏生成器（LEAKS 自检非零即退出）。
- 不可逆红线：ECS 既有业务容器（fb-* 系列）与其端口（1883/8883/5010/8083/18090/5000-5001）零触碰；对本栈容器只做 start/stop/up，禁 `down -v`（卷数据保全，postgres 有 U-M1-02..05 实测数据）；禁 force push。
- 版本钉死：`n0computer/iroh-relay:v1.2.0`（RESEARCH A：v1.3.0 系同一 commit 的重复 tag，高置信）；iroh crate `=1.2.0`。
- ECS 部署链三陷阱（docs/learnings/2026-09-22-ecs-deploy-chain-pitfalls.md）：①禁 rsync 源-在-目标目录内自食（用 tar 上传或源在目标外）；②Windows Git Bash 下 grep 模式禁前导 `/`（MSYS 路径转换静默吞模式）；③>8KB heredoc 静默截断（长脚本落文件传输，不走 stdin heredoc）。
- 验证命令的仪器校准：断言「归零/不存在」前先用同形命令断言一个已知存在的串命中（防坏命令假绿）。

## 3. Review Focus（≤5，spec 隐含但最伤真实用户的失效模式）

1. 7842/UDP 被反代或 SG 遗漏 → QAD 静默失效（SRS §7.1 红线）→ 钉：Task 4 断言 A4（qad_observed_addrs 非空）。
2. relay 内部 8080 误发布公网 / metrics 9090 暴露公网 → 钉：Task 3 断言 A8（宿主端口清单逐字）。
3. Manual 证书路径与 Caddy 存储布局错配 → relay 起不来 → 钉：Task 3 步骤 4 文件存在断言 + 容器日志 ERROR 归零。
4. Caddyfile 路径拆分误伤 CI compose-smoke → 钉：Task 1 验证 4（caddy validate 零错误）+ Task 1 步骤 7（server-ci.yml :48 断言改 404 口径，闸口 F1）。
5. 公开路径集合失控（把 API 路径意外挂回 443）→ 钉：Task 1 验证 5（公开路径四值逐字 + 其余 404 断言）+ T3 步骤 6/A6（`/api/v1/health` 经 Caddy 必须 404——该路径是 server 真实路由，直连 8080 为 200，404 才能证伪误转发；闸口 F2 口径）。

## 4. 澄清裁定（Q1-Q10）

- **Q1（用户裁定）HTTPS 可达口径——无自有域名怎么办？** 用户原话（2026-09-23）：「现在没有独立域名解析到当前的云主机上，有没有办法继续后续的工作？」→ 裁定 M1 走 **sslip.io 服务式通配 DNS + Let's Encrypt**：主机名 `203-0-113-10.sslip.io`，零注册零购买，真实受信证书（webpki/rustls/浏览器全认），符合 SRS :1428「复用 ACME 方案」。降级阶梯：HTTP-01(80/TCP) → 自签（SAN=DNS:203-0-113-10.sslip.io + IP:203.0.113.10，probe `--root-cert` 喂自签证书，research D/E：iroh 客户端 `CaTlsConfig::custom_roots` 为公开 API；`insecure_skip_verify` 正常构建不可用）。生产域名挂起（§1.4）。错了的代价：sslip.io 为第三方免费服务无 SLA（RESEARCH G，中置信）；且**不在 Public Suffix List → LE 50 张/7 天配额全球共享**（RESEARCH G，高置信）——签发失败即走自签降级，不阻塞 gate。
- **Q2 部署形态。** 选 SRS §7.1 原形（Caddy 终止 TLS 反代 relay 内部明文端口；relay `[tls]` 用 cert_mode=Manual 喂 Caddy 签发的证书文件，QAD 7842 共用同一证书 → 客户端默认 webpki 根可过）+ `dangerous_http_only=true`。理由：SRS :1429/:2188 为绑定权威明确 prescribed；`dangerous_http_only` 的「never manually set」是源码注释非功能禁令，与 cert_mode=Manual 组合可工作（RESEARCH B，高置信；bail 仅命中 LetsEncrypt 组合）。备选 Shape B（relay 自持 TLS + :8443）弃：偏离 SRS 形态且 relay_url 带非标端口。错了的代价：上游未来版本移除该字段——重访触发 = iroh-relay 版本升级时迁 Shape B。
- **Q3 Caddy 443 暴露面。** 443 只挂 relay 四路径（/relay*、/ping、/healthz、/robots.txt），其余 404；控制面 API 公网暴露**顺延 U-M1-07 前置**（KI-008 限流盲区未补，见 §1.4）。错了的代价：U-M1-07 前置任务多一项——已入挂起表，无遗漏。
- **Q4 relay 鉴权。** 不进 M1：SRS 无要求；开放 relay + `[limits.client.rx]` 每连接限速 8 MiB/s（8388608 B/s，护同机业务带宽）。重访触发 = U-M1-07 D10/D20。
- **Q5 FR-8.11 的 M1 面。** 三件：①metrics 9090 可观测；②rx 限额配置在位；③可关闭程序文档化（runbook + Task 4 实测 stop→502→start→200）。per-device 月配额 enforcement 归 U-M1-07。错了的代价：无——三件是草案 ：25「中继流量配额（FR-8.11）」的可交付下界，完整 enforcement 本就归属 U-M1-07 裁决。
- **Q6 探针构建路线。** 本地无 cargo（实测）→ ECS docker 交叉编译 Windows exe（rust 镜像 + `x86_64-pc-windows-gnu` target + mingw-w64 + rsproxy.cn crates 镜像 + `-C target-feature=+crt-static`），scp 本地执行 → 保持真实境内客户端视角。降级梯：windows-gnu 失败（如 crypto provider 交叉编译障碍）→ musl 静态 + ECS 本地跑（证据降级注明）→ WSL。错了的代价：降级档的 STUN 反射证据来自 ECS 自身（公网 IP 无 NAT），说服力降级——已在断言 A4 标注证据强度分档。
- **Q7 镜像拉取。** daemon 已配三加速器（前提清单 3）→ 直接 `docker pull n0computer/iroh-relay:v1.2.0`；失败梯：GitHub Release musl 二进制 + alpine 自装（官方 docker/Dockerfile.ci 同法，RESEARCH H，高置信）。
- **Q8 KI-006 触发器名义命中。** known-issues KI-006 重访触发写「U-M1-06 装配轮」，但本单元无 httpapi 装配面（不触 Go 代码）→ **不命中，留 open**，显式留痕于此；顺延至下次装配轮。登记表消费裁定：KI-008（顺延 U-M1-07，§1.4）、KI-003/004/005/007/009-016 与 TODO 三条（触发器均不在本单元域，零命中）。
- **Q9 compose 隔离。** iroh-relay 服务标 `profiles: ["relay"]`：CI/本地 `docker compose up` 不拉镜像不起容器；ECS 部署用 `docker compose --profile relay up -d`。错了的代价：无 profile 则 CI 每次拉 iroh 镜像且 relay 因无证书 crash-loop——已规避。
- **Q10 gate「STUN 反射」措辞桥接。** 草案/brief 的 gate 用语「境内 STUN 反射实录」由 **iroh QAD（QUIC 地址发现，7842/UDP）** 承担：iroh-relay 1.2.0 无独立 STUN 服务（3478 为旧端口常量，RESEARCH A），SRS :2152 本就给出「iroh-relay 自带 QUIC 地址发现，或独立 STUN」两支，本方案取前支；A4 的 `qad_observed_addrs` 即反射实录。证据文档顶部落此桥接注记，防 gate 评审字面挑战。

## 5. 契约矩阵

| 契约 | 值/形态 | 产出任务 | 消费任务 |
|---|---|---|---|
| RELAY_HOST | 公网 IP `203.0.113.10` 的 sslip.io 形态：`203-0-113-10.sslip.io` | T1/T3 | T2/T3/T4 |
| relay_url（客户端面） | `https://203-0-113-10.sslip.io`（无端口；客户端自动转 wss://…/relay） | T3 实测 | T4 |
| compose 服务名 / Caddy upstream | `iroh-relay`；`iroh-relay:8080`（compose 默认网络内域名:内部明文端口） | T1 | T1(Caddyfile)/T3 |
| compose profiles | `["relay"]` | T1 | T3 |
| 宿主端口清单 | 80/TCP+443/TCP（caddy 现行）+ `7842:7842/udp`（relay QAD 直连）+ `127.0.0.1:9090:9090`（relay metrics 仅 loopback）；**relay 内部 8080 不发布宿主** | T1 | T3(断言 A8) |
| 证书路径（relay 容器内） | `/certs/caddy/certificates/acme-v02.api.letsencrypt.org-directory/203-0-113-10.sslip.io/203-0-113-10.sslip.io.crt` 与同名 `.key`；caddy_data 卷挂 `/certs:ro`。⚠ 签发后以 `docker exec` 实测路径为准，布局不符则以实测回写 report 并同步改 toml | T3 签发 | T3 relay 配置生效 |
| iroh-relay.toml 关键值 | `[limits.client.rx] bytes_per_second = 8388608`、`max_burst_bytes = 16777216`；`enable_quic_addr_discovery = true`；quic 绑定 0.0.0.0:7842；http 绑定 0.0.0.0:8080；metrics 0.0.0.0:9090；`[tls]` 段 exact 键名由 Task 1 步骤 1 对照 v1.2.0 源码核定后填入（预期含 cert_mode="Manual"、manual 证书路径、dangerous_http_only=true、quic_bind_addr） | T1 | T3 |
| Caddy 公开路径 | `/relay*`、`/ping`、`/healthz`、`/robots.txt` → `iroh-relay:8080`；其余一律 `respond 404` | T1 | T4(断言 A6) |
| relayprobe CLI | `relayprobe --relay-url <url> [--timeout-secs N] [--root-cert <pem路径>]`；默认 timeout 20 | T2 | T4 |
| relayprobe stdout 契约 | 末行单行 JSON：`{"ok":true,"relay_url":"…","version_negotiated":"iroh-relay-v2|iroh-relay-v1","relay_connected":true,"home_relay":"…","qad_observed_addrs":["IP:port",…],"direct_addr_count":<n>,"elapsed_ms":<n>}`；失败 `{"ok":false,"error":"…"}` 且 exit 1 | T2 | T4(断言 A3/A4) |
| SG 规则（用户） | 入方向 80/TCP、443/TCP、7842/UDP，源 0.0.0.0/0 | 用户 | T3 |
| metrics 面 | 9090 任意路径返回 OpenMetrics 文本（RESEARCH F，高置信）；metrics 行前缀预期 `iroh_`（RESEARCH F 只证实 OpenMetrics 文本与 9090 端口，前缀以实测为准，不符时 Ruling 回写） | T3 | T4(断言 A5) |
| 证据产物 | `.campaign/evidence/m1/u06-relay-stun-deploy.md`（生成器 `gen-u06-evidence.py`，LEAKS:0）；`U-M1-06-result.md`（program 契约） | T4 | program gate |
| runbook | `docs/runbooks/relay-operations.md`（部署参数/证书续期后重启/关闭程序/SG 清单） | T1 | T4(可关闭实测对 runbook 复核) |

## 6. 任务块

### Task 1 — relay 部署面仓库改造

画像: 性质=配置; 难度=集成; 领域词=[docker compose, caddy, iroh-relay, TLS, 配置]

步骤（逐字执行）：
0. **分支核对（编排者 Setup 义务，派工前必须完成）**：`git branch --show-current` → 输出必须 = `2026-09-23-u-m1-06-relay-stun-deploy`；不符 = Setup 未完成，**BLOCKED 上报编排者**，不自行建分支、不自行切分支。
1. **源 schema 抽取（先于写 toml）**：在 ECS 执行
   `curl -sL https://static.crates.io/crates/iroh-relay/iroh-relay-1.2.0.crate -o /tmp/iroh-relay.crate && tar -C /tmp -xzf /tmp/iroh-relay.crate`
   （失败梯：GitHub release 源码 tarball）。struct 定义位置先定位再读：`grep -rn "struct ServerConfig\|struct TlsConfig" /tmp/iroh-relay-1.2.0/src/`（可能不在 main.rs 而在 config 子模块）→ Read 所在文件，**把 struct 原文粘贴进 task report 作证据**；据此核定 §5 契约矩阵 iroh-relay.toml 行的 exact 键名（含 `[tls]` 段 Manual 证书路径键名、`dangerous_http_only`、`quic_bind_addr`、`enable_quic_addr_discovery`、`[limits.client.rx]`）。源码事实与 RESEARCH 冲突时以源码为准并在 report 留 Ruling。
2. 写 `server/iroh-relay.toml`（新文件）：按步骤 1 核定键名落 §5 契约矩阵值；文件头注释注明「键名对照 iroh-relay 1.2.0 源码 + RESEARCH；证书路径布局 Task 3 签发后实测回写」。
3. `server/compose.yaml`：追加 `iroh-relay` 服务——`image: n0computer/iroh-relay:v1.2.0`；`command: ["--config-path", "/etc/iroh-relay/iroh-relay.toml"]`；`profiles: ["relay"]`；volumes `./iroh-relay.toml:/etc/iroh-relay/iroh-relay.toml:ro` 与 `caddy_data:/certs:ro`；ports `"7842:7842/udp"` 与 `"127.0.0.1:9090:9090"`（**不发布 8080**）；`depends_on: caddy: condition: service_started`。顶级 `volumes:` 不新增（复用 caddy_data）。
4. 重写 `server/Caddyfile` 为以下逐字内容（保持 `{$ACME_DOMAIN:localhost}` 站点名与 caddy 服务的 80/443 发布不变，只改本文件）：
   ```caddyfile
   # Caddy 反代（SRS §7.1：控制面主机 Caddy 443/TCP 自动证书）
   # U-M1-06：443 只暴露中继路径；控制面 API 公网暴露顺延 U-M1-07 前置（KI-008）。
   # 证书由 Caddy ACME 自动管理（HTTP-01, 80/TCP）；缺省 localhost → Caddy internal TLS（CI/本地冒烟态）。
   {$ACME_DOMAIN:localhost} {
   	handle /relay* {
   		reverse_proxy iroh-relay:8080
   	}
   	handle /ping {
   		reverse_proxy iroh-relay:8080
   	}
   	handle /healthz {
   		reverse_proxy iroh-relay:8080
   	}
   	handle /robots.txt {
   		reverse_proxy iroh-relay:8080
   	}
   	handle {
   		respond 404
   	}
   }
   ```
5. `server/.env.example`：**更新**既有 `ACME_DOMAIN=localhost` 行与其注释为 ECS 部署说明（ECS 部署填 `ACME_DOMAIN=203-0-113-10.sslip.io`；缺省 localhost → Caddy internal TLS，CI/本地冒烟态）——该文件已含此键（实测），不新增重复键；若实况不符（无该键）则新增一行并在 report 留 Ruling。
6. 写 `docs/runbooks/relay-operations.md`（新；`docs/runbooks/` 目录当前不存在，先 `mkdir -p docs/runbooks`；自由文本但四节标题逐字：`## 部署`、`## 证书续期`、`## 关闭（FR-8.11）`、`## 安全组`）：①部署 = ACME_DOMAIN 前置（`.env` 设 `ACME_DOMAIN=203-0-113-10.sslip.io`）+ `docker compose --profile relay up -d`；②证书续期 = `docker compose --profile relay restart iroh-relay`（LE 续期 ~60d，relay 不热重载证书）；③关闭 = `docker compose --profile relay stop iroh-relay`（FR-8.11 可关闭面）；④安全组 = 80/TCP（LE HTTP-01 验证）、443/TCP（HTTPS/WSS）、7842/UDP（QUIC 地址发现）三条规则各一行用途注。
7. **修 CI 断言口径**（闸口 F1）：`.github/workflows/server-ci.yml` compose-smoke 步骤中经 Caddy 的断言行（`$C -k https://localhost/api/v1/health | grep -q '"version"'`）替换为新口径——API 路径经 Caddy 应 404：
   `[ "$(curl -sk -o /dev/null -w '%{http_code}' https://localhost/api/v1/health)" = "404" ]`
   （**不用 `$C`**——其 `--retry-all-errors` 会把预期 404 当可重试错误空转 10 次 ~20s；其余直连 8080 的断言行不动。）
8. **提交**：`git add server/compose.yaml server/Caddyfile server/iroh-relay.toml server/.env.example docs/runbooks/relay-operations.md .github/workflows/server-ci.yml`（显式路径暂存，禁 `-A`/`-u`）→ `git commit -m "feat(server): iroh-relay 部署面（compose/Caddy/config/runbook）+ CI 断言口径"` → commit hash 记 report（Task 3 步骤 1 的 archive 输入）。

验证（期望逐字）：**1/4 在 ECS 侧执行**（本地无 docker，前提 8）；其余以仓库根为 cwd。
1. （ECS 侧）`ssh ecs-prod "mkdir -p /tmp/u06-validate"` → scp 仓库 `server/compose.yaml`、`server/iroh-relay.toml`、`server/Caddyfile` 至 `ecs-prod:/tmp/u06-validate/` → `cd /tmp/u06-validate && docker compose -f compose.yaml --profile relay config -q` → exit 0 无输出。
2. `python -c "import tomllib;tomllib.load(open('server/iroh-relay.toml','rb'))"` → exit 0。
3. iroh-relay.toml 含逐字串 `8388608`（grep 计数 = 1）与 `enable_quic_addr_discovery`（grep 计数 ≥1）。
4. （ECS 侧）`docker run --rm -v /tmp/u06-validate/Caddyfile:/etc/caddy/Caddyfile caddy:2-alpine caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile` → 输出含 `Valid configuration`，exit 0。
5. `grep -c "reverse_proxy iroh-relay:8080" server/Caddyfile` → 4；`grep -c "respond 404" server/Caddyfile` → 1；`grep -cF "handle /relay*" server/Caddyfile` → 1；`grep -cF "handle /ping" server/Caddyfile` → 1；`grep -cF "handle /healthz" server/Caddyfile` → 1；`grep -cF "handle /robots.txt" server/Caddyfile` → 1；Caddyfile 全文无 `server:8080` 残留（grep 计数 = 0；仪器校准：先 `grep -c "iroh-relay:8080" server/Caddyfile` 确认同形命令命中 4 再信 0）。
6. report 含步骤 1 的 struct 原文与键名核定结论（缺 = spec ❌）。
7. `grep -n "https://localhost/api/v1/health" .github/workflows/server-ci.yml` → 恰 1 行且该行含 `404` 判定与 `curl -sk`（无 `--retry`，负路径断言不重试）。

Interfaces: Consumes RESEARCH A/B/C/F 结论、caddy_data 卷布局（前提清单 4）；Produces §5 契约矩阵 iroh-relay.toml/compose/Caddyfile 行的全部值。

### Task 2 — relayprobe 探针 crate + Windows 交叉编译

画像: 性质=新增; 难度=集成; 领域词=[rust, iroh, quic, 交叉编译, 探针]

步骤：
1. 新建 `tools/relayprobe/`（独立 crate，不挂 workspace）：`Cargo.toml` 依赖 `iroh = "=1.2.0"`、`tokio`（full features）、`clap`（derive）、`serde_json`、`anyhow`。
2. `src/main.rs` 实现 §5 relayprobe CLI/stdout 契约。API 指针（RESEARCH E，高置信）：`Endpoint::builder(presets::Minimal).relay_mode(RelayMode::Custom(RelayMap::from_iter([relay_url 解析物]))).bind().await`；自定义根证书走 `Builder::ca_tls_config(CaTlsConfig::custom_roots([证书]))`（`--root-cert` 提供时）。**编排者裁定**（闸口 F3 实核 iroh 1.2.0 源码后修订）：iroh 1.2.0 **无无参 builder**——`builder(preset: impl Preset)` 必传 preset，presets 仅 `Empty`/`Minimal`/`N0`/`N0DisableRelay`；`N0`/`N0DisableRelay` 为 n0 公共中继面被 C22 禁用，`Empty` 会 bind 失败，故本探针一律用 **`presets::Minimal`**（无 n0 中继，满足 C22）；执行时仍对照 iroh 1.2.0 源码/官方示例核定 builder / relay_mode / ca_tls_config / QAD address-discovery **全链** API 名，每个所用 API 名 + 源码出处行写进 report（契约 JSON 字段名不变）。WS 子协议协商版本从连接结果提取（RESEARCH I：V2/V1 协商，拿不到时填 `"unknown"` 并在 JSON 加 `"version_note":"not_exposed_by_api"`，不加字段不改契约既有字段名）。
3. ECS 交叉编译。前置（**归档布局钉死：项目根 = 容器挂载根**）——本地 `cd tools/relayprobe && tar -cf /tmp/relayprobe-src.tar .`（打**内容**不带父目录，保证 Cargo.toml 落在 `/build/Cargo.toml`）→ `scp /tmp/relayprobe-src.tar ecs-prod:/tmp/` → ECS `mkdir -p /opt/relayprobe-build && tar -xf /tmp/relayprobe-src.tar -C /opt/relayprobe-build`。单条命令：
   `docker run --rm -v /opt/relayprobe-build:/build -w /build rust:1-bookworm sh -c '<四件事>'`
   四件事（sh -c 内）：① `RUSTUP_DIST_SERVER=https://rsproxy.cn rustup target add x86_64-pc-windows-gnu`（rustup 默认走 static.rust-lang.org，前提 9 未覆盖该端点；rsproxy 提供 dist 镜像，闸口第二过实测 channel toml 200）；② `apt-get update && apt-get install -y gcc-mingw-w64-x86-64`（apt 60s 无进展 = 直连卡：`sed -i 's|deb.debian.org|mirrors.aliyun.com|g' /etc/apt/sources.list.d/debian.sources` 后重试一次）；③ 写 `/usr/local/cargo/config.toml`（**必须 CARGO_HOME**：rust 官方镜像设 `CARGO_HOME=/usr/local/cargo`，写 `/root/.cargo/config.toml` 会被 cargo 忽略、rsproxy 配置失效；内容：`[source.crates-io]` `replace-with='rsproxy-sparse'` + `[source.rsproxy-sparse]` `registry='sparse+https://rsproxy.cn/index/'`）；④ `RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --target x86_64-pc-windows-gnu`。产出 `/opt/relayprobe-build/target/x86_64-pc-windows-gnu/release/relayprobe.exe`。镜像 `rust:1-bookworm` 已预拉（前提 9）。
4. `scp ecs-prod:/opt/relayprobe-build/target/x86_64-pc-windows-gnu/release/relayprobe.exe` → 本工作区 `.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/relayprobe.exe`；同程回传 `/opt/relayprobe-build/Cargo.lock` → `tools/relayprobe/Cargo.lock`（可复现构建）。
5. 交叉编译失败时的降级梯按 §4 Q6 顺序执行；每级失败把完整报错尾部 30 行留 report。
6. **提交**：`git add tools/relayprobe`（显式路径，禁 `-A`）→ `git commit -m "feat(tools): relayprobe 探针（iroh 1.2.0 自定义中继建连 + QAD 反射输出）"` → commit hash 记 report。

验证（期望逐字；本地命令 cwd = 仓库根，relayprobe.exe 用相对路径全名调用——不在 PATH 不在 cwd 顶层）：
1. 步骤 3 命令 exit 0；ECS 侧 `ls -la /opt/relayprobe-build/target/x86_64-pc-windows-gnu/release/relayprobe.exe` 产物 >1,000,000 字节（实测记录具体值）。
2. 本地 `./.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/relayprobe.exe --help` → exit 0 且输出含 `--relay-url`。
3. 本地 `./.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/relayprobe.exe --relay-url https://203.0.113.1 --timeout-secs 2` → 末行 JSON `ok=false` 且 exit 1（仪器校准：坏地址路径证明二进制可执行、JSON 契约在位；TEST-NET-3 地址不出网）。
4. report 含步骤 2 的全链 API 名与源码出处行（QAD API 是其中必查项）。

Interfaces: Consumes §5 relayprobe 契约、iroh 1.2.0 API；Produces `relayprobe.exe`（T4 消费）。

### Task 3 — ECS 部署与证书签发（SG 硬前置；inline 主线程）

画像: 性质=操作; 难度=判断; 领域词=[ecs, ssh, caddy, acme, 安全组, compose]

前置停止点：SG 未放行（本地 `curl -m 5 -sv http://203.0.113.10/` 仍 timeout）→ **BLOCKED-用户**，呈前提 1 的三条规则清单（sg-2zeiu0s4geyhvin7kq95：80/TCP、443/TCP、7842/UDP，源 0.0.0.0/0）等用户，不代执行、不猜 SG。**（2026-09-23 已解除：三条已放行并实测 80→308，见台账。）**

步骤（ECS 侧命令 cwd = `/opt/aerofold/server`，除注明外）：
1. 同步部署面（learnings 陷阱①规避——tar 上传）：本地 `git archive --format=tar -o /tmp/u06-deploy.tar <Task 1 步骤 8 记录的 commit hash> server` → `tar -tf /tmp/u06-deploy.tar | grep -c iroh-relay.toml`（= 1，证明归档的是新树而非旧 HEAD）→ scp 到 ECS → ECS 侧 `mkdir -p /tmp/u06-deploy && tar -xf <tar> -C /tmp/u06-deploy` → 把 `compose.yaml`、`Caddyfile`、`iroh-relay.toml`、`.env.example` 四文件**点名拷贝**进 `/opt/aerofold/server/`（`cp /tmp/u06-deploy/server/compose.yaml /tmp/u06-deploy/server/Caddyfile /tmp/u06-deploy/server/iroh-relay.toml /tmp/u06-deploy/server/.env.example /opt/aerofold/server/`）。备份（动手前）：`mkdir -p /opt/aerofold/backup-u06`，原三文件 `compose.yaml`/`Caddyfile`/`.env.example` `cp -a` 到 `/opt/aerofold/backup-u06/`——`iroh-relay.toml` 为新增文件无原件，其回滚 = 删除（可逆锚点就此齐备）。
2. ECS `.env` 追加 `ACME_DOMAIN=203-0-113-10.sslip.io`（先 `grep -c "^ACME_DOMAIN=" /opt/aerofold/server/.env` = 0 才追加，重复执行不追加）。
3. `docker compose up -d caddy`（.env 步骤 2 新增 ACME_DOMAIN 使 caddy env 插值变化 → config hash 变 → 重建容器并重读新 Caddyfile）→ 轮询判定（循环实现：`for i in $(seq 1 9); do sleep 20; n=$(docker logs server-caddy-1 2>&1 | grep -c "certificate obtained successfully"); [ "$n" -ge 1 ] && break; done`，合计 180s）：成功 = `n ≥ 1`；失败 = 循环走完 `n = 0`——**含第三种结局**（180s 既无成功标志也无 error，超时无信号通常是 ACME 可达性问题），一律走自签分支（失败形态原文留档：429/too-many-cert = LE 共享配额撞墙 → 走**自签分支**（§4 Q1 降级阶梯），逐步：① ECS 生成自签对——**必须 P-256，禁 ed25519**（Windows Schannel 不支持 ed25519 证书 TLS，声部 A 轮 2 本机对照实证：ed25519 握手 SEC_E_ILLEGAL_MESSAGE 失败 / P-256 通过；本地 curl --cacert 与 A2 依赖它）`openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -keyout /opt/aerofold/u06-selfsigned.key -out /opt/aerofold/u06-selfsigned.crt -days 825 -subj "/CN=203-0-113-10.sslip.io" -addext "subjectAltName=DNS:203-0-113-10.sslip.io,IP:203.0.113.10"`；② `docker cp /opt/aerofold/u06-selfsigned.crt server-caddy-1:/data/u06-selfsigned.crt` + 同形 cp key（caddy_data 卷——compose.yaml 顶级 volumes 既有键，容器重建不丢）；③ 本地 repo 同步改 `server/Caddyfile`（站点名下加一行 `tls /data/u06-selfsigned.crt /data/u06-selfsigned.key`）与 `server/iroh-relay.toml`（Manual 证书路径改 `/certs/u06-selfsigned.crt|.key`，同卷挂 `/certs:ro`）→ `git add server/Caddyfile server/iroh-relay.toml && git commit -m "deploy(server): 自签分支 tls 指令与 relay 证书路径"`（记新 hash，Ruling 留痕：T3 现场提交 = 编排者 inline 授权、显式路径暂存）→ `git archive --format=tar -o /tmp/u06-fallback.tar <新 hash> server` → `scp /tmp/u06-fallback.tar ecs-prod:/tmp/ && ssh ecs-prod "mkdir -p /tmp/u06-fallback && tar -xf /tmp/u06-fallback.tar -C /tmp/u06-fallback"` → 从 `/tmp/u06-fallback/server/` 点名拷贝该两文件进 `/opt/aerofold/server/` → `e0=$(docker logs server-caddy-1 2>&1 | grep -ci error)` → `docker compose restart caddy`（bind-mount 内容变化 `up -d` 是 no-op，restart 重跑 entrypoint 必读新 Caddyfile）→ 等 30s → **自签分支专用判定**（手动证书不产生 ACME 成功日志，上文轮询判据不适用；docker logs 跨 restart 不清空、`--since` 窗口会把触发分支的 LE error 行包进来造成假失败，故用**基线差分**）：`e1=$(docker logs server-caddy-1 2>&1 | grep -ci error)` 要求 `e1 = e0`（无新增 error）且 `curl -sk -m 6 -o /dev/null -w '%{http_code}' https://203-0-113-10.sslip.io/robots.txt` 输出 ≠ `000`（relay 未起，502 即算 Caddy 应答成功）；④ 自签 crt scp 回本地 `"F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/u06-selfsigned.crt"`（Git Bash 下必须正斜杠+引号：反斜杠是转义符会被吞、scp 会把 `F:` 解析为远程主机名；后文 curl `--cacert` / probe `--root-cert` 一律用此路径）；⑤ 证据降级注记 + ledger Ruling 留痕（known-issue 表由终审后由引擎按 schema 统一写 `docs/known-issues.md`，执行期只留痕）。
4. 证书路径实测：`docker exec server-caddy-1 find /data -maxdepth 6 -name "*.crt"` → 输出写入 report。Expected：输出非空且——LE 分支含 `203-0-113-10.sslip.io.crt`（实际深度 5：/data/caddy/certificates/<issuer>/<域>/<域>.crt，maxdepth 4 扫不到）、自签分支含 `/data/u06-selfsigned.crt`（两分支通吃一个命令）；与 §5 契约路径不符 → 以实测为准改 `iroh-relay.toml`，**ECS 侧与 repo 侧同步改**（repo 侧按 T1 步骤 8 同命令 commit，防仓库漂移；Ruling 留痕）。
5. `docker compose --profile relay up -d iroh-relay` → 30s 后 `docker logs server-iroh-relay-1 2>&1 | grep -ci "^.*error"` = 0（仪器校准：先 `docker logs server-iroh-relay-1 2>&1 | wc -l` ≥ 5 证日志与管道有效，再跑 ERROR grep）。
6. ECS 本机验证（cwd = /opt/aerofold/server）：`curl -s -o /dev/null -w '%{http_code}' https://203-0-113-10.sslip.io/healthz` → `200`；`curl -s https://203-0-113-10.sslip.io/ping` → 非空（原文留档）；`curl -s -o /dev/null -w '%{http_code}' https://203-0-113-10.sslip.io/api/v1/health` → `404`（**server 真实路由**，直连 8080 为 200——经 Caddy 404 才证明 API 未被转发上公网；`/api/v1/healthz` 在 server 不存在、404 无证明力，闸口 F2 纠正）。自签分支适用时：三条 curl 均加 `--cacert /opt/aerofold/u06-selfsigned.crt`。
7. 本地预验：`curl -m 8 -s -o /dev/null -w '%{http_code}' https://203-0-113-10.sslip.io/healthz` → `200`（公网 HTTPS 可达，Windows schannel 对 LE 证书默认信任；自签分支时加 `--cacert "F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/u06-selfsigned.crt"`）。
8. 回滚路径（**仅当步骤 3-7 任一失败时执行**；成功路径不执行回滚，只做两件留痕：`ls -la /opt/aerofold/backup-u06/` 输出进 report + 本回滚序列写进 report 与 runbook——runbook 写入后按本序列 ⑦ 同命令 commit，不留脏工作树）。回滚执行完成 = 本任务失败终态：report 记失败形态与回滚完成，**BLOCKED 上报编排者**（由编排者裁定重试或升级），不自行重试。回滚序列（顺序敏感，逐条执行）：① `docker compose --profile relay stop iroh-relay || true`（**先于**旧 compose 回拷——旧 compose 无该服务，后停必 no-such-service）→ ② backup 三文件回拷 → ③ `sed -i '/^ACME_DOMAIN=/d' /opt/aerofold/server/.env`（**必须清 ACME_DOMAIN**——不清则旧 Caddyfile `{$ACME_DOMAIN}` 命中真域名，443 会把全量控制面 API 挂上公网，正中 Q3/KI-008 红线）→ ④ `docker compose up -d caddy`（**此处必须 up -d 不得 restart**：容器 env 创建时固化，restart 不会重读 .env——删键后插值变化 → config hash 变 → 重建容器，`ACME_DOMAIN` env 回落缺省 localhost，恢复的旧 Caddyfile 随之生效；自签分支③用 restart 是因为那边 .env 未变只有 bind-mount 内容变，两处语义相反）→ ⑤ `rm -f /opt/aerofold/server/iroh-relay.toml` → ⑥ 回滚后验证：`docker ps --format '{{.Names}}' | grep -c iroh-relay` = 0；`curl -sk -m 6 -o /dev/null -w '%{http_code}' https://203-0-113-10.sslip.io/healthz` 非 `200`（危险态=ACME_DOMAIN 未清时回 200 可拦截；安全态 localhost 内部证书对 sslip.io SNI 无证书，TLS 握手失败 000/非 200）→ ⑦ runbook 改动（回滚段）如已写入则 `git add docs/runbooks/relay-operations.md && git commit -m "docs(runbooks): relay 回滚序列"`。

验证（断言，期望逐字；**本段全部命令输出 + 步骤 3/4 分支判定原文 + 步骤 6 三条 curl 输出，全文落 `F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/task-3-report.md`，供 T4 步骤 8 证据生成器消费**）：
- A7 `docker exec server-iroh-relay-1 sh -c 'command -v wget || command -v curl'` 非空（内部自检通道存在性，供排障）；relay 容器状态 `docker ps --filter name=iroh-relay --format '{{.Status}}'` 含 `Up`。
- A8 宿主端口清单逐字：`docker ps --format '{{.Names}}\t{{.Ports}}'` 中 iroh-relay 行含 `7842/udp` 与 `127.0.0.1:9090->9090` 且**不含** `:8080->`；caddy 行含 `80->80` 与 `443->443`（docker ps 的箭头形态，实际输出形如 `0.0.0.0:80->80/tcp`）。
- A9 ECS 侧 `curl -s http://127.0.0.1:9090/anything | head -c 200` 返回 OpenMetrics 文本（`# ` 开头行或 `iroh_` 计数行）。

Interfaces: Consumes Task 1 四文件 + SG；Produces 运行态 relay + 实测证书路径（T4 消费）。

### Task 4 — 境内实测链与 gate 证据（inline 主线程）

画像: 性质=操作; 难度=集成; 领域词=[实测, 证据, 脱敏, metrics]

步骤（顺序固定，全程 RAW 落盘 `/opt/aerofold/u06-chain-raw.txt`（ECS 侧）+ 本地 `F:\workspaces\AeroFold\.caliber\exec\2026-09-23-u-m1-06-relay-stun-deploy-plan\u06-local-raw.txt`（.caliber 不入 git）；**RAW 写入方式**：每步输出以 `=== STEP <n>: <名>` 分隔行起头，本地命令用 `2>&1 | tee -a "<本地RAW>"`，ECS 命令在远端内 `>> /opt/aerofold/u06-chain-raw.txt` 2>&1——不做手工粘贴；红线同 U-M1-05：RAW 含内网细节不入 git，证据文档必过脱敏生成器；ECS 侧命令 cwd = `/opt/aerofold/server`，本地命令 cwd = 仓库根）：
1. DNS：本地 `nslookup 203-0-113-10.sslip.io`（默认 DNS）→ 输出留档。
2. HTTPS 可达：本地 `curl -m 8 -sv https://203-0-113-10.sslip.io/healthz 2>&1` → 留档（含 TLS 握手行：schannel 下 `SSL connection`/证书主体行；`-v` 输出即证书链实录；自签分支适用时加 `--cacert "F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/u06-selfsigned.crt"`）。
3. relay 建连 + STUN/QAD 反射实录：本地 `./.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/relayprobe.exe --relay-url https://203-0-113-10.sslip.io --timeout-secs 30`（自签分支适用时加 `--root-cert "F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/u06-selfsigned.crt"`）→ 末行 JSON 留档（此即「境内客户端视角」证据：本机在境内 NAT 网络内，qad_observed_addrs 应为 NAT 公网映射地址）。**A4 为空时的排查序**（取证优先，勿直接改配置）：① ECS `docker logs server-iroh-relay-1` 有无 QAD/QUIC 启动行 → 无则查 toml `enable_quic_addr_discovery`；② 复核 SG 7842/UDP 规则协议确为 UDP；③ 处置后重跑本步一次；仍空 → gate 以 A4=失败如实记录（不掩饰），BLOCKED 上报编排者。
4. metrics 抓取：ECS `curl -s http://127.0.0.1:9090/metrics | grep -c "^iroh_"` → 计数留档；`curl -s http://127.0.0.1:9090/metrics | grep "^iroh_" | head -20` 抽样留档。
5. FR-8.11 可关闭实测：ECS `docker compose --profile relay stop iroh-relay` → 本地 `curl -m 8 -s -o /dev/null -w '%{http_code}' https://203-0-113-10.sslip.io/healthz`（自签分支适用时加 `--cacert "F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/u06-selfsigned.crt"`）→ `502`（Caddy upstream 失败形态）→ ECS `docker compose --profile relay start iroh-relay` → 等 10s → 同 curl → `200`。
6. rx 限额在位实证：`grep -A2 "limits.client.rx" /opt/aerofold/server/iroh-relay.toml` → 输出留档；relay 启动日志含 ratelimit 启用相关行则一并留档（拿不到不硬造，以 toml 文件为证）。
7. ECS RAW 回传：`scp ecs-prod:/opt/aerofold/u06-chain-raw.txt "F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/u06-chain-raw.txt"`（生成器三输入之一）。
8. 写 `gen-u06-evidence.py`（先读 `F:\workspaces\AeroFold\.caliber\exec\2026-09-22-u-m1-05-tus-diag-plan\gen-u05-evidence.py` 全文，沿其模式：读**三份输入**——ECS RAW、本地 RAW、`F:/workspaces/AeroFold/.caliber/exec/2026-09-23-u-m1-06-relay-stun-deploy-plan/task-3-report.md`（A6/A7-A9 与证书实测、分支判定实录的来源，T3 验证段已约定落盘）→ 逐行脱敏 → 组装断言清单 A1-A12 → LEAKS 自检非零 exit 1）→ 产出 `.campaign/evidence/m1/u06-relay-stun-deploy.md`，证据文档顶部落 §4 Q10 桥接注记。
9. 组装 `.campaign/program/U-M1-06-result.md`（K 行五件套：verdict/证据指针/偏差/rulings 摘要/遗留）。

验证（门断言全表 A1-A12，编号跨任务唯一；全部写进证据文档）：
- A1 DNS：nslookup 输出含 `203.0.113.10`。
- A2 HTTPS 可达：healthz HTTP 200 + TLS 握手成功行在档（自签分支时：`--cacert` 实录 + 证据文档顶部落「降级口径」标注）。
- A3 relay 建连：probe JSON `ok=true`、`relay_connected=true`、`home_relay` 含 `203-0-113-10.sslip.io`。
- A4 STUN/QAD 反射：`qad_observed_addrs` 非空数组（gate 措辞「STUN 反射实录」由 QAD 承担，见 §4 Q10，证据文档顶部带桥接注记；证据强度分档：本地执行 = 强证据；ECS 本地跑 = 弱证据并显式标注）。
- A5 metrics：`grep -c "^iroh_"` ≥ 5（实测具体值入档；实测前缀若非 `iroh_` 开头 → 以实测前缀 Ruling 回写本断言与 §5 metrics 行，计数 ≥5 语义不变）。
- A6 公开路径收敛：`/api/v1/health`（server 真实路由，直连 8080 为 200）经 Caddy 为 `404`（T3 步 6 输出入档）+ Caddyfile 兜底 404 在位。
- A10 可关闭：502→200 往返实录在档。
- A11 rx 限额：toml 实际文件含 `8388608`。
- A12 脱敏：gen 脚本 LEAKS 自检输出 `LEAKS:0`；证据文档无 device_token/nonce/signature/plaintext 字样（仪器校准：先对含已知样例串的临时文件验证同形 grep 命中）。

Interfaces: Consumes relayprobe.exe、运行态 relay、Task 3 实测记录；Produces gate 证据 + result 文档（program.py collect/gate 消费）。

### 枚举外行（引擎不派工，ledger 记一行）

- SG 控制台放行：用户协作（Task 3 前置停止点）。

## 7. 执行编排预分配表

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 注入档 | 领域组件（彩排后预绑定） |
|---|---|---|---|---|---|---|---|
| Task 1 | 配置 | 集成 | dispatch | `coder`→`general-purpose` | `code-reviewer`→`general-purpose` | 指令化 | verification-before-completion（验证面） |
| Task 2 | 新增 | 集成 | dispatch | `coder`→`general-purpose` | `code-reviewer`→`general-purpose` | 指令化 | verification-before-completion + systematic-debugging（交叉编译降级梯取证） |
| Task 3 | 操作 | 判断 | inline | 主线程 | `code-reviewer`→`general-purpose` | N/A（主线程自持，组合行记录） | verification-before-completion + systematic-debugging（部署故障取证） |
| Task 4 | 操作 | 集成 | inline | 主线程 | `code-reviewer`→`general-purpose` | N/A（主线程自持，组合行记录） | verification-before-completion + systematic-debugging（A4 排查序） |

引擎判定：4 任务中代码新增仅 Task 2 一个（<过半），操作/配置主导 + 部署实测 → **exec-forge**（caliber §动态组合 引擎路由）。执行顺序 T1→T2→T3→T4（T3 的 SG 前置允许 T2 提前并行准备，但审查门逐任务串行不并行）。

## 8. 风险登记

| ID | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | LE 对 sslip.io 报 429/配额墙（sslip.io 不在 PSL，50 张/7 天全球共享，RESEARCH G） | 无受信证书，gate 降级 | 可逆（择日重签） | 自签分支（T3 步 3，证书入 caddy_data 卷）+ known-issue + 证据降级注记；生产域名挂起项收口 |
| R2 | iroh-relay 1.2.0 实测缺 `dangerous_http_only` 或键名漂移 | relay 起不来 | 可逆 | Task 1 步 1 源码核定兜在前面；仍缺 → Ruling 转 Shape B（relay 自持 TLS + 8443）并回写本 plan §4 Q2 |
| R3 | windows-gnu 交叉编译失败（crypto provider/链接器） | 探针无 Windows 产物 | 可逆 | 降级梯（§4 Q6）：musl+ECS 跑（A4 弱证据档）→ WSL |
| R4 | 三加速器均无 v1.2.0 缓存且直连超时 | relay 镜像缺失 | 可逆 | GitHub Release musl 二进制 + alpine 自装（§4 Q7） |
| R5 | 7842/UDP SG 规则遗漏/协议误配成 TCP | QAD 静默失效（A4 空） | 可逆 | A4 断言拦截 → 复核 SG 协议字段；Review Focus 1 |
| R6 | 证书 ~60d 续期后 relay 仍持旧文件 | 中继 TLS 中断（远期） | 可逆 | runbook 续期重启程序（T1 产物）；挂起项自动化触发器已记 |
| R7 | relay 流量挤占同机业务带宽 | 用户既有业务受影响 | 可逆 | rx 限速 8 MiB/s（Q4）+ A5 metrics 观察；带宽挤压判定为**人工判断项**（metrics + 同机业务方感知，非自动处置），确认挤压时调低 `bytes_per_second` 并 Ruling 留痕 |
| R8 | 开放 relay 被第三方滥用 | 带宽/声誉 | 可逆 | M1 接受（Q4 Ruling）；鉴权/限速裁决 U-M1-07 |

## 9. 技能消费裁定（工序 4 彩排回写，2026-09-23）

| 任务 | 彩排建议 | 裁定 | 理由 |
|---|---|---|---|
| T1 | code-review（skill） | **弃用** | 审查席位已由 caliber §7 表 code-reviewer **agent** 承载（其系统提示内置双轴评审方法论）；再向 reviewer 注入 code-review skill = 双份纪律打架（同 ritual 声部 A 精简 prompt 之理） |
| T1-T4 | verification-before-completion | **采用·预绑定** | 与 plan 既有仪器校准/逐字期望纪律同构；T1/T2 经 brief「## 注入」节摘录条款（≤20 行）；T3/T4 inline 主线程自持，组合行记录消费 |
| T2 | systematic-debugging（降级梯取证） | **采用·预绑定** | 交叉编译降级梯每级「先取证（报错尾部 30 行）再换档」与其根因优先条款同构；brief 指令化摘录 |
| T3 | systematic-debugging（故障路径） | **采用·预绑定** | 部署故障（relay 起不来/证书路径错/判定假失败）先取证根因再动配置；inline 自持 |
| T4 | systematic-debugging（A4 排查） | **采用·预绑定** | A4 排查序（QAD 日志→SG 协议→toml→重跑一次）已按其取证法固化进步骤 3；inline 自持 |
| T2 | tdd | **弃用** | 验证面是契约冒烟 + 运行时探针（--help/坏地址/实测），非红绿循环；windows-gnu 产物无宿主测试执行路径；路由表该条 keywords 为 U-M1-02 Go 期产物无字面命中 |
| T3 | alibabacloud-workbench-cli | **弃用**（留作 ssh 通道故障时备用指针） | 该组件面向「无公网 IP 的 ECS」；本机有公网 IP 且 ssh/scp 通道实测可用；采用需额外装件+凭据=增负 |
| T1-4 | dev-pc-ssh | **弃用** | 组件硬编码局域网 Windows 主机（192.168.5.24），与本任务 ecs-prod 主机不符 |

路由表领域词命中实况：routing.yaml（U-M1-02 Go 期产物）与本 plan 四任务领域词字面零命中；上表按能力交集判定。routing.yaml 陈旧性注记：引擎阶段 4 入口按 freshness 条款处理后消费（过期仅警告不阻塞）。

---

**Plan 总结行**：发现总数 = ritual 轮 1：25（双命中 3 组）+ 轮 2：17（双命中 4 组）+ 轮 3：15（双命中 1 组）+ 闸口两过 5+6 + 彩排困惑点 31——全部修复/补全落地 plan，无静默丢弃；分类分布 = Mechanical 绝大多数 + Taste 4（apt 降级梯/STUN 桥接/T2 commit/CI retry 口径，均按推荐修，收尾简报披露）；收敛轮次 = 3 轮锻打 + 2 过闸口（第二过残 1 P2 系第一过修复自引，已修，收口 Ruling 在审计）+ 彩排 1 次；技能消费裁定数 = 8 组（上表）；未决项 = NO UNRESOLVED。审计文件：`.caliber/review-logs/2026-09-23-u-m1-06-relay-stun-deploy-plan.md`。
