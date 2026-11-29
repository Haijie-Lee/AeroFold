# server-deploy — 生产服务器重部署 runbook

> ⚠️ **公开版占位符**：下文与本 runbook 内的一切实例地址均为占位符（公开化清洗，见 [../adr/ADR-0010-public-release-and-secret-sanitization.md](../adr/ADR-0010-public-release-and-secret-sanitization.md)）。**占位符不可路由**；`ssh` 别名 `ecs-prod` 须在本地 `~/.ssh/config` 存在且指向真实主机，地址按本地运维手册（`.caliber/exec/2026-11-29-public-repo-publish/mapping.md`，不入 git）还原。
> **何时跑**：server/** 任何 merge 到 main 之后（本 runbook 立项原因 = 2026-09-29 history 端点合入后未重部署，生产 404 漂移一整天，见 docs/TODO.md 2026-09-29 行）。
> **生产形态**：阿里云北京 ECS `203.0.113.10`（ssh 别名 `ecs-prod`，root，~/.ssh/config 已配）；部署根 `/opt/aerofold`——**文件拷贝式部署，不是 git 仓**；容器栈 = docker compose（项目名 server， working_dir `/opt/aerofold/server`）。
> 实证：2026-09-29 history 端点部署即用本 runbook 步骤原样跑通。
> SEC-03 起 base compose 不带机密默认：本地冒烟 = `docker compose -f compose.yaml -f compose.dev.yaml up -d --wait`；ECS 部署流不变（.env 供值，核实实录 2026-10-02）。

## 0. 前置（10 秒）

```bash
ssh -o BatchMode=yes ecs-prod 'echo OK'        # 通道通
git -C F:/workspaces/AeroFold log --oneline -1   # 本地 main = 目标 commit（server 面无未推提交）
```

## 1. 同步源面（tar 管道，显式路径清单）

```bash
cd F:/workspaces/AeroFold/server && tar -cf - \
  cmd internal go.mod go.sum Caddyfile Dockerfile Dockerfile.m2relay compose.yaml iroh-relay.toml \
  | ssh -o BatchMode=yes ecs-prod 'tar -C /opt/aerofold/server -xf - && echo SYNC_OK'
```

**红线**：清单是白名单——ECS 上的 `compose.override.yaml`（生产秘密/端口环境，本地没有此文件）**永不同步**；`server-new/`、`wsprobe`、`AGENTS.md` 等 ECS 本地杂物不碰。本地 `*.exe` 构建产物（m2relay.exe/wsprobe.exe）不入清单。

## 2. 落部署标记（staleness 可检测面）

```bash
ssh ecs-prod 'git -C /dev/null 2>/dev/null; echo "deployed-from: $( date -u +%FT%TZ ) commit-见本地" > /opt/aerofold/server/.deployed-from'
```
本地同时记一笔：`git log --oneline -1` 的 sha 写进会话 ledger/evidence。查漂移 = 对比 `.deployed-from` 时间与 main 最后一次 server/** merge 时间。

## 3. 重建 + 重启（只动 server 服务）

```bash
ssh ecs-prod 'cd /opt/aerofold/server && docker compose build server 2>&1 | tail -3 && docker compose up -d server 2>&1 | tail -2'
```

m2relay / iroh-relay 容器仅在对应代码变更时才 rebuild（Dockerfile.m2relay / iroh-relay.toml 面）；postgres/redis/caddy 永不动。

## 4. 冒烟验证（三查）

```bash
ssh ecs-prod 'docker ps --format "{{.Names}} {{.Status}}" | grep server-server'   # ① Up (healthy)
ssh ecs-prod '/usr/bin/curl -s -o /dev/null -w "%{http_code}\n" --max-time 8 -k \
  --resolve 203-0-113-10.sslip.io:443:127.0.0.1 https://203-0-113-10.sslip.io/api/v1/health'   # ② 200
ssh ecs-prod '/usr/bin/curl -s --max-time 8 -k \
  --resolve 203-0-113-10.sslip.io:443:127.0.0.1 https://203-0-113-10.sslip.io/api/v1/history | head -c 120'   # ③ 401 JSON
```

③ 未鉴权应返回 `{"error":"DEVICE_AUTH_FAILED",...}`——**404 = 路由没上**（生产还在旧构建，重查步骤 1 同步面）；401 = 新路由已挂。

## 部署顺序注记（PC-02 起，2026-10-04）

> 触发面：PC-02 链路体检批引入客户端↔服务端配对面（candidates 可选 `probe_port` 字段、`POST /checkup/relay-offer` 端点、`0007_checkup_relay_offers` 迁移——迁移经 embed FS 随 server 启动应用，重部署即生效）。KI-040 前科（客户端先行演进、生产旧 server 契约漂移→补报不闭环）同型风险，顺序纪律成文。

- **推荐序**：server merge → 本 runbook 重部署（probe_port 字段+checkup/relay-offer 端点+0007 迁移生效）→ **双端（发送+接收壳）随后升 0.3.0**。
- **旧 server 配伍（新 0.3.0 客户端 ↔ 未升级 server）=诚实降级不炸**：probe_port 未公告 → 该候选无探针口，Layer B 归因「未公告」不发包；`POST /checkup/relay-offer` 404 → 取票失败不整体失败，中继对照腿缺席（报告如实标注对照腿缺席，relay_loop=None→Degraded），直连两腿照常出数。反向（旧客户端↔新 server）零影响：probe_port 缺席=现行为（omitempty 兼容）。

## 陷阱档案（2026-09-29 实证）

- **SNI 路由**：ECS 本机 curl 必须带 `--resolve <域名>:443:127.0.0.1`——直连 `https://127.0.0.1/` 的 SNI 是 127.0.0.1，Caddy 无此站点路由，连接直接关闭（health 恒 000 假象）。
- **schannel curl 误报**：Windows 侧 `curl.exe`（schannel 栈）对本服务器 TLS 握手被reset（0.08s 失败），但 openssl/rustls 同 IP 同 SNI 全通——**验证一律用 openssl s_client 或 ECS 本机 curl**，别被 schannel 假阴性带偏归因（本轮曾误判「服务器病了」）。
- **客户端代理污染**：本机 shell 的 `http_proxy/https_proxy/all_proxy`（ZCode 注入）会改写一切 curl/openssl 的走向——验证前 `env -u http_proxy -u https_proxy -u HTTP_PROXY -u HTTPS_PROXY -u ALL_PROXY -u all_proxy` 剥净或 `--noproxy "*"`。
- **MacMini 系统 curl = 已知坏对照**：LibreSSL 栈对本服务器恒失败（历史实证），不作连通性判据；真连通性用目标栈本身（e2e 二进制的 rest probe）验。
