# dev-build-debug — 编译 / 运行 / 调试操作速查

> 何时读：改代码的日常循环。发布前全链复验不走本文，唯一编排 = docs/runbooks/final-verify.md。

## 0. 先知道自己在哪（布局陷阱）

- 根 workspace = `crates/*`（传输引擎/协议）；`client/src-tauri` 是**独立空 [workspace]** 壳——在里面跑 `--workspace` 只测壳自身、crates 全漏（final-verify 步骤 1 陷阱实录）。
- `server/` Go 控制面；`acceptance/` 验收 runner；`tools/` 七件工具（清单与用法 → tool-assets.md）。

## 1. 环境前置（Windows 本机实证口径）

- Rust 步骤剥代理六件套（http_proxy/https_proxy/HTTP_PROXY/HTTPS_PROXY/all_proxy/ALL_PROXY 全 `env -u`）；`CARGO_TARGET_DIR` 复用 .gotmp 热缓存——三棵 target 树纪律见 AGENTS.md「工作区清理纪律」，禁新建第四棵。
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
- 共享诊断日志：`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log/aerofold-debug.log`（嵌套目录为已知小 bug；多实例 append 共享，按时间戳分窗归属）。
- 连接/收尾类 bug 排查纪律：docs/learnings/2026-10-04-close-race-family-and-misleading-failure.md（全腿型枚举 + 三方对账 + 错误码判别）。
