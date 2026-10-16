# AeroFold 服务端自部署指南

> 适用对象：拿到 `aerofold-server-v0.3.0` 交付包、要在自己的服务器上部署 AeroFold 服务端的工程师。
> 全程约 15 分钟。镜像已随包离线提供，**宿主机不需要访问 Docker Hub**。

## 0. 包内容

见 `MANIFEST.md` 包内容清单。你只需要关心三个文件：`README.md`（本文件）、`.env.example`（待填模板）、`iroh-relay.toml`（要替换其中域名）。

## 1. 前置条件

| 项 | 要求 |
|---|---|
| 宿主机 | 有公网 IP 的 x86_64 主机（Linux 或 Windows）；≥2C4G、磁盘 ≥10G |
| Docker | Engine ≥ 27 与 compose v2 插件（Windows = Docker Desktop 4.x + WSL2） |
| 端口放行 | **80/TCP、443/TCP**（HTTP/HTTPS，80 供证书签发必须放行）、**3478+3479/UDP**（STUN）、**7842/UDP**（QUIC）；云主机还需在厂商安全组同步放行 |
| 域名 | 一个域名，A 记录指向本机公网 IP（Let's Encrypt 证书自动签发的前提；裸 IP 无法签发证书） |

> 端口纪律：本栈所有内部服务（8080/5432/6379/9090/9094）都只绑 loopback，对公网只暴露上面四个端口——不要在防火墙上额外打开它们。

## 2. 五步安装

以下命令 Linux 直接跑；Windows 在 **Git Bash** 里跑（装 Git for Windows 即有），纯 PowerShell 的替代写法在 §4。

### 步骤 1 — 导入镜像

```bash
docker load -i images/aerofold-images-v0.3.0.tar.gz
docker images | grep -E "aerofold|postgres|redis|caddy|iroh"   # 应看到 6 个镜像
```

### 步骤 2 — 填写 .env

```bash
cp .env.example .env
```

编辑 `.env`，逐项填写（每个变量的生成命令在 `.env.example` 头注里，按你的平台复制执行）：

| 变量 | 填什么 |
|---|---|
| `POSTGRES_PASSWORD` | 随机 **hex** 串（`openssl rand -hex 24`——用 hex 避免 base64 的 `/ +=` 字符破坏 `DATABASE_URL` 解析）；**同时把 `DATABASE_URL` 的密码段改成同一个值**（两处不同 server 连不上库） |
| `ACME_DOMAIN` | 你的域名 |
| `AEROFOLD_PUBLIC_ORIGIN` | `https://<你的域名>` |
| `AEROFOLD_AUTH_PRIVKEY` | 随机 base64 串（**必填，留空拒启**） |
| `AEROFOLD_KEY_PEPPER` | 随机 base64 串（**必填，留空拒启**） |
| `M2RELAY_TICKET_KEY` | 随机 hex 串（不填则文件中继功能 503） |
| `M2RELAY_TOKEN` | 可选；不填 = 访客写保护门关闭 |
| `AEROFOLD_RELAY_REPORT_TOKEN` + `M2RELAY_REPORT_TOKEN` | 可选；两处填同一个值 = 计量上报带鉴权（建议） |

> ⚠ `.env` 含机密：不要提交仓库、不要随包转发。Windows 记事本保存请确认编码为 **UTF-8 无 BOM**。

### 步骤 3 — 域名落位（替换 iroh-relay.toml 中的域名）

配置文件里有一处示例域名 `203-0-113-10.sslip.io`，必须整体替换成你的域名（影响 4 个出现位置，两条路径）：

```bash
# Git Bash / Linux：
sed -i 's#203-0-113-10.sslip.io#你的域名#g' iroh-relay.toml

# Windows PowerShell：
(Get-Content .\iroh-relay.toml -Raw) -replace [regex]::Escape('203-0-113-10.sslip.io'),'你的域名' | Set-Content .\iroh-relay.toml
```

替换后核对：`grep -c 你的域名 iroh-relay.toml` 应输出 `4`，`grep -c sslip.io iroh-relay.toml` 应输出 `0`（PowerShell 用 `Select-String sslip.io` 应无输出）。

### 步骤 4 — 拉起全栈

```bash
docker compose --profile relay --profile m2relay up -d --wait
```

> ⚠ `--profile relay --profile m2relay` **不能省**：不带 profile 只起 4 个基础服务，没有 WS 中继数据面（`docker compose up -d` 会静默少启两个服务）。
> 数据库迁移内嵌在 server 容器里，首次启动自动执行，无需手工迁移。

### 步骤 5 — 冒烟验证

```bash
# ① 健康检查（应输出 200）
curl -s -o /dev/null -w '%{http_code}\n' --resolve <你的域名>:443:127.0.0.1 https://<你的域名>/api/v1/health

# ② 未鉴权访问（应输出 401 + {"error":"DEVICE_AUTH_FAILED",...} —— 这是正常防护，不是故障）
curl -s --resolve <你的域名>:443:127.0.0.1 https://<你的域名>/api/v1/history

# ③ 六服务状态（应全部 Up，server 带 (healthy)）
docker compose ps
```

四查通过即部署完成。Windows 上 `curl` 可用系统自带 `curl.exe`；若第 ① 步卡住，见 §7。

## 4. 部署后使用说明

### 4.1 客户端接入（每台设备一次）

桌面/移动客户端连到你的服务端，二选一：

- **方式 A（免重装）**：给已装客户端设环境变量 `AEROFOLD_SERVER_URL=https://<你的域名>`（Windows：系统环境变量；macOS：`launchctl setenv AEROFOLD_SERVER_URL ...` 后重启客户端）。
- **方式 B（推荐分发）**：向厂商索取把默认服务端地址编译为 `https://<你的域名>` 的定制安装包。

### 4.2 首次启动与设备注册

启动客户端 → 引导页「下一步」→「连接」完成设备注册。设备身份密钥在本机应用数据目录（Windows `%APPDATA%\com.aerofold.app\aerofold\`；macOS `~/Library/Application Support/com.aerofold.app/aerofold/`）；卸载重装若不清该目录，身份保留。

### 4.3 配对（两台设备建立信任）

发送方发起配对 → 对方确认后出现在彼此设备列表。配对凭设备公钥（注册时本机生成）；密钥轮换/撤销入口在设置页。

### 4.4 日常收发

- **发送端**：发送页拖入或选择文件（可多选）→ 选目标设备 → 开始；传输中显示进度/速度/预计剩余。
- **接收端**：建议常驻待命（设置页可开「开机自启」）；来件自动接收，落到接收目录（默认 `下载/AeroFold`，设置页可改）。
- **暂停/续传**：任一端可暂停，恢复时从断点继续；收件箱里未完成的传输以「继续」恢复。
- **历史**：过往收发在历史双屏可查。

### 4.5 链路体检（可选）

发送前可跑「链路体检」评估网络：快速档约 10 秒；深度档约 100 秒（双向满速 + 中继环回对照）。注意流量消耗（快速档至多数十 MB、深度档可达数百 MB，计量网络留意）。结果为空/降级是诚实报告，不是故障。

### 4.6 已知边界（诚实清单）

- 断点续传覆盖主动暂停场景；崩溃/断网中断的恢复入口暂未浮出（档与数据完好，可重发）。
- 传输失败时失败卡显示错误码——排查第一证据。
- 体检报告需要真实配对会话支撑；无关联会话时体检入口数据可能为空。

### 4.7 交付验收剧本（建议随包走一遍）

1. 两台设备装客户端并指向新服务端（§4.1），各自完成注册（§4.2）；
2. 配对（§4.3）；
3. 发送端传一个数 MB 文件 → 接收端核对内容一致；
4. 传输中途暂停 → 继续 → 确认续传生效；
5. 双端历史页均能看到本次传输记录。

## 5. Windows 宿主附注

1. **防火墙**：Windows Defender 防火墙新建入站规则放行 80/443/TCP、3478/3479/7842/UDP（云安全组另算）。
2. **Docker Desktop 重启缺口**：Docker Desktop 是按用户登录的桌面应用——机器重启后需有人登录且 Docker Desktop 自启，容器才会回来（`restart: unless-stopped` 只在引擎活着时生效）。无人值守服务器建议用 Linux 宿主。
3. **命令环境**：建议装 Git for Windows，在 Git Bash 跑本指南命令（自带 openssl/sed/curl）；PowerShell 替代写法：
   - 随机串生成见 `.env.example` 头注；
   - 域名替换见 §2 步骤 3；
   - 冒烟 `curl` 直接可用系统 `curl.exe`。
4. **.env 编码**：保存为 UTF-8 无 BOM（记事本默认可能存成 UTF-16，会导致 compose 解析失败；VS Code 右下角选 "UTF-8"）。

## 6. 版本升级

新版本交付包到来时（zip 内含新 tag 镜像与新版 compose.yaml）：

```bash
docker load -i images/<新镜像包>.tar.gz
# 用新包里的 compose.yaml 覆盖旧文件（image tag 已指向新版本）
docker compose --profile relay --profile m2relay up -d
docker compose ps   # 核对全部 Up
```

数据卷（`pgdata`、`caddy_data`）不随升级动，历史数据保留。回滚 = 换回旧 compose.yaml + `up -d`。

## 7. 故障排查

| 症状 | 含义与处置 |
|---|---|
| server 反复重启，日志有 `AUTH_PRIVKEY`/`KEY_PEPPER` 相关报错 | `.env` 两项机密没填或过短——这是**设计行为**（拒绝带默认机密启动），填上即可 |
| 冒烟 ① 返回 000 或卡住 | Caddy 证书还没签好（首启需几秒到几十秒）；确认 80/TCP 对公网放行、域名 A 记录已生效，再等 1 分钟重试；`docker compose logs caddy` 看签发日志 |
| iroh-relay 反复重启，日志报证书文件不存在 | **首启竞态**：Caddy 尚未完成首次签发，iroh-relay 找不到证书。等 caddy 日志出现 `certificate obtained` 后 `docker compose restart iroh-relay` |
| 冒烟 ① 返回 404 | 路由没挂上——确认用的是包内 `compose.yaml`（Caddyfile bind mount 依赖同目录文件） |
| server unhealthy，日志报数据库连接失败 | `DATABASE_URL` 密码段与 `POSTGRES_PASSWORD` 不一致（§2 步骤 2 表格第一行） |
| 只起了 4 个服务 | 忘了 `--profile relay --profile m2relay`（§2 步骤 4 警告框） |

## 8. 安全注记

- 全部机密只经 `.env` 注入，不写入任何镜像或配置文件。
- 内部端口只绑 loopback；公网仅 80/443/TCP + 3478/3479/7842/UDP。
- 设备鉴权基于 ed25519 注册身份（`AEROFOLD_AUTH_PRIVKEY` 为根密钥，**丢失只能重置全部设备**，请离线备份）。
- `AEROFOLD_RELAY_REPORT_TOKEN` / `M2RELAY_REPORT_TOKEN` 建议填上（计量上报端点鉴权）。
