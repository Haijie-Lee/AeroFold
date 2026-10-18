# final-verify runbook——一键复验六步（U-P-04 落档，2026-09-28）

> 用途：任意时点对产品做全链健康复验。每步=可逐字复制命令+期望锚；六步全绿=产品面健康。专用面另有 runbook：打包产物=docs/runbooks/bundle-ops.md；中继运维=relay-operations.md；三网矩阵=e2e-three-network-matrix.md。

## 前置（本机环境契约）

- cargo 直调 `C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe`；Rust 步骤剥代理六件套（http_proxy/https_proxy/HTTP_PROXY/HTTPS_PROXY/all_proxy/ALL_PROXY 全 env -u——KI-046 收口：枚举六件计数词同步）；`CARGO_TARGET_DIR=F:/workspaces/AeroFold/.gotmp/rust-target`。
- Go 步骤 cwd=server/、GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache；**Go 工具运行同样剥代理**（默认 transport 吃环境代理）。
- git push 用 `git -c http.proxy=http://127.0.0.1:7890`（github 直连被切）。

## 六步（每步首注 cwd；cargo 步一律按「前置」剥代理六件套+CARGO_TARGET_DIR 直调——裸复制须自带 env 包装，彩排 F4）

1. **workspace 测试**（引擎+协议面，cwd=**仓库根**——client/src-tauri 是独立双成员 [workspace]（壳+core，AN-05 起），cd 进去 `--workspace` 只测壳/core 测试、crates 测试零覆盖，彩排 F1）：
   `cargo test --workspace` → 期望 `test result: ok` 全包（当前基线 crates **284 绿 / 22 targets**〔2026-10-17 lan-direct-path-opt 批实测；旧值 279 为滞后〕；零命中陷阱：核对包名行非 `0 passed`）。
2. **src-tauri 三闸**（cwd=**client/src-tauri**）：
   `cargo fmt --check -p aerofold-ui -p aerofold-core && cargo clippy --all-targets -- -D warnings && cargo test` → 三连 exit 0（基线 **221 绿**〔2026-10-19 nat-traversal-two-way 终审实测：core 202+其余 19（ui_lib 4+answer_interop 4+live_smoke 3+probe_interop 1+strict_direct_loop 7）共 9 result 行，9 result rows 口径不变；旧值 201 为 2026-10-18 lan-path-observability 批滞后（core 185+其余 16）〕；fmt 必须 `-p` 双包显式选——`--all` 会爬根 workspace 吞 crates 既往面。计数口径陷阱：管道过滤 grep 测试名含 "error" 的行会占 head 名额截掉尾部 result 行致总数少算——count 用 `grep -c "^test result:"`+全量日志，勿 head 截断）。附加 core 闸：`grep -rn "tauri::\|AppHandle\|use tauri" ../core/src/ | wc -l` → `0`（aerofold-core 零平台符号，AN-05 GC-N3）。
3. **e2e 记忆对**（引擎正确性，cwd=**client/src-tauri**）：
   `cargo run --example e2e loop --out /tmp/e2e-out` → 终报单行 JSON `"result":"ok"`。
4. **AC 验收面**（cwd=**仓库根**）：
   `python acceptance/run_all.py --out /tmp/ac.txt` → `| PASS |` 行数 ≥10（当前基线 36 行=PASS14/ENV21/IMPL1；探针自判三态，FAIL=阻断分诊）。注意：Cargo.lock 变更后首跑冷重编译可能令 cargo 型探针 TIMEOUT——单探针重跑复形即绿，非回归（U-P-04 实证判例）。
5. **真网产品面**（公网入口 PQ，cwd=**client/src-tauri**）：
   `AEROFOLD_LIVE=1 cargo test --test live_smoke relay_handshake_loopback -- --nocapture` → `1 passed`+输出含 `[live-loop]` 行（**禁用 -- --ignored**：本测试无 ignore 标记，加了=空跑假绿）。
6. **KI-018 电池**（过滤演化观察，cwd=**仓库根**；节制=每客户端 ≤5 请求）：
   ①schannel 负控：`C:/Windows/System32/curl.exe -m 8 -sS -o /dev/null -w '%{http_code}' https://203-0-113-10.sslip.io/api/v1/health` → 期望切（exit 35/000/<1s——0.09-0.14s 实证仅 schannel）
   ②产品 PQ：第 5 步即此腿（绿）
   ③Go 维度：`.gotmp/wsprobe.exe -api https://203-0-113-10.sslip.io -scenario diag`（server/ 下 build；SSH/脚本驱动加 MSYS_NO_PATHCONV=1）→ `VERDICT=PASS`
   三腿形态与 KI-018 行基线对照；任一翻态=按 KI-018 处置面触发口径跟进。

## 期望基线快照（2026-09-28 程序收口日）

CI：server-ci 三 job 绿 + client-smoke 五段绿（main 推送触发）；run_all 36 行三态=PASS14/ENV21/IMPL1；电池三腿=切/绿/绿。
