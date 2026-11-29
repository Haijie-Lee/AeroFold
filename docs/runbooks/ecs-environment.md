# ECS 网络环境与软件助手手册

> ⚠️ **公开版占位符**：本文件中的实例公网 IP / instance-id / Tailscale 地址 / SSH 私钥名，均已在公开化时替换为占位符（裁定与理由见 [../adr/ADR-0010-public-release-and-secret-sanitization.md](../adr/ADR-0010-public-release-and-secret-sanitization.md)）。**占位符不可路由**——按本文件操作前，先按本地运维手册（`.caliber/exec/2026-11-29-public-repo-publish/mapping.md`，不入 git）把占位符还原为真实值。

适用：AeroFold 两台阿里云 ECS（cn-beijing）的日常运维——网络诊断入口、云助手/workbench、镜像源矩阵、mihomo 兜底代理。
建立：2026-09-23（U-M1-06 期间实战复盘）。中继部署面操作见 [relay-operations.md](relay-operations.md)；部署操作陷阱见 [../learnings/2026-09-22-ecs-deploy-chain-pitfalls.md](../learnings/2026-09-22-ecs-deploy-chain-pitfalls.md)。

## 实例清单

| | 主实例（部署面） | 副实例（他项目） |
|---|---|---|
| instance-id | `i-0INSTANCE00000000001` | `i-0INSTANCE00000000002` |
| 公网 IP | `203.0.113.10` | `203.0.113.20` |
| 尾网 IP（tailscale） | `100.64.0.11` | `100.64.0.12` |
| 规格/系统 | ecs.c9i.2xlarge，Ubuntu 22.04.5 | ecs.u2i-c1m2.xlarge，Ubuntu 22.04.5 |
| 在跑 | AeroFold 全栈（`/opt/aerofold/server`）+ fb-* 流水线 | fb-*/langchain、authentik、mosquitto |
| SSH | `ssh ecs-prod`（~/.ssh/config 别名） | `ssh -i ~/.ssh/id_ed25519_deploy root@203.0.113.20` |

两台均装 Tailscale（同一尾网）与云助手 Agent。

## 网络环境真相（2026-09-23 基线）

| 渠道 | 直连状况 | 实际走法 |
|---|---|---|
| apt | 公网源可达 | **内网源** `mirrors.cloud.aliyuncs.com`（免流量费，依赖 100.64/10 通畅） |
| Docker Hub | registry/auth 全断 | daemon `registry-mirrors`：daocloud / 1ms / xuanyuan（`/etc/docker/daemon.json`） |
| Go modules | proxy.golang.org 断 | `GOPROXY_BUILD=https://goproxy.cn,direct`（`server/.env` 已配） |
| Rust crates | static.crates.io 403 | rsproxy.cn（`RUSTUP_DIST_SERVER` + cargo config replace-with） |
| GitHub | 时通时断，clone 大仓库不可靠 | mihomo 代理兜底（下节） |
| pypi | 可达但慢 | 需要时用 tuna/aliyun 镜像 |

**规则：新装任何依赖先查此表选镜像源，不裸连。**

## tailscale × 阿里云 100.64.0.0/10 冲突（已修复，复发时按此处理）

两台均曾长期"带病运行"：云助手报 `CloudAssistantNotRunning`、IMDS 超时、内网 apt 源连不通。根因：tailscale 的防欺骗 nft 规则会丢弃所有**源地址**在 100.64.0.0/10 的入包，而阿里云内网服务（IMDS `100.100.100.200`、云助手网关、内网 DNS/OSS/apt 源）的回包源地址全部落在该段（tailscale 尾网地址也在此段，两者天然冲突）。主/副实例累计分别被吞 48 万 / 16.4 万包。

**症状簇**（满足多条即怀疑本冲突）：
- `workbench exec` 报 `IncorrectStatus.CloudAssistantNotRunning`（Agent 实际在跑）
- `curl http://100.100.100.200/latest/meta-data/region-id` 超时
- `mirrors.cloud.aliyuncs.com` 连不通，但公网源正常
- `nft list ruleset | grep 100.64` 有 `saddr 100.64.0.0/10 ... drop` 且 counter 巨大

**修复**（保留各自 tailscale 配置，只关 netfilter 误杀层；WireGuard 隧道与 ACL 不受影响）：

```bash
# 主实例（prefs：accept-routes 开）
tailscale up --accept-routes --netfilter-mode=off
# 副实例（prefs：accept-dns=false + accept-routes）
tailscale up --accept-dns=false --accept-routes --netfilter-mode=off
```

注意：`tailscale up` 要求列出**全部**非默认 flag（先 `tailscale debug prefs` 查 RouteAll/CorpDNS），漏列会被拒绝；不要用 `--reset`（会清掉其它配置）。

**验证**：上 grep 归零 → IMDS 返回 region → `systemctl restart aliyun` 后等 ~1 分钟心跳 → `workbench exec` 通。

## 云助手与 workbench

- Agent 版本 `2.2.4.1097`（2026-09-23 时为最新；`cat /usr/local/share/aliyun-assist/version`），服务名 `aliyun`。
- **workbench CLI**（本机已配 AK profile）：`workbench exec -i <instance-id> -c "<cmd>"`、`upload/download`。依赖云助手心跳通道——报 CloudAssistantNotRunning 先查上节冲突，别急着重装。
- 升级坑：官方文档 install.sh 的 URL 已 403（`aliyun-client-assist.oss-*-aliyuncs.com/install.sh` 全失效）；可靠路径 = 本机下载 deb 后 scp 安装：
  `https://aliyun-client-assist-cn-beijing.oss-cn-beijing.aliyuncs.com/linux/aliyun_assist_latest.deb`（~45MB）→ `dpkg -i`。

## mihomo 兜底代理（两台已装，v1.19.31）

定位：**按需 opt-in**，只监听 `127.0.0.1:7890`（HTTP+SOCKS 混合），不接管系统流量、不开 TUN。控制 API `127.0.0.1:9097`（**9090 被 iroh-relay metrics 占用，勿改回**）。

```bash
# 用法：单条命令挂代理，用完即走
https_proxy=http://127.0.0.1:7890 git clone https://github.com/xxx/yyy.git
curl -x http://127.0.0.1:7890 https://www.google.com

# 运维
systemctl status mihomo                 # 开机自启（enabled）
systemctl disable --now mihomo          # 停用
curl -s -H "Authorization: Bearer $(grep ^secret: /etc/mihomo/config.yaml | awk '{print $2}' | tr -d '\"')" http://127.0.0.1:9097/proxies
```

布局：二进制 `/usr/bin/mihomo`（deb 安装）；配置 `/etc/mihomo/config.yaml`（600）；geo 数据 `/etc/mihomo/{geoip.metadb,geosite.dat}`（源：`MetaCubeX/meta-rules-dat` release `latest`）；订阅为 provider（每日自动更新）+ 预置副本 `/etc/mihomo/providers/socloud.yaml` 兜底（订阅 URL 含 token，只存在于此文件，不入 docs）。使用说明同机：`/etc/mihomo/README-usage.txt`。

**复刻到新机**（本机 `/tmp/mihomo-pkg/` 有全套现成文件：deb + config + geo + 订阅种子 + README）：
1. 前置：先确认 7890/9097 端口空闲、tailscale 冲突已修（geo 数据和订阅 fetch 都依赖外网/内网通畅）。
2. scp 全套 → `dpkg -i mihomo.deb` → 覆盖 `/etc/mihomo/` 各件 → `systemctl enable --now mihomo`。
3. 验证：`curl -x http://127.0.0.1:7890 https://www.google.com/generate_204` 应 204；`curl` 直连 baidu 确认未受影响。

**配置红线**：rules 首条必须是 `IP-CIDR,100.64.0.0/10,DIRECT,no-resolve`（阿里云内网绝不能进代理），私有段同理；`GEOSITE,cn` + `GEOIP,CN` 直连；`MATCH,PROXY` 收尾。

## 相关文档

- 中继部署与证书续期：[relay-operations.md](relay-operations.md)
- ECS 部署操作陷阱（rsync/MSYS grep/heredoc 截断）：[../learnings/2026-09-22-ecs-deploy-chain-pitfalls.md](../learnings/2026-09-22-ecs-deploy-chain-pitfalls.md)
