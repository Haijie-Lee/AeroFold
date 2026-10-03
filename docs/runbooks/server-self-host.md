# server-self-host — 从零自建服务器 + 换绑自有域名

> 何时读：你要把客户端指向自己的服务器（本文=唯一入门）。本仓生产 ECS 已有 /opt/aerofold 的**增量重部署**走 docs/runbooks/server-deploy.md，勿混。
> 事实出处：server/compose.yaml、server/Caddyfile、server/iroh-relay.toml 实文（2026-10-03 实读）；部署行为漂移先核这三件。

## 0. 部署形态一分钟版

docker compose 单机六服务（compose.yaml 实文）：

| 服务 | 来源 | 对外端口 | 职责 |
|---|---|---|---|
| server | 本地构建（Dockerfile） | 仅 loopback:8080；3478+3479/udp（STUN） | REST/WS 控制面 + STUN |
| postgres | postgres:16-alpine | 仅 loopback:5432 | 状态库 |
| redis | redis:7-alpine | 仅 loopback:6379 | 在线状态 |
| caddy | caddy:2-alpine | 80/TCP + 443/TCP | TLS 终结 + 反代 |
| iroh-relay | n0computer/iroh-relay:v1.2.0 | 7842/udp | QUIC 地址发现/中继 |
| m2relay | 本地构建（Dockerfile.m2relay） | 经 Caddy /m2relay* | WS 中继数据面 |

卷：caddy_data（证书）、caddy_config、pgdata。

⚠️ **profile 陷阱**：iroh-relay 与 m2relay 带 compose profile（`relay` / `m2relay`）。只敲 `docker compose up -d` 会得到**没有数据面中继的残废拓扑**——启动必须显式 `--profile relay --profile m2relay`（或 COMPOSE_PROFILES 环境变量等效）。

## 1. 准备清单

- 有公网 IP 的主机；docker 与 compose 插件。
- 一个域名，A 记录指向主机 IP。证书走 Caddy ACME HTTP-01（须放行 80/TCP）。sslip.io 这类公共 DNS 域名有 Let's Encrypt 限额且国内裸路径不稳——长期用自有域名（背景：docs/known-issues.md KI-017 / KI-039 行）。
- 安全组/防火墙放行：80/TCP、443/TCP、3478+3479/UDP（STUN）、7842/UDP（QUIC relay）。

## 2. .env 必备清单

复制 server/.env.example 为 .env 后逐项填：

| 变量 | 形态 / 生成法 | 出处 |
|---|---|---|
| POSTGRES_PASSWORD | 自定强口令（替换 dev 默认值） | compose.yaml postgres 段 |
| ACME_DOMAIN | 你的域名（Caddy ACME 与站点路由共用） | Caddyfile 头注 |
| AEROFOLD_AUTH_PRIVKEY | `openssl rand -base64 32`（base64std 32B ed25519 seed） | compose.yaml server 段注 |
| AEROFOLD_KEY_PEPPER | ≥32 字节随机串（同法生成即可） | compose.yaml server 段注 |
| AEROFOLD_PUBLIC_ORIGIN | `https://你的域名`（scheme+host 形态，可含端口；组装规则见 relayoffer AssembleURLs） | server/internal/relayoffer/service.go |
| M2RELAY_TICKET_KEY | 随机串；server 与 m2relay 同源同值。空 = relay-offer 503 + accept 推送跳过 | compose.yaml 两行注 |
| M2RELAY_TOKEN | 随机串（E4 访客写保护门 token；空 = E4 关，不设也能跑） | cmd/m2relay/main.go |
| AEROFOLD_RELAY_REPORT_TOKEN ↔ M2RELAY_REPORT_TOKEN | 两个变量各被一服务读取、**值必须相同**；不设 = 计量上报端点无鉴权（功能可用，生产建议设） | compose.dev.yaml / router.go |

生产形态 override：复制 server/compose.override.yaml.example 为 compose.override.yaml（秘密只经 .env 供值；模板逐行说明在其文件头注）。

## 3. 从零部署

1. 把 server/ 目录弄上主机：git clone 本仓，或 tar 复制 server/ 到 /opt/aerofold/server。
2. 按 §2 落 .env 与 compose.override.yaml。
3. 拉起：`docker compose -f compose.yaml --profile relay --profile m2relay up -d --wait`。数据库迁移内嵌随 server 启动自动应用，无需手工迁移。
4. 冒烟三查（主机本机执行；SNI 纪律与 schannel 陷阱见 server-deploy.md 陷阱档案）：
   - `curl -s -o /dev/null -w '%{http_code}' --resolve <你的域名>:443:127.0.0.1 https://<你的域名>/api/v1/health` → 200
   - 同形访问 `https://<你的域名>/api/v1/history` 未鉴权 → 401 JSON（404 = 路由没上，查 caddy/compose 状态）
   - `docker compose ps` → 六服务 Up（server 系 healthy）
5. 客户端换绑（二选一）：
   - **装好的客户端**：设环境变量 `AEROFOLD_SERVER_URL=https://你的域名`（Windows 系统环境变量 / macOS `launchctl setenv`）——细节唯一真源 = bundle-ops.md §5，本文不复制。
   - **从源码构建**：改 client/src-tauri/src/commands.rs 的 TAURI_DEFAULT_SERVER 常量后按 dev-build-debug.md 重新打包（分发给他人的包建议走这条，省得每台设 env）。

## 4. 换绑自有域名（已部署实例换域名）

1. DNS：新域名 A 记录指向同一 IP；安全组端口不变。
2. .env 改 `ACME_DOMAIN=新域名` 与 `AEROFOLD_PUBLIC_ORIGIN=https://新域名`。
3. 重建 caddy 触发新证书：`docker compose up -d --force-recreate caddy`（改挂载配置必须 force-recreate——bind-mount 换 inode 陷阱，见 server-deploy.md 部署坑位行）。
4. **iroh-relay 证书路径陷阱（换域名必踩）**：server/iroh-relay.toml 的 manual_cert_path / manual_key_path 把证书目录名**逐字写死旧域名**（`/certs/caddy/certificates/acme-v02.api.letsencrypt.org-directory/<旧域名>/<旧域名>.crt|.key`），新证书签发后目录名跟着变，这两行必须同步改。查实法：`docker compose exec caddy ls /data/caddy/certificates/acme-v02.api.letsencrypt.org-directory/` 确认新目录名 → 逐字替换两路径 → `docker compose --profile relay up -d --force-recreate iroh-relay`。
5. 客户端侧同步（§3 第 5 步二选一）。

## 5. 排障指针

- 重部署漂移/回滚、SNI 与 schannel 陷阱、代理污染三件套：docs/runbooks/server-deploy.md 陷阱档案。
- 中继面运维（限速/熔断/指标）：docs/runbooks/relay-operations.md。
- 主机环境特例（tailscale 冲突/云助手/代理兜底）：docs/runbooks/ecs-environment.md。
