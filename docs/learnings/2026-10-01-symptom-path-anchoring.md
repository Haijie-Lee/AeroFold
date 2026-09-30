# 症状类修复 plan 的选材锚定纪律：429 修错了链，纠偏又纠反了（2026-10-01）

## 事件（三段式：漏锚 → 纠偏纠反 → review 兜底）

批0（2026-10-01-batch0-ui-fixes）修 TODO 挂账「429 错误展示 retry_after_seconds（rate limit exceeded 用户无重试窗口指引）」，路径归属三连转：

1. **plan 漏锚（T2）**：选材把 429 面锚到 Rust CmdError 链的机制层（rest.rs parse_envelope → CmdError 扩字段 → sessionStore.lastRetryAfter → SessionCard 后缀），commit `8f20929` 门全绿——但 pair 发起失败的展示面是 SendScreen `errText`/`keyErrorFace`，只读 message，**retry_after_seconds 到了 TS 面仍到不了用户眼睛**。
2. **纠偏纠反（T2b）**：编排者执行中复量时发现 client/src/lib/api/rest.ts 14 处 throw 不读响应体，**径判「用户 429 实际路径 = pair TS fetch 层」**，立 T2b 全扫（`bbef867`，httpFail 信封解析）。此判据不足：只读了错误处理助手与浏览器分支调用点，**未核 isTauri 双形态分支点**（SendScreen.tsx :179-180 / :368-382——生产壳内 pair 流走 Rust invoke 的 invokePairPrepare/startPair；:363-364 注释明示壳内 apiFetch 跨源必挂，TS fetch 线壳内不可达）。
3. **review 兜底（T2c）**：批级双轴 code-review 用**症状文案反证**推翻 T2b 归因——TODO 记的用户原话是「rate limit exceeded」，此串只有服务端信封 message 能产生（= CmdError.message，壳内 invoke 线独有）；TS 线批前只会显示「pair failed: HTTP 429」。真展示缺口 = errText 丢 retry_after_seconds，一处修环（`f89dd51`：errText 嗅探对象上的 retry_after_seconds 追加「（约 N 秒后重试）」，keyErr title 与「发起失败」行双覆盖；httpFail Error 无该属性不双追加）。

净结果：T2（机制贯通）+ T2c（生产面展示）修的是用户事故链；T2b（浏览器/demo 线同族全扫）合法保留但**不是**事故面——三笔各有存在理由，归属必须记对。

## 根因（两层同族，第二层更贵）

**第一层（plan 选材）**：从症状关键词找机制层，未从用户操作序列端到端追到症状显现的最后一环（展示函数）。机制贯通 ≠ 展示贯通：C-12 只接了 SessionCard/sendStart 面，pair 发起 catch 的 errText/keyErrorFace 面漏接。

**第二层（纠偏相位，新事实）**：执行中复量纠偏本身犯了同族错——拿着「rest.ts 不读体」的真发现，跳过双形态分支核查直接归因「用户路径 = TS 层」。**症状文案逐字是路径指纹**这一判别器被忽视：「rate limit exceeded」（信封 message）vs「HTTP 429」（TS 拼串）一比对即可定链，零成本。

**结构面**：工序 4 彩排（confusion-hunt 只读 plan）抓不到 plan 外事实层漏锚——两次都没抓到；抓获它的是批级 review 轴一（Spec 合规轴吃症状归属与契约消费点核对）。彩排盲区 ≠ 无门，批级 review 是事实层锚定的最后防线。

## 纪律（症状类修复 plan 选材三问，修订版）

凡「用户看到 X 没有 Y」类症状修复任务，选材第一步不是找机制层，而是：

1. **X 的逐字字符串在哪个函数产出？**——症状文案逐字是路径判别器：哪条链能产出该文案，事故就在哪条链（信封 message vs 本地拼串 vs 框架默认，逐字比对零成本定链）。
2. **该机制有几条链/几种形态？**（TS fetch + Rust invoke；浏览器态 + 壳内态；demo 线 + 真线）——**双形态代码沿生产形态分支追**（isTauri 真值侧），逐链核对症状同形性；契约矩阵消费点必须含「用户眼睛前面那个展示函数」，不许停在 store/机制层。
3. **修完后用户那条链上症状文案长什么样？**——写到契约矩阵消费点，防「机制修了、展示面没接上」（本批 T2 形态）。

纠偏/复量时同样适用：发现新事实 ≠ 归因成立，先把新事实放回用户路径上验证再改 plan。

## 副件：format:check 潜伏债的任务级收窄判例

T1 执行中发现 main 上 7 文件 `npm run format:check` 红、但与 main 逐字节一致（无 diff 的潜伏债，prettier 3.9.9 口径漂移）。裁定：**任务级 format:check 收窄为本任务触碰文件**（`npx prettier --check <files>`），存量债登 TODO 归批3 集中漂洗。收窄的两层理由：① 防本批任务被无关存量红阻塞/交叉污染；② 7 文件内含本批 T2/T4 的逐字锚点（如 App.tsx:240），现在漂洗会漂走锚点。判例约束：收窄只对「与 main 逐字节一致的存量红」合法，本任务新增红必须修。

## 平台级回写注册（待批级收尾执行）

「选材三问」对 plan-forge 工序 1（选材）清单平台级可复用 → 批级收尾时向 `F:\workspaces\caliber-suite` 的 plan-forge/checklists.md 回写一条（带本实证出处）；改源后须卸载+重装插件生效，批执行中不动插件安装态。「彩排盲区由批级 review 兜底」事实同步供 ritual Step 1 清单评估。

## 实证

- 三 commit：`8f20929`（T2 机制贯通）/ `bbef867`（T2b TS 线同族全扫，非事故面）/ `f89dd51`（T2c 生产面展示修环，review P1）
- 路径指纹：TODO 症状原话「rate limit exceeded」= 信封 message（CmdError 链独有）；TS 线批前文案 =「pair failed: HTTP 429」
- 双形态分支点：SendScreen.tsx :179-180 / :368-382；壳内 apiFetch 必挂注记 :363-364
- 修环面：SendScreen.tsx errText（嗅探 retry_after_seconds 追加后缀，双展示面覆盖）
- review 报告：批级双轴（轴一 5/5 PASS，轴二 WARNING 1×P1+1×P2 → 本文件即 P2 修环）
- 同族前科：2026-09-28-bundle-first-real-acceptance-lessons.md 共性根因 #2
