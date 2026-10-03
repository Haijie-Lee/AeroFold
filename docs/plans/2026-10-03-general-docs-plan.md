# 2026-10-03 通用文档批 plan — README 无状态门面 + 三册 runbook

> 定级：ML（用户裁定）。引擎：exec-forge（非代码文档主导）。
> 方案：A 案（无状态门面 + 按需增补 3 册 runbook），阶段 1 双轨对照表裁定全采纳，阶段 1 方案确认停止点用户拍板（2026-10-03）。

## 0. 对齐快照

**目标重推**：为 AeroFold 补一篇像样的项目门面并完善通用文档——README 覆盖换绑自有服务器/服务器部署/使用方法/编译调试四主题，全仓通用文档缺口扫描补齐。

**道层条款（失败形状，来自挑战者反推，双轨一致）**：
1. **再腐坏**——现 README 死因=嵌入易变状态（里程碑/日期/环境实测）；新门面零易变事实。
2. **双源漂移**——bundle-ops §5 / server-deploy.md 是各自主题唯一真源；新文档只链不抄。
3. **写给不存在的读者**——私人自用、GitHub private、不分发；无 badge/contributing/license 赘肉。真实读者=六个月后的本人+拿到安装包的少数朋友。
4. **层级违规**——为使用者文档私开新类别/塞 architecture/ 都算失败；只落 runbooks/ 既有类别，不动 docs/README.md §2。

**开放决策点+方案选定记录**（2026-10-03 用户裁定）：架构=A 无状态门面+3 runbook（否决 B 新建 guide/ 类别——删除测试显示该层赘肉；否决 C README 全能单文件——再腐坏）；usage=独立 runbook（否决压进 README quickstart）；组件 README=不补+登记理由（AGENTS.md 文档地图已担导航，补了复制 dev 命令造成双源）；路由表=确认 5 条（gstack:document-generate、gstack:document-release、ecc:living-docs-governance、ecc:docker-patterns、ecc:deployment-patterns，全部 visible:false 注入式激活）。对照表借鉴点全采纳：iroh-relay.toml 证书路径陷阱收入 self-host 篇；compose.override.yaml.example 讲解纳入；docs-as-tests 路线否决（洞察已由「无状态门面+唯一真源」吸收）。

**挂起项**：docs-as-tests 漂移校验脚本（否决理由：单人私有仓文档低频变更，校验器维护成本/误报摩擦倒挂；触发重审=仓库对外分发或文档面扩大时）。

**前提清单**：① runbooks/ 类别可容纳使用者操作语义（宪法定义「可复现操作步骤」）；② 用户不追求公共 OSS 门面观感；③ 四主题权威细节源（compose.yaml/Caddyfile/iroh-relay.toml/commands.rs/bundle-ops.md）在本批期间不漂移；④ 缺口扫描的「补」=补四主题与导航缺口，非全部缺口清零；⑤ 仓库 private，self-host 篇仅以 sslip.io 泛指提及（§1 域名注记），不出现具体 IP 地址——当前默认服务器的具体地址唯一真源 = bundle-ops.md §5 / 源码常量 TAURI_DEFAULT_SERVER。

## 1. 选材记录

**learnings 消费**（INDEX 扫描命中 2 篇，全文已读）：
- `2026-09-22-plan-dictated-text-propagation.md` → 规则 A（plan 逐字规定的文本=一等审查对象——本 plan 四文件全文逐字内联，审查者照规则 A 审字符串本身）；规则 C（grep -c 期望双写行数+次数；expect-0 先跑基线）；规则 G（禁绝对行号导航）；规则 H（删除类配负断言）。
- `2026-09-22-ecs-deploy-chain-pitfalls.md` → MSYS 吃掉前导斜杠 grep 模式（本 plan 全部 grep 模式无前导 `/`）；>4KB heredoc 静默截断（本 plan 规定一律 Write 工具落盘）。

**执行期登记表核查**（known-issues.md + TODO.md）：同域项 KI-017（sslip 非 PSL 域/LE 限额/不备案裁定）与 KI-039（sslip.io 国内裸路径间歇被拦）作为 self-host 篇 §1 域名注记的内容输入；无「本 plan 消化」项（不改代码、不关账）。

**doc-graph**：本批纯文档面、不涉及 SRS 需求 ID 改动，ripple 检查跳过。

**事实出处表（全部 2026-10-03 实读）**：

| 事实 | 出处 |
|---|---|
| 客户端基址=内置常量 + env `AEROFOLD_SERVER_URL` 覆盖 | client/src-tauri/src/commands.rs（TAURI_DEFAULT_SERVER 常量注）+ docs/runbooks/bundle-ops.md §5 |
| compose 六服务：server(本地构建)/postgres:16-alpine/redis:7-alpine/caddy:2-alpine/iroh-relay:v1.2.0(profile relay)/m2relay(本地构建 Dockerfile.m2relay，profile m2relay)；卷 caddy_data/caddy_config/pgdata | server/compose.yaml 实文 |
| 端口：caddy 80+443；server 3478+3479/udp（STUN，宿主直绑）+127.0.0.1:8080；iroh-relay 7842/udp；metrics 全 loopback | server/compose.yaml ports 段 |
| .env 生产必备：POSTGRES_PASSWORD / ACME_DOMAIN / AEROFOLD_AUTH_PRIVKEY（base64std 32B ed25519 seed，`openssl rand -base64 32`）/ AEROFOLD_KEY_PEPPER（≥32B 随机）/ AEROFOLD_PUBLIC_ORIGIN（`https://host` 形态，AssembleURLs：https→wss+/m2relay/pair；STUN=host:3478/3479）/ M2RELAY_TICKET_KEY（空=relay-offer 503）/ M2RELAY_TOKEN（空=E4 关）/ 上报双 token（AEROFOLD_RELAY_REPORT_TOKEN ↔ M2RELAY_REPORT_TOKEN，两变量各被一服务读取、值必须相同；空=端点无鉴权，功能可用） | server/compose.yaml + compose.dev.yaml + server/internal/relayoffer/service.go（AssembleURLs）+ server/cmd/m2relay/main.go + server/internal/httpapi/router.go:380 |
| 迁移内嵌随 server 启动应用 | docs/runbooks/server-deploy.md（部署顺序注记） |
| iroh-relay.toml manual_cert_path/manual_key_path 硬编码 sslip 域名目录（换域名必改） | server/iroh-relay.toml 实文 |
| 生产 override 模板存在、秘密只经 .env 供值 | server/compose.override.yaml.example 实文 |
| ACME HTTP-01 需 80/TCP；Caddyfile {$ACME_DOMAIN} | server/Caddyfile + server/.env.example |
| 本地冒烟零 .env：`docker compose -f compose.yaml -f compose.dev.yaml up -d --wait` | docs/runbooks/server-deploy.md §0 + compose.dev.yaml 头注 |
| 冒烟三查命令形态（--resolve SNI；schannel 陷阱） | docs/runbooks/server-deploy.md §4 + 陷阱档案 |
| bind-mount 换 inode 须 --force-recreate | .campaign/handoff.md 工程级坑位（同类事实 server-deploy.md 部署坑位行已载） |
| 服务端 CI 门：`go vet ./... && go build ./... && go test ./... -count=1`；integration 字面 = `DATABASE_URL=postgres://aerofold:aerofold_dev@localhost:5432/aerofold?sslmode=disable REDIS_ADDR=localhost:6379 go test -tags=integration ./... -count=1 -p 1` | .github/workflows/server-ci.yml :29-31/:68-73 |
| 客户端 npm scripts 字面：dev=vite / build=tsc&&vite build / lint=eslint src / format:check=prettier --check src / tauri=tauri CLI（其余 scripts 见 client/package.json）；壳三闸 `cargo fmt --check -p aerofold-ui && cargo clippy --all-targets -- -- -D warnings && cargo test`（fmt 必须 -p aerofold-ui） | client/package.json + docs/runbooks/final-verify.md 步骤 2 |
| e2e/AC/live_smoke 命令形态 | docs/runbooks/final-verify.md 步骤 3/4/5 |
| src-tauri 是独立空 [workspace] 壳（--workspace 只测壳） | docs/runbooks/final-verify.md 步骤 1 注 |
| 身份目录 env `AEROFOLD_IDENTITY_DIR` > {app_data_dir}/aerofold；接收目录 env `AEROFOLD_RECV_DIR` > settings.recv_dir > `%USERPROFILE%/Downloads/AeroFold`；双实例第三隔离件 `WEBVIEW2_USER_DATA_FOLDER`；settings.json 在 app_data_dir 根（双实例共享） | client/src-tauri/src/commands.rs 注（:189/:854/:1011 链）+ docs/runbooks/dual-instance.md §1/§3 |
| diag 日志 %LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log/aerofold-debug.log（嵌套目录已知小 bug） | docs/runbooks/dual-instance.md §5 |
| 体检档位成本文案：快速约 10s / 深度约 100s（30s×3 顺序实证） | client/src/lib/checkup.ts TIER_COST_NOTE |
| 崩溃场景续传不浮出（KI-038）；体检需真实配对会话（UX gap） | docs/known-issues.md KI-038 行 + PC-02 验收记录 |
| CONTEXT.md 三行引用根 README（:50/:51/:58）为涟漪面 | CONTEXT.md 实读 |
| 旧 README 死串「M0 里程碑状态/下一个程序/目录导览」仅存在于 README.md 自身（基线已跑） | git grep 基线 2026-10-03 |

## 2. Global Constraints

- GC1 零代码改动。唯一允许触碰的既有文件：README.md（整文件替换）、CONTEXT.md（三行替换）。其余一律新增。
- GC2 无状态门面纪律：README 禁嵌易变事实（禁串表=契约 C3）；编辑约定节本身用指针式措辞（禁串词不以字面出现在 README）。
- GC3 唯一真源不复制：四册新/改文档只链不抄既有 runbook 内容；复制型负断言网见各任务验证节。
- GC4 落位纪律：新文档只进 docs/runbooks/；不动 docs/README.md §2（零治理变更）。
- GC5 写入工具纪律：任何 >4KB 文本一律 Write 工具落盘；禁用 Bash heredoc 写文件（静默截断前科）。
- GC6 grep 纪律：模式禁前导斜杠（MSYS 路径转换吃掉前科）；计数断言双写「行数(grep -c)+出现次数(grep -o|wc -l)」；expect-0 断言基线已在选材期跑过（本 plan 各验证节期望值=基线实测）。
- GC7 事实锚纪律：文档内每个事实带出处（文件/节）；数值事实以 2026-10-03 实读为准，执行时若发现源码已漂，停下上报（不擅自改事实）。
- GC8 commit 时点：每任务验证通过后立即 commit（message 逐字见任务块）；T5 纯验证，零改动则不产生 commit。
- GC9 全文逐字：四文件内容在本 plan 内逐字内联，执行者照抄；发现 plan 文本与仓库现实矛盾时按 GC7 停报，不即兴发挥。

## 3. Review Focus

| # | 风险面 | 钉入 |
|---|---|---|
| F1 | 新增/修改文档的相对链接 404（读者最大伤害） | T5 链接校验脚本（全量相对链接存在性） |
| F2 | 部署事实与 compose.yaml/Caddyfile 实文漂移（profiles/端口/服务名/env 名） | T2 验证锚组 B |
| F3 | 无状态纪律漏网（版本号/日期/里程碑/程序状态词混入 README） | T1 锚组 C + T5 复扫 |
| F4 | 旧 README 有价值内容误删（STUN 自建结论的承载核查） | T1 步骤 0 前置锚（handoff 承载确认后才允许删旧段） |
| F5 | 双源复制（新文档照抄既有 runbook 命令段/安装段） | T3 锚组 B、T4 锚组 B 负断言 |

## 4. 契约矩阵

**C1 交付物清单**（写入清单↔验证锚一一对应）：

| 文件 | 动作 | 验证锚 |
|---|---|---|
| README.md | 整文件替换 | T1 锚组 A/B/C |
| docs/runbooks/server-self-host.md | 新建 | T2 锚组 A/B + T5 链接 |
| docs/runbooks/usage.md | 新建 | T3 锚组 A/B + T5 链接 |
| docs/runbooks/dev-build-debug.md | 新建 | T4 锚组 A/B + T5 链接 |
| CONTEXT.md :50/:51/:58 三行 | 逐字替换 | T1 锚组 D + T5 链接 |

**C2 互指链接表**（四文件内出现的相对链接，目标必须存在——T5 脚本全量校验，此处列主干）：

| 链接串（逐字） | 目标 |
|---|---|
| `docs/runbooks/bundle-ops.md` | server 既有 |
| `docs/runbooks/usage.md` | T3 新建 |
| `docs/runbooks/server-self-host.md` | T2 新建 |
| `docs/runbooks/server-deploy.md` | 既有 |
| `docs/runbooks/dev-build-debug.md` | T4 新建 |
| `docs/runbooks/final-verify.md` | 既有 |
| `docs/runbooks/relay-operations.md` | 既有 |
| `docs/runbooks/ecs-environment.md` | 既有 |
| `docs/runbooks/dual-instance.md` | 既有 |
| `docs/runbooks/tool-assets.md` | 既有 |
| `docs/runbooks/e2e-three-network-matrix.md` | 既有 |
| `docs/architecture/`、`docs/adr/`、`docs/learnings/`、`docs/TODO.md`、`docs/known-issues.md`、`docs/README.md` | 既有 |
| `client/src-tauri/src/commands.rs`、`server/compose.yaml`、`server/iroh-relay.toml`、`server/compose.override.yaml.example` | 源码/配置引用（非链接，正文中以行内代码出现） |

**C3 README 无状态禁串表**（对 T1/T5 扫描，期望全 0；扫描对象=新 README.md 全文）：

| 禁串 | 形态 |
|---|---|
| `\d+\.\d+\.\d+` | 语义化版本号 |
| `20\d\d-\d\d(-\d\d)?` | 日期 |
| `\bM[0-5]\b` | 里程碑编号 |
| `complete\|blocked\|收官\|在途\|挂起` | 程序状态词（中文「挂起」一并禁） |

**C4 部署事实表**（T2 转写源=选材事实表；服务名/端口/env 名逐字以 server/compose.yaml、server/Caddyfile、server/iroh-relay.toml 实文为准）。

**C5 命令事实表**（T4 转写源=选材事实表 npm/CI/final-verify 各行）。

**C6 全仓死串扫描白名单**（git grep 排除路径）：`:(exclude)docs/plans/*` `:(exclude)docs/learnings/*` `:(exclude)docs/designs/*` `:(exclude)poc/*` `:(exclude).campaign/*` `:(exclude)CONTEXT.md`（CONTEXT 保留 M0–M5 术语行属合法）。死串组：`M0 里程碑状态` / `下一个程序` / `目录导览`，期望 0 行（基线 2026-10-03：三串仅在旧 README.md 内）。

**C7 验证锚规范**：全部 grep 断言遵守 GC6；链接校验脚本（python，标准库）提取四文件全部 `](相对路径)` 目标并断言存在。

## 5. 任务块

### T1 — README.md 无状态门面重写 + CONTEXT.md 三行涟漪修复

```
画像: 性质=文档; 难度=集成; 领域词=[README 重写, 无状态门面, 文档治理, 指针网络, 项目介绍]
```

**Consumes**：契约 C1/C3/C6；选材事实表（客户端换绑两路线、仓库结构）；旧 README 全文（删除面）。
**Produces**：新 README.md（逐字文本见下）；CONTEXT.md 三行新文本。

**步骤**：

0. **删前承载核查（F4）**——闸门语义 = 两锚全过才允许执行步骤 1（整文件 Write 替换即内含旧「环境实测结论」段等全部旧内容的删除，无独立删段操作）：`grep -c "公共 STUN" .campaign/handoff.md` → ≥1（工程级坑位已承载「公共 STUN 全不可达→必须自建 STUN」）；`grep -c "STUN" docs/learnings/2026-09-25-u-m2-04-udp-env-traps-and-anchor-drift.md` → ≥1。任一不过→停报。
1. 用 Write 工具整文件替换 README.md 为下列文本（逐字）：

```text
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

## 编辑约定

- 本文件只写不易变内容：定位、入口、稳定路径。易变事实（数值/进度/发布态）一律只给指针，唯一真源在对应 runbook 或 docs/TODO.md。
- 新文档按治理宪法归位：分类与命名见 `docs/README.md` §2/§3；不另起目录。

---

> 私人项目，未开源。安装包未签名/未公证，仅自用与小范围分发（安装绕行 → bundle-ops.md）。
```

2. CONTEXT.md 三行逐字替换（Edit 工具，old_string/new_string 如下三对；**任一对 Edit 报 old_string 未命中 → 停报（GC7），禁止重试/改写/降级为行内编辑**）：

- 对 2a（Tauri 2 行）：
  - old: `| Tauri 2 | 桌面端壳（Rust + Tauri 2 已确认；BLAKE3 吞吐 2043 vs 1372 MB/s） | README.md（U-M0-04） |`
  - new: `| Tauri 2 | 桌面端壳（Rust + Tauri 2 已确认；BLAKE3 吞吐 2043 vs 1372 MB/s） | poc/（PoC 实测基准原物） |`
- 对 2b（BLAKE3 行）：
  - old: `| BLAKE3 | 选定哈希算法，技术栈决策的吞吐基准 | poc/rust-poc/Cargo.toml、README.md |`
  - new: `| BLAKE3 | 选定哈希算法，技术栈决策的吞吐基准 | poc/rust-poc/Cargo.toml |`
- 对 2c（决策门② 行）：
  - old: `| 决策门② | M0 挂起决策：国内 NAT 打洞成功率实测（重访触发器 = M1 中继部署后） | README.md §M0 |`
  - new: `| 决策门② | 国内 NAT 打洞成功率实测——已收口（LAN 批关账，跨 NAT 打洞类排除裁定不变） | docs/TODO.md（2026-09-29 LAN 行） |`

**验证期望**：
- 锚组 A（产物）：`python -c "print(len(open('README.md',encoding='utf-8').read().splitlines()))"` → 58（2026-10-03 制坯实测口径：python splitlines，与尾换行无关；`test -f` 同过）；`test -f docs/runbooks/server-self-host.md` 等三件在 T2–T4 各验，本任务只验 README。
- 锚组 B（负断言·旧死串消失，排除集逐字展开）：`git grep -n "M0 里程碑状态" -- ':!docs/plans/*' ':!docs/learnings/*' ':!docs/designs/*' ':!poc/*' ':!.campaign/*' ':!CONTEXT.md'` → 0 行；`git grep -n "下一个程序" -- ':!docs/plans/*' ':!docs/learnings/*' ':!docs/designs/*' ':!poc/*' ':!.campaign/*' ':!CONTEXT.md'` → 0 行；`git grep -n "目录导览" -- ':!docs/plans/*' ':!docs/learnings/*' ':!docs/designs/*' ':!poc/*' ':!.campaign/*' ':!CONTEXT.md'` → 0 行。（三串基线 2026-10-03 实测仅存在于旧 README.md。）
- 锚组 C（无状态扫描）：python 对 README.md 跑 C3 四 regex → 每个 0 命中（脚本与禁串表逐字见 T5 附带的扫描脚本，T1 先跑 README 单文件版）。
- 锚组 D（CONTEXT 三行）：`grep -c "poc/（PoC 实测基准原物）" CONTEXT.md` → 1 行；`grep -c "已收口（LAN 批关账" CONTEXT.md` → 1 行；`grep -c "README.md §M0\|README.md（U-M0-04）\|、README.md |" CONTEXT.md` → 0 行（旧指针清零）。
- 锚组 E（链接）：**本任务不跑链接校验**——README 链接的 usage.md/server-self-host.md/dev-build-debug.md 三目标在 T2–T4 才落盘，T1 时点校验必红；链接全量唯一时点 = T5 步骤 1（四文件齐备后）。

**commit（验证全过后立即）**：`docs(readme): 无状态门面重写——四主题入口/仓库结构/文档地图；易变事实全指针化（防再腐坏编辑约定）；CONTEXT.md 三行涟漪修复（决策门②标注已收口改指 TODO LAN 行）`

### T2 — docs/runbooks/server-self-host.md 新建（主题①②合篇）

```
画像: 性质=文档; 难度=集成; 领域词=[自托管部署, docker compose, 换绑域名, ACME, Caddy, 服务器部署操作, 冒烟验证]
```

**Consumes**：C4 事实表；server-deploy.md §4 冒烟命令与陷阱档案（只链不抄——本文给从零版最小命令集并注明与重部署 runbook 的分工）。
**Produces**：server-self-host.md（逐字文本见下）。

**步骤**：

0. 复核 C4 源文件三件（compose.yaml/Caddyfile/iroh-relay.toml）自选材后未变（含已暂存）：`git status --porcelain -- server/` → 空输出；非空→按 GC7 停报。（committed 漂移以选材锚 = 当前 HEAD e85a450 为准，超出即停报。）
1. Write 工具落盘下列文本（逐字）：

```text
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
```

**验证期望**：
- 锚组 A（产物）：`python -c "print(len(open('docs/runbooks/server-self-host.md',encoding='utf-8').read().splitlines()))"` → 71（2026-10-03 制坯实测）。
- 锚组 B（事实抽核，F2）：`grep -c "profile relay" 该文件` → 3 行 / `grep -o "profile relay" 该文件 | wc -l` → 3 次（2026-10-03 彩排实测：§0 陷阱注行内完整命令 `--profile relay --profile m2relay` 计 1 + §3 拉起命令 1 + §4 iroh-relay 重建命令 1；初稿 2/2 系漏计 §0 行内命令，已勘误）；`grep -c "iroh-relay 证书路径陷阱" 该文件` → 1 行 / 1 次；`grep -c "openssl rand -base64 32" 该文件` → 1 行 / 1 次；服务名抽核 `grep -c "postgres:16-alpine" 该文件` → 1 行 / 1 次，`grep -c "n0computer/iroh-relay:v1.2.0" 该文件` → 1 行 / 1 次（与 compose.yaml 实文一致）。
- 锚组 C（分工负断言）：`grep -c "tar -cf" 该文件` → 0 行（重部署命令不复制）；`grep -c "SYNC_OK" 该文件` → 0 行。

**commit**：`docs(runbooks): server-self-host 新册——从零部署六服务+profile 陷阱+.env 八项清单+换绑域名五步（含 iroh-relay.toml 证书路径写死旧域名必踩陷阱）`

### T3 — docs/runbooks/usage.md 新建（主题③）

```
画像: 性质=文档; 难度=机械; 领域词=[使用手册, 收发流程, 断点续传, 链路体检, 设置项, 已知边界]
```

**Consumes**：bundle-ops.md（安装唯一真源，只链）；KI-038/UX gap（已知边界节）；checkup.ts 档位成本文案；commands.rs 目录链；dual-instance.md §1/§5。
**Produces**：usage.md（逐字文本见下）。

**步骤**：

0. 复核事实源未漂（含已暂存）：`git status --porcelain -- client/src/lib/checkup.ts client/src-tauri/src/commands.rs docs/runbooks/dual-instance.md` → 空；非空→GC7 停报。
1. Write 工具落盘下列文本（逐字）：

```text
# usage — AeroFold 使用手册

> 何时读：装好之后日常怎么用。安装/升级/卸载/自启/服务器地址注入的唯一真源 = docs/runbooks/bundle-ops.md，本文不重复。
> 事实出处：client/src-tauri/src/commands.rs（目录链 env 实名）、client/src/lib/checkup.ts（档位成本文案）、docs/runbooks/dual-instance.md §1/§5（隔离三件套与诊断日志）、docs/known-issues.md（已知边界）；2026-10-03 实读。

## 1. 两个角色

- **发送端**：选文件发给已配对的设备；可常驻可即用。
- **接收端**：常驻待命（建议开开机自启），收到传输自动开始；可手动暂停接收（待命页暂停卡）。

## 2. 首次启动（每机一次）

启动 → 引导页「下一步」→「连接」注册设备。身份密钥落本机应用数据目录（Windows `%APPDATA%/com.aerofold.app/aerofold/`；macOS `~/Library/Application Support/com.aerofold.app/aerofold/`）；卸载不清数据则重装保留身份。

## 3. 配对

两台设备先建立信任：发送方发起配对 → 对方确认后出现在彼此列表。配对凭设备公钥（注册时本机生成）；密钥轮换/撤销入口在设置页。免确认投递由接收端白名单控制（固定密钥场景）。

## 4. 发送与接收

- **发送**：发送页拖入或选择文件（可多选）→ 选对方 → 开始；传输中显示进度/速度/预计剩余。
- **接收**：待命页显示在线状态；来件自动接收，落接收目录（默认 `%USERPROFILE%/Downloads/AeroFold`，设置页可改；也可用环境变量 AEROFOLD_RECV_DIR 预设）。
- **收件箱**：未完成的传输以「继续」恢复断点续传；过往收发在历史双屏查。
- **暂停**：任一端可暂停，暂停后可从断点继续。

## 5. 链路体检（可选）

发送前可跑「链路体检」评估网络：快速档约 10 秒（单向上行轻量探测）；深度档约 100 秒（双向满速 + 中继环回对照，消耗流量可达数百 MB，计量网络注意）。体检需要对方在线且会话数据支撑；结果为空/降级是诚实报告，不是故障。

## 6. 设置项速览

- 接收目录 / 暂停接收 / 开机自启 / 严格直连模式（禁中继兜底，直连失败即失败）/ 自动续传。
- 服务器地址默认内置；换自己的服务器 → docs/runbooks/server-self-host.md。

## 7. 已知边界（诚实清单）

- 崩溃/断网中断的传输：续传只覆盖主动暂停场景；崩溃场景的恢复入口当前不浮出（KI-038，档与数据完好，可重发）。
- 体检报告的候选路径面需要真实配对会话支撑；无关联会话时体检入口数据可能为空。
- 传输失败时失败卡显示错误码——诊断第一证据；完整日志：`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log/aerofold-debug.log`（嵌套目录为已知小 bug，多实例共享按时间戳分窗）。

## 8. 同机双开（开发/演示）

同机两个实例互发：docs/runbooks/dual-instance.md——身份必须逐实例隔离（AEROFOLD_IDENTITY_DIR / AEROFOLD_RECV_DIR / WEBVIEW2_USER_DATA_FOLDER 三件套 env），settings.json 全局共享翻面即生效。
```

**验证期望**：
- 锚组 A：`python -c "print(len(open('docs/runbooks/usage.md',encoding='utf-8').read().splitlines()))"` → 43（2026-10-03 彩排回写后实测——「事实出处」头注为制坯后新增一行，42 为旧值已勘误）。
- 锚组 B（不复制安装细节，F5）：`grep -c "setup.exe" 该文件` → 0 行；`grep -c "hdiutil" 该文件` → 0 行；关键锚：`grep -c "约 100 秒" 该文件` → 1 行 / 1 次；`grep -c "KI-038" 该文件` → 1 行 / 1 次；`grep -c "AEROFOLD_IDENTITY_DIR" 该文件` → 1 行 / 1 次。

**commit**：`docs(runbooks): usage 新册——角色/首启/配对/收发/体检档位成本/设置速览/已知边界（KI-038 诚实清单）/双开指针`

### T4 — docs/runbooks/dev-build-debug.md 新建（主题④）

```
画像: 性质=文档; 难度=集成; 领域词=[编译调试, cargo, npm, go test, tauri build, e2e, 本地冒烟, 开发循环]
```

**Consumes**：C5 命令事实表；final-verify.md（复验编排唯一真源，只链不抄六步）；AGENTS.md 三树纪律（指针）；proof-batch learnings（cmake 坑指针）。
**Produces**：dev-build-debug.md（逐字文本见下）。

**步骤**：

0. 复核事实源未漂（含已暂存）：`git status --porcelain -- client/package.json .github/workflows/server-ci.yml docs/runbooks/final-verify.md` → 空；非空→GC7 停报。
1. Write 工具落盘下列文本（逐字）：

```text
# dev-build-debug — 编译 / 运行 / 调试操作速查

> 何时读：改代码的日常循环。发布前全链复验不走本文，唯一编排 = docs/runbooks/final-verify.md。

## 0. 先知道自己在哪（布局陷阱）

- 根 workspace = `crates/*`（传输引擎/协议）；`client/src-tauri` 是**独立空 [workspace]** 壳——在里面跑 `--workspace` 只测壳自身、crates 全漏（final-verify 步骤 1 陷阱实录）。
- `server/` Go 控制面；`acceptance/` 验收 runner；`tools/` 七件工具（清单与用法 → tool-assets.md）。

## 1. 环境前置（Windows 本机实证口径）

- Rust 步骤剥代理五件套（http_proxy/https_proxy/HTTP_PROXY/HTTPS_PROXY/all_proxy 全 `env -u`）；`CARGO_TARGET_DIR` 复用 .gotmp 热缓存——三棵 target 树纪律见 AGENTS.md「工作区清理纪律」，禁新建第四棵。
- Go 步骤 cwd=server/、GOCACHE 指 .gotmp/.gocache；Go 工具同样吃环境代理，一样剥。
- 打包机需 cmake（aws-lc-rs 工具链前置，U-P-01 实证）。

## 2. 客户端（cwd=client/）

| 目的 | 命令 |
|---|---|
| 前端热更开发 | `npm run dev` |
| GUI 开发模式 | `npm run tauri dev` |
| 前端静态检查 | `npm run lint` / `npm run format:check` |
| 出免安装 exe | `npm run tauri build -- --no-bundle` |
| 出安装包 | `npm run tauri build`（setup.exe/dmg 形态与绕行 → bundle-ops.md） |

壳三闸（cwd=client/src-tauri，CI client-smoke 同款）：`cargo fmt --check -p aerofold-ui && cargo clippy --all-targets -- -- -D warnings && cargo test`——fmt 必须 `-p aerofold-ui`，`--all` 会爬进根 workspace 吞 crates 既往面。

## 3. 服务端（cwd=server/）

| 目的 | 命令 |
|---|---|
| 静态检查/构建 | `go vet ./... && go build ./...` |
| 单测 | `go test ./... -count=1` |
| 集成（真 PG/Redis） | `DATABASE_URL=postgres://aerofold:aerofold_dev@localhost:5432/aerofold?sslmode=disable REDIS_ADDR=localhost:6379 go test -tags=integration ./... -count=1 -p 1` |
| 本地冒烟拓扑 | `docker compose -f compose.yaml -f compose.dev.yaml up -d --wait`（dev 层自带机密默认值，零 .env 可起） |

## 4. 引擎与 e2e

- workspace 全测（cwd=仓库根）：`cargo test --workspace` → 各包 `test result: ok`（基线包数与绿数以 final-verify.md 为准，不在这里记数字防漂移）。
- e2e 记忆对（cwd=client/src-tauri）：`cargo run --example e2e loop --out /tmp/e2e-out` → 终报单行 JSON `"result":"ok"`。
- AC 面（cwd=仓库根）：`python acceptance/run_all.py --out /tmp/ac.txt` → 探针自判三态，FAIL = 阻断分诊。

## 5. 调试

- 双实例互发/身份隔离配方：dual-instance.md（exe 必须 tauri CLI 构建，cargo 直连产物 = dev 白窗——最大坑）。
- 共享诊断日志：`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log/aerofold-debug.log`（多实例 append 共享，按时间戳分窗归属）。
- 连接/收尾类 bug 排查纪律：docs/learnings/2026-10-04-close-race-family-and-misleading-failure.md（全腿型枚举 + 三方对账 + 错误码判别）。
```

**验证期望**：
- 锚组 A：`python -c "print(len(open('docs/runbooks/dev-build-debug.md',encoding='utf-8').read().splitlines()))"` → 47（2026-10-03 制坯实测）；`test -f docs/learnings/2026-10-04-close-race-family-and-misleading-failure.md` → 存在（该文随 commit dce13b2 已落盘；文件名日期=其落档日，环境时钟口径下与本 plan 日期无先后约束——彩排「日期异常」困惑点勘误）。
- 锚组 B（命令锚）：`grep -c "cargo fmt --check -p aerofold-ui" 该文件` → 1 行 / 1 次；`grep -c "go test ./... -count=1" 该文件` → 1 行 / 1 次；`grep -c "compose.dev.yaml up -d --wait" 该文件` → 1 行 / 1 次；`grep -c "npm run tauri build -- --no-bundle" 该文件` → 1 行 / 1 次。
- 锚组 C（不复制复验编排，F5）：`grep -c "wsInboundMetricDelta\|relay_handshake_loopback" 该文件` → 0 行（final-verify 专属步骤不抄）。

**commit**：`docs(runbooks): dev-build-debug 新册——布局陷阱/环境前置/客户端服务端命令表/e2e 入口/调试指针（复验编排只链 final-verify 防双源）`

### T5 — 交叉验证收口（inline）

```
画像: 性质=操作; 难度=判断; 领域词=[链接校验, 无状态扫描, 死串负断言, 收尾验证]
```

**Consumes**：C1/C2/C3/C6/C7；T1–T4 全部产物。
**Produces**：验证报告（stdout 留痕）；临时校验脚本 .caliber/tmp_doccheck.py（跑毕删除，步骤 5）；若有修复 → crossfix 协议（步骤 6）。

**步骤**：
1. **仪器校准**（先跑，防坏命令假绿）：`grep -c "docs/README.md" README.md` → ≥1（README 编辑约定行内必有该串，命中即证 grep 仪器健康）。
2. 落盘校验脚本 .caliber/tmp_doccheck.py（Write 工具，逐字）并执行 `python .caliber/tmp_doccheck.py`：

```python
import os, re, sys
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FILES = ["README.md", "docs/runbooks/server-self-host.md", "docs/runbooks/usage.md", "docs/runbooks/dev-build-debug.md"]
EXTRA = ["docs/architecture/p2p-direct-path.md", "docs/architecture/relay-limits.md",
         "docs/architecture/wire-contract-transfer.md", "docs/architecture/wire-contract-relay.md",
         "docs/architecture/tls-pq.md", "docs/TODO.md", "docs/known-issues.md",
         "docs/README.md", "docs/adr", "docs/learnings/INDEX.md"]
bad = 0; total = 0
for f in FILES:
    text = open(os.path.join(ROOT, f), encoding="utf-8").read()
    targets = [m.group(1) for m in re.finditer(r"\]\(([^)#\s]+?)(#[^)]*)?\)", text)]
    targets += re.findall(r"`(docs/[^`]+?\.md)`", text)
    for target in set(targets):
        if target.startswith("http"): continue
        total += 1
        if not os.path.exists(os.path.join(ROOT, target)):
            bad += 1; print(f"BROKEN {f} -> {target}")
for p in EXTRA:
    total += 1
    if not os.path.exists(os.path.join(ROOT, p)):
        bad += 1; print(f"BROKEN EXTRA -> {p}")
print(f"LINKS CHECKED {total} BROKEN {bad}")
text = open(os.path.join(ROOT, "README.md"), encoding="utf-8").read()
pats = [r"\d+\.\d+\.\d+", r"20\d\d-\d\d(-\d\d)?", r"\bM[0-5]\b", r"complete|blocked|收官|在途|挂起"]
sbad = 0
for p in pats:
    hits = re.findall(p, text)
    print(f"STATELESS {p} -> {len(hits)}")
    sbad += len(hits)
sys.exit(1 if (bad or sbad) else 0)
```

   期望：输出含 `LINKS CHECKED N BROKEN 0`（N 执行时实测留痕）+ 四行 `STATELESS ... -> 0`；exit 0。
   覆盖说明：`](链接)` + 行内 `` `docs/*.md` `` 引用 + EXTRA 显式清单——README 文档地图的行内 architecture 单页名与 adr/learnings 由 EXTRA 兜底（彩排「行内路径零验证」困惑点已修）。
3. 全仓死串负断言（C6 白名单逐字展开，三串三命令）：`git grep -n "M0 里程碑状态" -- ':!docs/plans/*' ':!docs/learnings/*' ':!docs/designs/*' ':!poc/*' ':!.campaign/*' ':!CONTEXT.md'` → 空输出；`git grep -n "下一个程序" -- ':!docs/plans/*' ':!docs/learnings/*' ':!docs/designs/*' ':!poc/*' ':!.campaign/*' ':!CONTEXT.md'` → 空输出；`git grep -n "目录导览" -- ':!docs/plans/*' ':!docs/learnings/*' ':!docs/designs/*' ':!poc/*' ':!.campaign/*' ':!CONTEXT.md'` → 空输出。
4. CONTEXT.md 终态抽核：`grep -n "README\.md" CONTEXT.md` → 恰 3 行且逐行内容目检为合法引用（两行为 docs/README.md 治理宪法指针、一行为 docs/designs/web-ui/README.md；行号 :3/:4/:59 仅为基线参考，以内容目检为准）；根 README 引用 0 行（基线 2026-10-03 实测 6 行 = 合法 3 + 根指针 :50/:51/:58——T1 替换后清零）。
5. 清理：`rm .caliber/tmp_doccheck.py`；`git status --porcelain` → 恰 5 行交付物（` M README.md` / ` M CONTEXT.md` / `??` 三新册），无其他未跟踪或修改。
6. 全部通过 → 输出 `T5 ALL GREEN`；任一失败 → **crossfix 协议**：直接修复对应文件 → commit message 加 `+T5-crossfix` 后缀 → 在 .caliber/exec/2026-10-03-general-docs-plan/progress.md 追加一行 `| <时间> | T5 | crossfix | <一行说明> |`。

**commit**：零改动无 commit；有 crossfix 时随修复文件 commit（message 后缀见步骤 6）。

## 6. 执行编排预分配表（候选态——工序 4 彩排后回写预绑定）

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 注入档 | 领域组件 |
|---|---|---|---|---|---|---|---|
| T1 | 文档 | 集成 | dispatch | executor（缺席退 general-purpose） | exec-reviewer（缺席退 general-purpose） | 无 | —（彩排裁定：候选全不消费，预绑定=空） |
| T2 | 文档 | 集成 | dispatch | 同上 | 同上 | 无 | —（同上） |
| T3 | 文档 | 机械 | dispatch | 同上 | 同上 | 无 | — |
| T4 | 文档 | 集成 | dispatch | 同上 | 同上 | 无 | —（同上） |
| T5 | 操作 | 判断 | inline | 主线程 | exec-reviewer（全 diff 终审） | N/A | — |

## 7. 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | 门面/新册相对链接 404 | 读者迷路，门面失分 | 可逆（git） | T5 链接脚本全量校验兜底；发现即修 |
| R2 | 批期间 compose/Caddyfile/iroh-relay.toml 变更致事实漂移 | 部署文档误导（读者照做必败） | 可逆 | T2/T3/T4 步骤 0 `git diff --stat` 前置闸；非空即按 GC7 停报 |
| R3 | usage 流程与后续 UI 改版漂移 | 使用手册过时 | 可逆 | 指针化写法降险；重访触发器=下次 UI 大改批顺手刷新 |
| R4 | 无状态扫描误伤合法内容（如未来合法引入数字表格） | 验证假红 | 可逆 | C3 禁串表白名单机制；T5 裁定留痕 |
| R5 | Bash heredoc 写 >4KB 文本静默截断 | 落盘文件缺尾 | 可逆 | GC5 一律 Write 工具（本 plan 已全量遵守） |

延期决策：无。挂起：docs-as-tests 校验器（触发=对外分发或文档面扩大，见对齐快照）。

## 8. 技能消费裁定节（工序 4 彩排回写 · 2026-10-03）

彩排 Phase 2 映射建议 = 五任务全部「不消费」；编排者逐条裁定 = 全部采纳弃用。

| 任务 | 建议（彩排 Phase 2） | 裁定 | 理由 |
|---|---|---|---|
| T1 | 弃用 gstack:document-generate + ecc:living-docs-governance | 采纳弃用 | GC9 逐字内联无创作面；living-docs 四角色/单一事实源原则已在 plan 设计期吸收（道层条款/GC2-G3/编辑约定即其投影）；document-generate 自带 commit+push 与 GC8 逐字 commit 冲突、其 scope 确认门与已裁定停止点冲突；其死链检查弱于 T5 专用脚本 |
| T2 | 弃用 ecc:docker-patterns + ecc:deployment-patterns | 采纳弃用 | 能力面=撰写模板/部署策略方案参照，执行期只剩转写；docker-patterns「生产禁用 compose」anti-pattern 与本文册单机 compose 形态相抵，注入反有污染风险 |
| T3 | 不消费（plan 自判「无」，彩排复核成立） | 采纳 | 纯转写任务 |
| T4 | 弃用 gstack:document-generate | 采纳弃用 | 同 T1 |
| T5 | 弃用 gstack:document-release | 采纳弃用 | keywords 与 T5 领域词无一真实命中（「交付后文档收尾」≠「收尾验证」）；运行前提 feature branch+PR diff 与 inline 形态不合；会引入 CHANGELOG 润色/VERSION bump 等超范围动作违反 GC1；T5 自有四闸已强于其通用审计 |

路由表消费记录：5 条路由全不消费（命中面全在 plan 期已被吸收的创作/设计侧）——预绑定全部落空为「—」。dispatch 边界如需偏离（注入某组件），须记 ledger Ruling。
