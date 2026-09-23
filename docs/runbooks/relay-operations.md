# iroh-relay 运维手册（U-M1-06）

中继部署面：`server/compose.yaml` 的 `iroh-relay` 服务（profile `relay`）+ Caddy 443 反代。
配置键名对照 iroh-relay 1.2.0 源码；证书路径布局以签发后 `docker exec` 实测为准。

## 部署

前置：ECS 上 `server/.env` 设 `ACME_DOMAIN=203-0-113-10.sslip.io`（公网 IP `203.0.113.10` 的 sslip.io 形态）；安全组已放行下节三条规则。

```bash
cd server
docker compose --profile relay up -d
```

说明：`--profile relay` 只追加 iroh-relay，不影响既有的 server/postgres/redis/caddy；Caddy 先起（`service_started`）再起 relay，relay 从 caddy_data 卷只读读 Manual 证书（QUIC 7842/UDP 用）；443 明文中继路径由 Caddy 终止 TLS 后反代 `iroh-relay:8080`（内部 8080 不发布宿主）。

出网受限操作（GitHub 克隆、镜像直拉等）可走本机 mihomo 代理：`https_proxy=http://127.0.0.1:7890`（2026-09-23 装设；镜像常规拉取走 compose 内配置的镜像加速器即可）。

## 证书续期

Let's Encrypt 证书 ~60 天续期，由 Caddy 自动完成；iroh-relay 不热重载证书，续期后需重启：

```bash
docker compose --profile relay restart iroh-relay
```

## 关闭（FR-8.11）

中继为可关闭面（FR-8.11）：

```bash
docker compose --profile relay stop iroh-relay
```

恢复：

```bash
docker compose --profile relay start iroh-relay
```

## 回滚（U-M1-06 部署整体撤销）

前提：部署时备份在 `/opt/aerofold/backup-u06/`（Caddyfile/compose.yaml/.env.example 三件原文件）。ECS 上执行：

```bash
cd /opt/aerofold/server
docker compose --profile relay stop iroh-relay        # ① 先停中继（停止成功才继续）
cp -a /opt/aerofold/backup-u06/{compose.yaml,Caddyfile,.env.example} ./   # ② 三文件回拷
sed -i '/^ACME_DOMAIN=/d' .env                        # ③ 移除域名变量
docker compose up -d caddy                            # ④ 重建 caddy（env 在容器创建时固定，必须 up 而非 restart）
rm -f iroh-relay.toml                                 # ⑤ 移除中继配置
docker ps --filter name=iroh-relay --format '{{.Names}}'   # ⑥ 验证：应无输出（无 relay 容器）
curl -sk -m 6 -o /dev/null -w '%{http_code}' https://203-0-113-10.sslip.io/healthz  # ⑥ 验证：应非 200（无 -k 直连形态 = TLS 握手失败 000：回滚后证书回落 localhost 内部证书，与 sslip.io SNI 不匹配；-k 形态亦不应见 200）
```

⑦ 仓库侧：本回滚如伴随文件改动（含本手册），按仓库惯例 commit。回滚后证书卷 caddy_data 保留（含已签发证书）；如需彻底清除，另删卷（注意勿动其他面数据）。

## 安全组

入方向三条规则（源 0.0.0.0/0）：

| 规则 | 用途 |
|---|---|
| 80/TCP | Let's Encrypt HTTP-01 验证（Caddy ACME） |
| 443/TCP | HTTPS/WSS 中继流量（Caddy 终止 TLS） |
| 7842/UDP | QUIC 地址发现直连（iroh-relay，绕过 Caddy） |
