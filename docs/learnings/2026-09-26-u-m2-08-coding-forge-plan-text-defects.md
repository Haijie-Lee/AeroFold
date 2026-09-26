# U-M2-08 coding-forge 阶段实录：plan 锁定文本自带缺陷的三种新形态 + 判据设计两坑

> 2026-09-26 | U-M2-08 T1-T8c 派工实证（8 任务 5 轮 fix loop 全记录=.caliber/exec/2026-09-26-u-m2-08-real-link-integration/coding-ledger.md，裁定 D-19~D-24）

## 1. plan 锁定文本自带事实错误——三种新形态（审查者实测抓出，非 litmus 彩排可测）

plan 经三轮双声部审查+闸口+litmus 24 项仍带以下缺陷，全部在**执行时**才暴露：

### ① 括注无实测锚：「即 vite proxy」型拓扑事实错误（Critical 级）

- **现象**：T8b brief 逐字锁「dev 默认 `http://127.0.0.1:8091` 即 vite proxy」。实文：8091 是 vite proxy 的**转发目标**，浏览器页面在 vite 5173（strictPort）；从 5173 页面 fetch 8091=跨源，且 client-mock 与 server 均零 ACAO 头（vite.config.ts:11 注释「浏览器同源零 CORS」）→ 默认主线**确定性** Failed to fetch，到不了注册步。
- **为何漏网**：实现者照抄 brief 并在报告断言「默认地址下两者一致不受影响」——报告继承 plan 的错误前提后自洽；lint/build/mock e2e（node 侧无 CORS 执检）全绿掩盖断裂。审查席独立核 vite.config.ts 实文才抓出。
- **纪律**：plan 里凡写「A 即 B」的等同括注，必须带实测锚（curl 端口/读配置文件），无锚的拓扑断言一律降级为「待实测」。浏览器消费链的默认值应写**运行时 origin 相对化**而非硬编码端口（裁定 D-23：`useState(() => window.location.origin)`）。

### ② 计数判据的 grep -o 子串伪影（×33 实为 ×19）

- **现象**：T8c 判据「af-switch ×33」。实测 `git grep -o` = 37 处中 14 个 span 带双类名 `af-switch af-switch-on` 被 `-o` 各计 2 次（14×2+5=33），实际 JSX 元素 **19** 个。
- **纪律**：计数判据写「元素数」时禁用子串 grep 作口径——改用逐元素枚举（`grep -c '<span className="af-switch'` 类结构锚）或先跑一次枚举脚本核对双值属性重复形态。判据与实物差 >20% 时先怀疑口径再怀疑漂移。

### ③ 验证期望与逐字文本自斥（全文禁词 vs changelog 面）

- **现象**：T2 期望 `grep "在途扩展"=0`，但 C-H ⑦ 修订日志新文必须写「解除【在途扩展】标注」——逐字落地后 grep 恒 ≥1（裁定 D-19 改为「恰 2 行且位置精确+旧文零残留」）。
- **纪律**：「全文禁某词」期望只对该词**从未合法出现**的面成立；被删词会在 changelog/裁定注记里以历史语义回归。禁词期望写「正文零残留+允许面白名单」形态。

## 2. 判据设计两坑（执行者与编排者都会踩）

### ④ 「git diff main 应为空」只对 main 已有文件成立

- **现象**：T8c 判据 `git diff main -- client/src/app.css` 期望空输出——但 app.css 是本单元 T1 才引入的文件，main 树无此文件，对任何工作树都输出**全文件新增**。实际防的是「本任务别改它」，基线应取任务前 HEAD（裁定：`git diff e94aad2 -- client/src/app.css`=0）。
- **纪律**：负向 diff 判据的基线=「任务起点」而非「main」，除非被保护文件在 main 已存在。

### ⑤ 锁文本 API 形态不过类型检查（aria-checked={String(x)}）

- **现象**：plan 锁 `aria-checked={String(布尔态)}`，tsc 报类型收窄不过（React 期望 "true"|"false"|boolean 型约束面）；改 `? "true" : "false"` DOM 输出等价。
- **纪律**：plan 锁 API 调用形态前先在目标类型环境试编译一行；DOM 等价替换（输出字节相同）属合法偏差，记备案即可。

## 3. 附带确认的技术事实（免二次考证）

- tokio `block_in_place` 在 `spawn_blocking` 的 blocking 池线程**必 panic**（只合法于多线程 RT worker）——同步 trait 桥接 async 时超时预算只能加在 async 内层 future（`tokio::time::timeout` 包 connect/read），禁外层 spawn_blocking 包同步调用（U-M2-08 T4 fix loop 裁定实证）。
- client-mock WS 读循环为丢弃式（`_, _, err := conn.Read`），未知 type 入站帧天然容忍——UI 加 `{"type":"heartbeat"}` 应用层心跳不会断 mock 连接（T8a 审查 M3 亲核 ws.go:153）。
- relay 数据面上报 bytes=**密文域**（含每段 16B Noise tag，N=4096 上报 4112）——验收 judge 禁断言 reported==明文 N（T3 审查 M3 注记）。
- writer biased-select（ctrl 优先于 write）下先发 Ctrl::Close 会丢在途 chunk——正确收尾=等对端 ack 凭证后再 shutdown（反应式收尾；T3 测试抓出 conn.rs 框架注释警告的实证）。

## 4. 待办回写（下批次执行）

- 平台级：形态 ①②③ 回写 `F:\workspaces\caliber-suite` plan-forge/checklists.md（工序 4 成型检查清单或 ritual Step 1），带本篇实证出处；改源后须卸载+重装生效。
- 项目级：×33→×19 与「8091 即 vite proxy」两处 plan 残留点在终审 deferred triage 批统一登记。
