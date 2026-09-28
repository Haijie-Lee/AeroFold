# proof 批次五教训（U-P-00/0R/01 实证，2026-09-28 夜补登）

- 日期：2026-09-28；单元：U-P-00/U-P-0R/U-P-01+收尾批；证据：各单元 evidence/result

## 教训一：可靠流上的「确认超时」不是丢包重传窗，是交付时延上界

TCP 中继（m2relay）上分片不存在「在途丢失」——ack_timeout 的正确语义=「整形交付时延上界」，定标公式 `window×chunk÷链路底速×2`（8MiB 分片经 750KB/s 爬坡单向 ~12-15s>默认 10s=必然整片重传）。**连带缺陷面：控制帧与数据同流 FIFO 排队——重传大块会把 DONE/VERIFY 堵在队尾撞死 verify_wait**（实测差 0.1-1s 的竞态余量胜负，蜂窝过/宽带死=同 bug 偶然性）。根治=控制帧优先通道（M3 档 TODO）。出处：KI-021 ②层（debugger 插桩级对账：ingress 恰 2×8MiB）。

## 教训二：Tauri CI 在 ubuntu 必配 GUI 系统库前置

ubuntu-latest 不预装 GTK/webkit2gtk 开发库——src-tauri 任何 cargo 步骤前必须 `apt-get install libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev`，否则 glib-sys build script 炸（exit 101）。出处：client-smoke 首跑 36380109412 红→b2e0fb2 补依赖→36380423393 绿。任何 Tauri 项目首个 Linux CI 都会踩。

## 教训三：rustls 双 provider feature 同启=隐式默认歧义 panic

ring+aws_lc_rs 同时启用时 `from_crate_features()` 返回 None，`ClientConfig::builder()`（无显式 provider）在 tungstenite 握手路径直接 `.expect` panic——不是降级 ring 而是崩。**新增任何 TLS 消费点必须先 install_pq_provider() 或显式 builder_with_provider**。出处：U-P-00 审查 P2（live_smoke 三处真跑路径，fix 03abbd9）。

## 教训四：并行 agent 共用单工作树=分支踩踏两连案

同仓多 agent 并行时 `git checkout` 共享 HEAD：①fix-loop commit 落到另一 agent 的分支（bb1b1ae 事故，cherry-pick 归位）；②index.lock 冲突。**纪律：worktree 写任务一律串行派发**（读-only 审查可并行）。此条同时属平台级流程教训（候选回写 caliber 编排纪律）。

## 教训五：测试探针判绿的「零命中假绿」陷阱

`cargo test <过滤器>` 零命中也 exit 0；`go test -tags=integration` 无 DB 时全 SKIP 也 exit 0——退出码判绿必假绿。判绿必须解析实质证据：cargo=期望测试名出现在 `test ... ok` 绿名单；go=数 `--- PASS` 行数（SKIP→如实 BLOCKED-ENV）。反假绿实证：ac-11 首版漏 `-v` 输出即 FAIL 被抓住。出处：U-P-01 T1（plan 彩排 F4 预判+实跑验证）。
