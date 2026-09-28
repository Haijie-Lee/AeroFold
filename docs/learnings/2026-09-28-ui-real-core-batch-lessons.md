# ui-real-core 批次教训：CI 首跑暴露面、闸层遮蔽、plan 预核实边界（2026-09-28）

> 出处：ui-real-core 程序 UR-01→UR-04 四单元（服务端 history 端点→历史双屏→状态真化清场→托盘闪烁），全程 plan→彩排→coder→review→gate→CI 完整链，三个 merge 的 CI 首跑全红后修复绿。打包 0.2.0 前登记。

## 教训 1：本地 SKIP 的集成测试，期望值必须按谓词推演而非按叙事直觉

**现象**：UR-01 历史集成测试本地无 PG 全程 SKIP，CI 真 PG 首跑红——B 视角断言「恰 3 行」，实际返回 4。根因：s4（B→C）是 B 发起的会话，B 按当事方谓词**应该**看到它；写测试时把 s4 当成「对 B 也隔离的探针」，按叙事（隔离探针三行）而非按谓词（逐当事方枚举：A↔B 三行 + B→C 一行 B 可见）推期望。

**何时需要**：写本地无法执行（SKIP）的集成测试期望前；设计「可见性/隔离探针」类测试场景时——探针行对**每个当事方**逐一枚举可见性，禁止单视角直觉；首次上 CI 的 SKIP 测试视为未验证代码（红是常态，预算一轮修复）。

## 教训 2：闸分层遮蔽——修一层露一层，预推必须全闸链本地跑完

**现象**：client-smoke 连续三轮红，每轮修好一层露下一层：fmt 红（diag_trace 未 fmt）→ 修 fmt → clippy 红（`assert_eq!` 布尔字面量三处，积压多轮从未被执行到）→ 修 clippy → 绿。每次只修当前红层就 push，浪费两个 push 轮次。

**何时需要**：CI 红修复后预推前——本地把闸链**逐层全跑**（fmt→clippy→test），不停在「修好了报错的那层」；历次红只暴露了最浅层的闸，深层闸从未被执行过（它们的存量违规面不可见）。同理适用于 gofmt→vet→test 链。

## 教训 3：plan 彩排实读源文件核名，「以既有为准」兜底句掩盖可预核实的错名

**现象**：UR-02 plan 的 Rust 代码块五处臆造助手名（`app_http`/`identity_dir(&app)`/`fix_env`/`spawn_server_with_log`/`crate::rest::HistoryPage`）+ 测试断言值与 mock 数据不一致 + 验收 grep 会被 plan 自带注释打爆——彩排 plan-reviewer 实读 commands.rs/rest.rs 全部抓出，逐条给了真实写法。UR-04 彩排抓到 P0：`default_window_icon().clone()` 保留 `Cow::Borrowed` 借用，move 进 `thread::spawn` 必 E0373——「以编译为准」兜底句对此无路可走（编译器错误在正确方向上没有出口），唯有预读 tauri 源码改 `new_owned` 重构。

**何时需要**：plan 含逐字代码块时——引用的每个助手名/签名/返回形状在 plan 锻造时**实读源文件核实**（彩排再核一遍）；兜底句只允许覆盖真正的运行期差异，凡「实读即可确定」的点必须写死；跨 crate API（如 tauri Image 生命周期）凭直觉写 clone 是高危形态。

## 教训 4：merge 前置 gate——一次 miscast 的制度修正

**现象**：UR-01 收口时编排者命令串把 merge 与 gate 并行，merge 先于 gate PASS 落了 main（evidence 文件还缺失，gate 必 MISSING）——修正后重跑 gate PASS，ledger 登记「gate PASS 是 merge 前置，编排者命令串禁并行合并步骤」。后续 UR-02/03/04 严格 start→collect→gate→merge 序，零复发。

**何时需要**：编排多单元收口命令串时——gate 依赖的 evidence 文件在 gate 前必须已落盘；merge 步骤永远单列不发并行。

## 教训 5：Tauri 托盘句柄生命周期——双层实源核实替代直觉

**现象**：UR-04 闪烁线程每轮 `tray_by_id` 取 owned `TrayIcon` 再 drop，直觉上「反复创建/销毁托盘图标」高危。reviewer 双层实源核实安全：tauri `TrayIcon` 无 Drop，tray-icon 0.25.1 内部 `Rc<RefCell<platform_impl>>`，平台级 remove/DestroyWindow 仅最后 Rc 触发，tauri 资源表永久持原件。同批：`set_icon` 经 `run_item_main_thread!` 主线程派发，后台线程调用安全。

**何时需要**：写 Tauri 托盘/窗口句柄的常驻线程逻辑前；评审「每轮获取句柄」类模式时——Drop 语义要追到平台实现层（tauri 包装层→tray-icon crate 层）才有结论，包装层无 Drop ≠ 安全。

## 教训 6：静态假数据清场需要 nav 级定性而非逐卡修补

**现象**：UR-03 用「清场定性总表」（每面三选一：真化/移除/规划中标注）一次清了设置双屏+传输屏+三个整屏假面（收件箱/浏览器变体/云端管理端）+Record 类型链收敛；比逐卡打补丁少两轮返工。删除 ViewId/EndId 成员时 Record 穷尽性成为机械闸（tsc 保证五处联动不漏）。

**何时需要**：面对多屏假数据债时——先出定性总表（逐面裁决+机检词表）再动手；类型驱动的导航/路由收敛让删除面自动受编译器保护。

## 平台级回写候选（待专项批）

- 教训 2 → caliber-suite plan-forge checklists（验证设计节：「本地全闸链逐层跑完再推」）。
- 教训 1 → plan-forge checklists（测试期望设计节：「SKIP 测试期望按谓词逐当事方推演」）。
- 回写纪律：改源须卸载+重装生效（本地源无更新检测），随下次插件版本批统一处置；本档为出处登记。

## 关联

- 四单元 evidence：.campaign/evidence/ui-real-core/r01~r04
- UR-01 CI 修复：88ffbd9（clippy 三处）+ 4138d9a（B 视角期望）；UR-03 92c9187；UR-04 7d53586
