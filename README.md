# AeroFold

大文件直传工具：P2P 优先、中继兜底、服务端零存储。两端安装、配对后即可互传文件；文件字节端到端加密，服务器只做信令、打洞协调与中继转发，不落盘文件内容。

## 特性

- **P2P 优先**：同局域网或公网可达时走两端直连（QUIC 打洞），不经服务器中转。
- **中继兜底**：直连不可达时自动降级 WS 中继，慢但可靠；传输中仍会周期性重探直连并无损切回。
- **服务端零存储**：服务器只维护设备身份、配对关系与会合状态，文件内容不过服务器磁盘。
- **断点续传**：主动暂停的传输可从断点继续；崩溃/断网场景的边界见使用手册「已知边界」节。
- **双端桌面 GUI**：Windows / macOS；接收端可常驻待命、开机自启。

## 快速上手

1. **安装**：Windows 运行 setup.exe；macOS 打开 dmg 拖入 Applications（未签名，首次打开需右键→打开）。细节与故障 → [docs/runbooks/bundle-ops.md](docs/runbooks/bundle-ops.md)。
2. **注册**：启动后按引导「连接」注册设备；身份密钥只存本机，卸载不清数据则重装保留。
3. **收发**：发送端选文件发给已配对设备；接收端常驻待命即自动接收，文件落接收目录（默认 `下载/AeroFold`，即 `%USERPROFILE%/Downloads/AeroFold`）。操作流与设置项 → [docs/runbooks/usage.md](docs/runbooks/usage.md)。
4. **换自己的服务器**：客户端默认指向内置服务器（常量见 client/src-tauri/src/commands.rs）；部署自己的服务端 + 客户端换绑 → [docs/runbooks/server-self-host.md](docs/runbooks/server-self-host.md)。

## 主题导航

| 主题 | 入口 |
|---|---|
| 使用方法（收发/续传/体检/设置/已知边界） | [docs/runbooks/usage.md](docs/runbooks/usage.md) |
| 自托管：从零部署 + 换绑自有域名 | [docs/runbooks/server-self-host.md](docs/runbooks/server-self-host.md) |
| 服务器重部署（本仓生产环境增量更新） | [docs/runbooks/server-deploy.md](docs/runbooks/server-deploy.md) |
| 编译 / 运行 / 调试 | [docs/runbooks/dev-build-debug.md](docs/runbooks/dev-build-debug.md) |
| 发布前全链复验 | [docs/runbooks/final-verify.md](docs/runbooks/final-verify.md) |
| 安装包制作与产物指纹 | [docs/runbooks/bundle-ops.md](docs/runbooks/bundle-ops.md) |

## 仓库结构

| 路径 | 内容 |
|---|---|
| `client/` | Tauri 2 桌面端：React 前端 + Rust 壳 |
| `server/` | Go 服务端：REST/WS 控制面 + STUN + 会合票据；docker compose 单机拓扑 |
| `crates/` | Rust 传输引擎 workspace：发送/接收/协议/中继/打洞/链路体检 |
| `acceptance/` | AC 验收基座：注册表 + 探针 + runner |
| `tools/` | 开发期工具脚本（登记清单 → docs/runbooks/tool-assets.md） |
| `docs/` | 文档体系（治理宪法 → docs/README.md） |
| `.campaign/` | 程序编排状态层（本地，不入 git） |

## 文档地图

- 使用：`docs/runbooks/usage.md`；安装/升级/卸载/配置注入：`docs/runbooks/bundle-ops.md`
- 部署：`docs/runbooks/server-self-host.md`（从零/换绑）、`docs/runbooks/server-deploy.md`（重部署）、`docs/runbooks/relay-operations.md`（中继运维）、`docs/runbooks/ecs-environment.md`（ECS 环境特例）
- 开发：`docs/runbooks/dev-build-debug.md`（日常循环）、`docs/runbooks/final-verify.md`（复验六步）、`docs/runbooks/dual-instance.md`（同机双实例）、`docs/runbooks/tool-assets.md`（工具面）、`docs/runbooks/e2e-three-network-matrix.md`（三网 e2e）
- 架构真相单页：`docs/architecture/`（p2p-direct-path / relay-limits / wire-contract-transfer / wire-contract-relay / tls-pq）
- 决策与复盘：`docs/adr/`、`docs/learnings/`（INDEX 检索）；排期与已知问题：`docs/TODO.md`、`docs/known-issues.md`

## 公开版说明

- 本仓库自 2026-11-29 起以 **MIT 许可**公开（见 [LICENSE](LICENSE)）。发布前已对**全部历史提交**做基础设施标识清洗：一切可定位到具体机器的标识（公网 IP、云实例 ID、内网地址、SSH 私钥名）已替换为占位符（RFC 5737 文档保留段等）。**占位符不可路由**——运维类文档中的地址需按本地运维手册还原后再执行。
- 客户端内置默认服务器基址（`TAURI_DEFAULT_SERVER`）同为占位符；自建部署请按 [docs/runbooks/server-self-host.md](docs/runbooks/server-self-host.md) 换绑，或以 `AEROFOLD_SERVER_URL` 环境变量 / 应用内设置覆盖。
- `server/cmd/server/main.go` 的 `devDefaultAuthPrivkey` / `devDefaultKeyPepper` 是**仅限本地开发**的默认值：服务端 `secretGuard()` 命中即拒绝启动（除非显式设 `AEROFOLD_ALLOW_INSECURE_DEFAULTS=1`），生产部署必须自带 `.env` 机密。

## 编辑约定

- 本文件只写不易变内容：定位、入口、稳定路径。易变事实（数值/进度/发布态）一律只给指针，唯一真源在对应 runbook 或 docs/TODO.md。
- 新文档按治理宪法归位：分类与命名见 `docs/README.md` §2/§3；不另起目录。

---

> 开源项目（MIT）。安装包尚未签名/未公证，自行分发前请评估安装绕行（→ bundle-ops.md）。
