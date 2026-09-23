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

## 安全组

入方向三条规则（源 0.0.0.0/0）：

| 规则 | 用途 |
|---|---|
| 80/TCP | Let's Encrypt HTTP-01 验证（Caddy ACME） |
| 443/TCP | HTTPS/WSS 中继流量（Caddy 终止 TLS） |
| 7842/UDP | QUIC 地址发现直连（iroh-relay，绕过 Caddy） |
