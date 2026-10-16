# 服务端交付打包链四坑 + Caddy 内签布局实证（2026-10-16 交付批）

- 事件：2026-10-16 服务端交付包 v0.3.0 打包批（MS，commit 6bcca2f/724fcba；台账 .caliber/exec/2026-10-16-server-delivery-package/progress.md）。全部为当日实机实证，非推演。
- 适用：升版交付打包（v0.4.0+）；国内/离线客户的 docker 交付件验证；写含 DATABASE_URL 的模板；客户内网/无域名部署排 iroh-relay 证书错。

## 坑 1 — dev-pc（Docker Desktop @ Windows，SSH 会话）无法拉 Docker Hub

三层事实（当日探针）：①Hub 网络层完全不通（auth.docker.io / registry-1.docker.io 双 000 超时 15s）；②`credsStore: desktop` 凭据助手在 SSH 非交互会话必挂（`A specified logon session does not exist`）；③`--config` 指空目录绕不过（未深究——①已定死路径）。**推论与处置**：任何"在 dev-pc 上 docker build/pull 需要外网镜像"的方案直接排除；带镜像的验证一律走"别处 save → 本机 load"。

## 坑 2 — Docker Engine 29.x（containerd 存储）的 save/load 格式

ECS docker 29.8.1：`docker save` 产 **OCI layout**（`index.json` + blobs，无 docker-archive 的 `manifest.json`）。两个校验要点：①`org.opencontainers.image.ref.name` 注记**只含 tag 无仓库名**（两个不同 repo 的同名 tag 在 index 里无法区分）；②全名在 `io.containerd.image.name` 注记（如 `docker.io/aerofold/server:v0.3.0`）——**校验六镜像入包必须数这条**。`docker load` 在 29.6.1 实测按该注记全名还原成功。归档 gzip 后 docker load 可直接吃。

## 坑 3 — base64 机密嵌 DATABASE_URL 会炸

`postgres://user:<password>@host...` 的密码段不 urlencode 时，base64 字母表（含 `/`）会破坏 URL 解析（32B base64 出现 `/` 概率约 50%+）。**模板纪律：进 DSN 的密码一律推荐 hex**（交付 `.env.example`/README 已按此写）；base64 仅用于非 URL 通道（AUTH_PRIVKEY/KEY_PEPPER）。

## 坑 4 — `gzip -f` 无文件操作数 = 读 stdin

plan 里写 `docker save ... -o x.tar && gzip -f` 会在 x.tar 生成后把 `gzip -f` 当无操作数调用——要么阻塞读 stdin 要么静默不产 .tar.gz（plan-reviewer 抓出，未执行到）。命令面写文件操作类工具一律带显式操作数。

## 实测事实 — Caddy 内签证书布局（无域名/冒烟场景）

`ACME_DOMAIN=localhost`（Caddy internal TLS）时证书落 `/data/caddy/certificates/local/<name>/<name>.crt|.key`（当日 exec caddy ls 实证）。iroh-relay 的 `manual_cert_path/manual_key_path` 在自签场景须按此布局改，与 self-host runbook §4 的 LE 布局（`acme-v02.api.letsencrypt.org-directory/<域名>/`）互为两态。附带：iroh-relay 首启竞态（Caddy 首签前证书文件不存在 → relay 重启环）处置 = 等 `certificate obtained` 后 restart（交付 README §6 已收）。

## 流程沉淀 — 离线交付验证链（升版直接复用）

ECS 以显式 tag 构建（`--build-arg VERSION=vX-<sha>`，不触生产 `server-server:latest` 与容器）→ save 六镜像全量（国内客户拉不动 Hub，全量入包是必需非便利）→ gzip + 双端 sha256 硬门 → 无-Hub 测试机 `docker load` → 整栈 `compose --profile relay --profile m2relay up -d --wait` 冒烟（health 版本戳断言 / history 401 / m2relay healthz / **UDP 端口 netstat 绑定探针**——容器 Up 不证明宿主口真通，relay-integration-false-greens 的应用）。冒烟用 `ACME_DOMAIN=localhost` + 内签布局替换即可全栈起，无需真域名。

## 遗留挂钩

- 交付三件（Caddyfile/iroh-relay.toml/compose.override.yaml.example）为 base 快照，升版打包须重新同步（MANIFEST 已注）。
- ECS 生产容器仍跑 81bc21c 构建（源已同步 02d5326），下次 server/** merge 走 runbook 对齐。
