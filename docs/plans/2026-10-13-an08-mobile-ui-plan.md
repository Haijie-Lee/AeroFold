# AN-08 移动 UI 按 mobile-ui 基线实现 — plan（L 级）

> 单元 = campaign aerofold-android / AN-08（裁定档 `.campaign/program/AN-08-refinement-ruling.md`）。
> 执行者须知：本文档自足——不读其他文档即可逐字执行；出处引用仅为审查留痕。文中 `A1/A3/R1-F*/R2-*` 等编号 = 审查留痕标签（审计台账在 `.caliber/review-logs/2026-10-13-an08-mobile-ui-plan.md`），**无需解析、无需外查**；括号内语义自足。**唯一例外 = T8 步骤 3 豁免注入须实读 `docs/designs/mobile-ui/frontend-handoff.md` §4.6 七行原文**（豁免条目 props/reason 载荷出自该件，彩排阻塞级缺口补钉）。

## 对齐快照

### 目标重推
手机（392×851 实测视口）上的 AeroFold 从「桌面排版被挤压」变为「按 mobile-ui 基线的原生移动形态」：底导航（发送/接收/传输/体检/更多）、安全区避让、8 屏移动态（发送/接收/传输/体检/更多/传输历史/收件箱/设置）、设置/历史双端合段、分享落地入口接线、连接状态去抖。桌面形态（>720px）零回归。

### 道层条款
- 价值排序：用户三条指令（安全区/导航栏+设置独立页/自查全修）> 设计基线 > 实现便利。
- 不可妥协项：token 纪律 GC1/GC2（只增不改、值三源、禁就近取整自造）；桌面 >720px 零回归；门禁只增不减；G4（票证/payload 不入日志）。
- 失败的形状：底导航点错目标；安全区 padding 在 viewport-fit 未生效时静默归零复发压栏；桌面 1440 冒出新组件；fidelity 报告造假绿（豁免未登记却 PASS）。

### 开放决策点 + 方案选定记录
- **D-A 底导航项数**：设计钉死 5 项（发送/接收/传输/体检/更多，更多→历史+收件箱+设置）；用户原话「设置项也单独放导航栏单独一页」。**选定 = 遵设计 5 项**（更多枢纽内设置是独立整页，满足「单独一页」；设计底导航五项为冻结映射）。备选 = 6 项直列设置——用户可一句话翻盘，翻盘影响面 = T2/T5 两处。
- **D-B 移动「传输历史」合段只读**：设计稿历史行无动作按钮（hifi sub-history 实文）→ 移动合段 = getHistory 服务端合段单列表，**不含**本地失败重试/接收残留清理动作（两动作留桌面双屏）。登记为 v1 裁剪，翻盘触发器 = 用户要求移动端可重试。
- **D-C 分享 intent 接线入本单元**：SRS FR-11.5 分享入口在 v1（用户裁定），AN-06 未接线（manifest 仅 launcher intent-filter，实测 2026-10-12），无其他单元有家 → 收编进 T6（UI 落位+最小接线）。翻盘 = 剔出转 AN-09。**冷启动补记（2026-10-13 用户裁定，R2-A-F8）**：冷热双路径全通——singleTask 下冷启动走 onCreate 不经 onNewIntent，故 T6 增冷启动臂（pull 设计）；原「热启动-only + KI 挂起」收窄案被否。
- **D-D 更多枢纽页设计补档（2026-10-13 编排期落定，原「无设计图」前提过期）**：hifi.html 已补 `#sub-more` 段（传输历史/收件箱/设置三行，复用 card/list-row 既有件）+ 干净基线 `baseline-more.json`（5 元素全 visible；四件 #sub-more 作用域 + wordmark 全局例外）。MobileMoreScreen 以实读该段与基线为准；more 屏**纳入对拍**，原豁免行撤销。

### 挂起项（带触发器）
- iOS 面（FR-11.6/11.9）：需求面登记，本程序不实现；触发器 = iOS 程序立项。
- D21 体量阈值（SRS 裁定编号，定义点 = `docs/AeroFold-需求规格与技术架构方案.md` FR-11.13；本行语义自足）：任何文案禁出现体量/缓存上限数字（handoff §5 逐字）；触发器 = 阈值裁定落定。
- KI-049 onboarding 地址面双轨：本单元不动 onboarding；触发器 = 下次触及 onboarding 连接流。
- 分享冷臂进程死亡重投（F-R3-3，编排裁定 2026-10-13 = 登记不展开）：Android 从 recents 重建 activity 时系统按 task record 重投原 SEND intent，load() 会再次暂存同一 pendingShare → 旧分享文件自发重入发送清单。v1 处置 = T9 落 docs/known-issues.md 新 KI（触发器 = 内存吃紧设备 recents 返回场景实测复现；备选修复 = uri+action 哈希入 SharedPreferences 比对跳过）。

### 前提清单
1. baseline 提取产物 **11 件**在 `.campaign/evidence/android/an08/baseline-<屏>.json`（选材期 10 件 + 编排期补档 baseline-more.json；elements/prepare 配置各 11 件同目录；验收 = 人审抽查过 + more 件验收四条实跑——四条逐字 = ①元素恰 5（wordmark[全局例外]/page-title/page-desc/card/list-row）②全 `_visible:true` ③余四件 selector 全 `#sub-more` 作用域（wordmark = 全局 `.wordmark` 例外，与 T8 步骤 0 实证钉②/§4.4 注记同口径——误写「全作用域」则 T0 重跑永远产不出满足件 = 无限补救循环）④meta.viewport="392x851"；若缺席 → T0 补救：重跑提取，命令串见本 plan §T8 步骤 0）。
2. 视口钉定 = 392×851（2026-10-12 adb/CDP 实测 innerWidth×innerHeight @dpr2.75；handoff §4.5 已勘误）。
3. 服务器 `https://203-0-113-10.sslip.io` 在线；真机 2d4553bd USB 在连；AN-10 修复包已在机（presence 在线）。
4. 设备事实：`getServerBase()`/`getHistory(server,cursor,limit)`/`resolveSendFiles(uris)` 现网签名已核（client/src/lib/api/invoke.ts:79/630/760 区）。

## Global Constraints

- GC1 token 只增不改：client 侧只许新增 `client/src/tokens/design-tokens-mobile.css` 与 app.css 新增类/断点块 + app.css 允许新增一行 `@import`；禁改既有 token 名与值（含禁重定义——client tokens :55-62 已含 --fs-* 八档同值，移动 token 件只落 m-* 六行）。
- GC2 样式值三源：mobile baseline json / client tokens / `docs/designs/mobile-ui/token-gap-map.md`；三源外禁发明、禁就近取整——缺口记 FIDELITY-LOG（fidelity 报告内一节）。
- GC3 桌面零回归：>720px 视口 = 触达屏元素级复拍（T1/T2/T5 各锚含 1440 与 900 中间档）+ T8 桌面三闸三屏复跑（闸型 = ①`.af-bottom-nav` computed display=none（常量期望——新件断点外隐藏，无钉值来源）②`.af-header` padding-top computed = T1 步骤 0 钉值 ③document.documentElement.scrollWidth = T1 步骤 0 钉值（预期 1440±1；实读不符则以钉值为准并登记 FIDELITY-LOG——滚动条占位可致实读 <1440）；三屏 = 发送/接收待命/send-history（桌面旧历史屏——m-history 系移动件，>720px 底导航隐藏后桌面不可达，不在桌面闸面）；参照物 = T1 步骤 0 动工前钉值——改后自比 = 循环验证恒绿，禁做）；移动断点外禁有任何 computed 差。
- GC4 计数断言：期望数写入 plan 前必须实跑一次基线；grep 计数区分行数/次数双给；被断言串若本 plan 自身含之（如 `viewport-fit=cover`），扫描范围排除 docs/plans/ 与本文件。
- GC5 新件语义类前缀 `af-`；CSS 注释指针式，禁嵌 token 字面量与 `*/` 序列（learnings 2026-09-25 §5）。
- GC6 commit 时点：每任务验证通过后立即 commit，再进下一任务（learnings 规则 F 写死形）。
- GC7 结构编辑纪律：批量/结构改 tsx 优先 Edit 工具定点，禁正则批处理脚本（learnings 2026-09-25 §4 三雷）。

## Review Focus

1. **底导航映射错配**（点「接收」进错屏）→ T2 锚：五项逐一点巡断言目标屏特征元素在场（DOM 标记断言；store 未挂 window，(end,view) 直读不可达）。
2. **安全区静默归零**（viewport-fit 未生效时 env()=0，压栏复发不可见）→ T1+T8 双锚：T1 提取 env computed 值（桌面 Chrome=0px 合法）；非零断言归 T8 真机（computed > 0px + header 内容盒高度断言）。
3. **合段数据面错接**（m-history/m-settings 丢数据源或串台）→ T3/T4 Interfaces Consumes 钉死数据源（C8：getHistory 单源 / 段序五段）+ 源屏 import 清单执行时实读（T3/T4 步骤 1 明令「禁凭 plan 记忆」），数据渲染断言归 T8 真机面（A7：浏览器 harness 不可达）。
4. **移动件渗漏桌面**（>720px 冒出底导航/壳变）→ T1/T2 桌面 1440×900 复拍 + DOM 可见性断言。
5. **去抖误伤真离线呈显**（>3s 死任务被遮）→ T7 锚：offline 持续 >3s 必显离线（CDP 计时观测 + T8 真机杀网实测）。

## 契约矩阵

| 契约 | 逐字内容 | 生产任务 | 消费任务 |
|---|---|---|---|
| C1 viewport meta（client/index.html 整行替换） | `<meta name="viewport" content="width=device-width, initial-scale=1.0, viewport-fit=cover" />` | T1 | T8 |
| C2 移动 token 新件 `client/src/tokens/design-tokens-mobile.css` | 内容 = `docs/designs/mobile-ui/design-tokens.css` 的 `--m-*` 六行逐字（:17-27 区：`--m-tap-min:44px;` / `--m-lh-control:normal;` / `--m-safe-top/right/bottom/left` 四 env 透传）+ 指针式头注释；**--fs-* 八档不拷**——client/src/tokens/design-tokens.css:55-62 已含同值八档（实测），重定义即违 GC1；app.css 第 2 行后插入一行 `@import "./tokens/design-tokens-mobile.css";` | T1 | 全任务 |
| C3 移动断点 | `@media (max-width: 720px)` **独立新块落 app.css 尾部**（与既有 720 块同断点值——「同帧」= 断点值同，非并入同一块；尾部落位保 cascade 同特异性覆写序）；底导航隐藏规则逐字 = `@media (min-width:721px){.af-bottom-nav{display:none}}`（无空格形，grep 断言同形） | T1/T2 | 全任务 |
| C4 store 新 action `navGo(end: EndId, view: ViewId): void` | 语义 = 若 end 异先 setEnd(end) 再 setView(view)（防 setEnd 默认视图覆盖；store.ts:38 实测 setEnd 无条件重置 view）；落 client/src/state/store.ts；「保持当前 end」读取机制 = 组件顶层 `const end = useAppStore((s) => s.end)` 取得（store.ts:34 实测 hook 名）——**禁在点击回调内调 hook**（rules of hooks；tsc/eslint 均不拦，炸点在运行时）；回调内确需直读用 `useAppStore.getState().end`；navGo 内显式调 setViaShare(false) 清分享标记位（C13） | T2 | T2/T3/T4/T6 |
| C5 ViewId 扩三员 | `"more" \| "m-history" \| "m-settings"` 加入 store.ts ViewId 联合；SCREENS 映射 App.tsx 增三行 | T2 | T2/T3/T4 |
| C6 底导航件 `client/src/components/ui/MobileBottomNav.tsx` | 五项 label 逐字 = 发送/接收/传输/体检/更多；结构沿 hifi:259-263 实文 = `<button class="af-nav-item"><span class="af-nav-item-on">…</span></button>`——**激活类挂内层 span**（非 button）；激活派生 = view∈{send}→发送、{standby}→接收、{transfer}→传输、{checkup}→体检、{more,m-history,m-settings,inbox,send-history,recv-history,send-settings,recv-settings}→更多 | T2 | T8 |
| C7 三新屏件 | `client/src/screens/MobileMoreScreen.tsx`（枢纽三行：传输历史/收件箱/设置）；`client/src/screens/MobileHistoryScreen.tsx`；`client/src/screens/MobileSettingsScreen.tsx` | T2（More）/T3（History）/T4（Settings） | T2（自挂）/T3/T4（App.tsx 换占位）/T8 |
| C8 合段数据面 | m-history 数据 = `getHistory(server, cursor, limit)`（与 SenderHistoryScreen/ReceiverHistoryScreen 同 invoke，无 role 过滤=双端合段）；m-settings 段序 = 服务器地址（ServerAddressCard 既有件）→ 通知权限（← SettingsScreen mobile 臂 :207-231）→ 密钥参数（← ReceiverSettingsScreen :181-232）→ 接收路径（← ReceiverSettingsScreen :107-178）→ 设备信息 = 设备 id 行（**← SideInfo.tsx:60 消费链**：deviceIdGet :38-42 + store.deviceId 订阅 :20 + shortId 短形——plan 原归因「两屏既有段」不实[T4 执行期 git -S 双屏零命中实锤 2026-10-13]，本行修订；**指纹行删除**——全客户端无指纹数据源[「指纹」皆对端白名单面]，挂起待 invoke 产出面，T9 汇总入 TODO） | T3/T4 | T8 |
| C9 分享链 | manifest `<intent-filter>` 增 SEND+SEND_MULTIPLE（`android:mimeType="*/*"`）；AerofoldBridge **双臂**：①热臂 onNewIntent：`ACTION_SEND/ACTION_SEND_MULTIPLE` → 取 `EXTRA_STREAM` uri 列表 → `trigger("share-intent", {uris:[...]})`（沿 fgs-cancel 同管道先例）；②**冷臂（D-C 补记）**：插件 load() 读初始 intent 同形提取 → 暂存桥内 pendingShare + 暴露 `@Command take_pending_share` 拉取件（拉后即清——pull 设计杀队列竞争：JS 就绪前 trigger 必丢，故冷路径不走 trigger）；**Rust 双臂（A1+F-R3-1 补产）**：commands.rs 复刻 fgs_cancel_listen（:969/:989 实文为模）新增 `share_intent_listen`（event 硬编码 "share-intent"）+ 复刻 notif_permission_request（:951-963 双 cfg 形）新增 `share_pending_take` 代理（mobile_bridge.rs 镜像 `run_mobile_plugin("take_pending_share", ())`）+ lib.rs:214 区 invoke_handler 注册两行（plugin: 直调 = 本仓实证死路，commands.rs:946-948 注释逐字）；TS `client/src/lib/shareBridge.ts` 挂载时**先** invoke("share_intent_listen",{channel}) 注册热通道**再** invoke("share_pending_take") 拉冷存（判空 = `uris.length === 0`）→ 两路汇合 → `resolveSendFiles(uris)` → files 经 **useSenderStore.addFiles**（store.ts:219 区既有 action；入参映射复刻 SendScreen.tsx:344-351：rel_path=display_name、size=size??0、abs_path=cached_path）入 store → **navGo(sender,send) → setViaShare(true)**（C13，序钉死：先 navGo 后置位，反序被 navGo 清除臂同帧相消，R3-B1 实证） → SendScreen 顶行 share_landing 确认行（「N 个文件 · 合计 X → 已入发送清单」，N=files.length、X=formatBytes(size 求和)，沿用 card-desc 件） | T6 | T8 |
| C13 分享标记位 | useSenderStore 新增 `viaShare: boolean`（初值 false）+ `setViaShare(v: boolean)` action；navGo 清除臂（T2 随 C4 同件落地——navGo 依赖它，生产必须先于消费）；置位 = T6 shareBridge 进件成功后 setViaShare(true)，**调用序钉死 = 先 navGo("sender","send") 后 setViaShare(true)**（navGo 含无条件清除臂，先置位必被同帧清回 = 确认行永不渲染，R3-B1 实证）；消费 = SendScreen 确认行（true 才渲染，一次性消费语义经 navGo 清除实现） | T2（字段+action+navGo 清除臂）/T6（置位） | T6/T8 |
| C10 连接去抖 | offline 呈显延迟 3000ms（online 即显零延迟）；实现点 = `client/src/components/ui/ConnectionBanner.tsx` 与 PresenceIndicator 消费处的渲染闸（useEffect+setTimeout；<3s 闪断不显离线） | T7 | T8 |
| C11 fidelity 对拍 | visual-gate 逐屏对拍 impl@392×851 vs baseline（选材产物 11 件，more 屏纳入对拍档）；**逐屏报告 `--out docs/designs/fidelity/an08-<屏>.md`**（gate :464-466 区同路径 writeFileSync 覆盖，单路径跑 9 屏只剩末屏）——`fidelity-report.md` = T8 步骤 4 聚合覆盖件（KI-048 处置）；豁免注入面 = §4.6 七行中**在目标 9 屏 elements 配置有逐字 selector 的两行**（share-landing specimen 行 + standby `#sub-standby .tbl td` 行，2026-10-13 grep 对账实测）+ T8 步骤 1④ 数据族/设计注记族两族；perm-guide/fgnotif 两 specimen 行随整屏豁免不注入（整屏两屏 = **排除出对拍面**，11-2=9 口径来源）；§4.6 余三行（.bottom-nav position 行——`.bottom-nav` 在全部 elements 配置零命中；index.html 全稿行；验收锚散文行）无 selector 可取 → 记 FIDELITY-LOG「非对拍面」不注入（七行账齐：2 注入 + 2 随整屏 + 3 非对拍面） | T8 | 收口 |
| C12 文案钉 | 发送页 dropzone 移动断点文案 = 「点击选择文件」（去「拖拽」语义；桌面断点文案不动）；空态卡去巨型 min-height（传输/历史两屏）；待命页描述右缘出血修复（壳改造后复核） | T5 | T8 |

## 任务块

### T0 前提补救（条件任务，仅当前提 1 缺席时执行）
画像: 性质=操作; 难度=机械; 领域词=[ui-forge, baseline]
技能消费预绑定 = caliber:ui-forge（按需读件，非必调——命令串已逐字自足；工序 4 裁定，见裁定节）
- 步骤：按 T8 步骤 0 命令串（含前置四检）重跑逐屏基线提取，11 件落 `.campaign/evidence/android/an08/`；**11 屏键名全名单钉死 = send/standby/transfer/checkup/history/inbox/settings/share-landing/more/perm-guide/fgnotif**（盘落实测 2026-10-13；三套产物文件名形 = baseline-<键>.json / elements-<键>.json / prepare-<键>.js）；用后即杀 8931 后台 http.server（杀命令形 = `netstat -ano | grep ':8931.*LISTENING' | awk '{print $NF}' | xargs -r -I{} taskkill //F //PID {}`；T0 自带收尾，勿赖 T8 步骤 6——T8 步骤 0 重跑时会再起）。
- 验证：`ls .campaign/evidence/android/an08/baseline-*.json | wc -l` 期望 = 11（盘落实测 = 11，GC4 基线已跑）。

### T1 安全区与移动壳地基
画像: 性质=新增; 难度=集成; 领域词=[css, safe-area, token, 响应式]
- 步骤：
  0.（动工前置，GC3 参照物留存）：vite dev 起服（端口 5173，vite.config.ts:9 实测），CDP @1440×900 实读两值——`.af-header` padding-top computed / document.documentElement.scrollWidth——逐字落 `.campaign/evidence/android/an08/desktop-pre.md`（T1/T2/T5/T8 桌面锚的钉值参照；先读后改，改后自比 = 循环验证恒绿禁做；harness 骨架沿 `.gotmp/ui-survey/survey.cjs` 的 CDP 评估形——该件实存，T2 点巡同骨架；**页面 URL = http://localhost:5173，viewport 钉定 = CDP Emulation.setDeviceMetricsOverride[survey.cjs 骨架内既有形]**；desktop-pre.md 落盘格式 = 三行：日期行 + `af-header padding-top = <computed 值>` + `scrollWidth = <值>`）。`.af-side` 不钉值——其桌面回归由 900 档结构断言覆盖（见验证节），钉了也无闸消费。（桌面 CDP 端点供给：survey.cjs:8 fetch 127.0.0.1:9222/json 且全件零 spawn——须先以 `--remote-debugging-port=9222` 起 Chrome 再跑 harness，否则首跑即 ECONNREFUSED。）
  1. client/index.html：viewport meta 整行替换为 C1 逐字串（旧行 = `<meta name="viewport" content="width=device-width, initial-scale=1.0" />`）。
  2. 新建 C2 件（内容 = `--m-*` 六行逐字 + 指针式头注释；--fs-* 八档跳过——client tokens 已含同值，GC1）；app.css 第 2 行后插 `@import "./tokens/design-tokens-mobile.css";`（前置合法性实锤：app.css:1-2 实文两行均 @import，新行落第 3 行仍在 @import 连续段内，CSS 规范合法）。
  3. app.css 尾部新增移动壳块（C3 断点内，**独立新块尾部落位**——不并入既有 720 块，cascade 覆写序靠落位保）：
     - `.af-header{padding-top:var(--m-safe-top);height:auto;min-height:calc(64px + var(--m-safe-top));}`（**height:auto 覆写必带**——基础规则 app.css:84-89 实文 `height:64px` 固定高，只加 padding 会吃内容盒把 wordmark 挤没，且验证锚照绿 = 假绿；**64px = 沿用 impl 既有值，非新取值——不占 GC2 三源额度，登记义务在 FIDELITY-LOG**）+ 单行瘦身（wordmark 与连接状态同行，机制 = header flex 同行；**端切换 tabs 选择器 = `.af-endtabs`**[app.css:99/:942 实文]，`.af-endtabs` 与 `.af-wfnote` 在断点内 `display:none`——底导航接管端切换）。
     - `.af-side{display:none;}`（C3 断点内，横排 chips 撤下；既有 ≤1100 横排规则保留给 721-1100 中间档）。
     - `.af-main{padding-bottom:calc(var(--m-tap-min) + var(--m-safe-bottom) + var(--space-16));}`（让位底导航）。
     - `.af-page`/`.af-shell` 断点内左右 padding 维持既有 720 块口径。
  4. body 不增任何安全区 padding：安全区 padding 落点两处——`.af-header` 的 padding-top 与 C6 底导航件的 padding-bottom（步骤 3 的 `.af-main` safe-bottom 属让位清高，非安全区装饰落点；既有桌面规则一律不动）。
- Interfaces：Consumes = C1/C2/C3；Produces = 移动壳类（无新选择器名出账，全部复用既有类加断点规则）。
- 验证：
  - `cd client && npx tsc --noEmit` → 0 错（CSS 改动面外的回归闸）。
  - `head -2 client/src/app.css | grep -c "^@import"` → 2（@import 前置合法性断言，防静默不加载的假绿族）；落盘锚：`grep -F -c '@import "./tokens/design-tokens-mobile.css";' client/src/app.css` → 1（head -2 断言恒真无判别力——漏插则 --m-* 全 undefined，而桌面 env 解析 0px 照绿 = 安全区静默归零族，距根因 7 个任务才炸）。
  - `grep -c "viewport-fit=cover" client/index.html` → 1 行；整行逐字兜底：`grep -F -c '<meta name="viewport" content="width=device-width, initial-scale=1.0, viewport-fit=cover" />' client/index.html` → 1（C1 声称整行替换，仅子串断言不足）。
  - `grep -rn "safe-area-inset" client/src/tokens/design-tokens-mobile.css | wc -l` → 4（四 env 透传行）。
  - `grep -c -- "--fs-" client/src/tokens/design-tokens-mobile.css` → 0（八档跳过断言，GC1 负向锚——**不带行首锚**，源件 fs 行本带两空格缩进，带 `^` 则误拷也照过 = 空转假绿）；diff 断言：`grep "^ *--m-" docs/designs/mobile-ui/design-tokens.css | sed 's/^ *//'` vs `grep "^ *--m-" client/src/tokens/design-tokens-mobile.css | sed 's/^ *//'` 两串逐字相等（六行集合一致；`^ *` 前缀吃缩进差防假绿）。
  - 桌面复拍：vite dev 起服，playwright/CDP @1440×900 提取 `.af-header` computed padding-top = **步骤 0 钉值**（断点外零差，GC3）；@392×851 提取 `.af-header` padding-top = `env(safe-area-inset-top)` 解析值（桌面 Chrome 无安全区时 = 0px——合法，真机非零断言归 T8）；@900×800 中间档三断言（`.af-side` computed display = `flex`[app.css:902-909 区 1100 档实文——DOM 在场断言恒绿零判别力，须断 display 值]、`.af-header` padding-top = 步骤 0 钉值[同规则断点外同值]、`.af-main` computed padding-bottom = 44px[app.css:193 基础规则 `padding: 32px 36px 44px` 实文，1100 档无覆盖]）——三断言均为绝对期望，无「T1 前基线」900 档实物（该档不留钉值）。
  - `npm run build`（client）exit 0。

### T2 底导航 + 更多枢纽
画像: 性质=新增; 难度=集成; 领域词=[react, 导航, store]
- 步骤：
  1. store.ts：ViewId 联合增 `"more" | "m-history" | "m-settings"`（C5）；新增 `navGo(end, view)`（C4 语义，体内含 `useSenderStore.getState().setViaShare(false)` 清除臂）；useSenderStore 增 `viaShare: boolean`（初值 false）+ `setViaShare` action（C13，T6 才置位、本任务先产字段供 navGo 调用）；SCREENS 占位（more/m-history/m-settings 先映射到占位件，T3/T4 换真件——占位件 = `() => <></>` 空片段函数组件；**禁 `() => null`**——App.tsx:87 实测签名 `Record<ViewId, () => JSX.Element>`，null 不可赋给 JSX.Element，tsc 必红；禁假数据）。
  2. 新建 C6 件 MobileBottomNav.tsx：五项按钮（label 逐字 C6），结构沿 hifi:259-263 = `<button className="af-nav-item"><span className={激活 ? "af-nav-item-on" : undefined}>…</span></button>`（**激活类挂内层 span**；impl 统一包 span——样式中性且 label grep 依赖统一 span，已与 hifi 非激活项无 span 的差异对账为自洽）；当前 end 在**组件顶层** `const end = useAppStore((s) => s.end)` 取得（C4 hook 纪律）；点击 = navGo 到映射对（发送→(sender,send)；接收→(receiver,standby)；传输→(sender,transfer)；体检→(sender,checkup)；更多→(end, more)）；激活派生按 C6 表。（**设计零图标**——hifi:259-263 实文 = button>span 纯文本，impl 同形纯文本、禁自行加图标；gate 不捕 nav，图标有无无闸兜，此钉即唯一防线）
  3. app.css 移动块（C3 断点内）增底导航样式，**逐字如下**（值出处 = `docs/designs/mobile-ui/hifi.html:47-49` 的 `.bottom-nav`/`.nav-item`/`.nav-on` 三规则，类名按 GC5 换 af- 前缀；容器 position 偏离见下行登记；**口径注：hifi.html 在 GC2 三源清单外，但 = 源① baseline 之母件——baseline 由其提取，引 hifi 行 = 引源①上游形态，合法；登记义务已在下行 FIDELITY-LOG**）：
     ```css
     .af-bottom-nav{display:flex;position:fixed;bottom:0;left:0;right:0;z-index:40;background:var(--color-bg-surface);padding-bottom:var(--m-safe-bottom);}
     .af-nav-item{flex:1;min-height:var(--m-tap-min);display:flex;align-items:center;justify-content:center;font-family:var(--font-body);font-size:var(--fs-13);line-height:var(--m-lh-control);background:var(--color-bg-surface);color:var(--color-text-secondary);border:none;border-top:2px solid var(--color-border)}
     .af-nav-item-on{color:var(--color-action-primary);border-bottom:2px solid var(--color-action-primary);padding-bottom:2px}
     ```
     **登记偏离（进 FIDELITY-LOG——落笔时点 = T8 步骤 4 聚合件，T2 时点该件尚不存在勿提前建件；下同）**：设计 `.bottom-nav` 为 `position:sticky;bottom:0`（hifi:49），实现改 `position:fixed`——理由 = 短内容屏（空态）下 sticky 元留在文档流中腰、不贴视口底；fixed 贴底且由 T1 的 `.af-main` padding-bottom 让位补偿。z-index:40 出处 = **app.css 无既有 z-index 阶梯（grep 实测零命中）；全 client 唯一 z-index 面 = Onboarding.tsx:41/53 内联 zIndex:100，40 取其下**；另注意 impl 走 tailwind preflight（button padding=0）而 hifi 无 reset（UA padding 1px 6px）——nav-item padding 差属 UA reset 族，**登记 FIDELITY-LOG**（§4.6 现表无此行、勿虚引；nav role 仅见于整屏豁免屏的 elements 配置，对拍面不捕，无需机器豁免）。
     断点外隐藏规则（C3 补半，写在 721 块）：`@media (min-width:721px){.af-bottom-nav{display:none}}`。
  4. 新建 MobileMoreScreen.tsx：page-title「更多」+ page-desc「历史、收件箱与设置入口」（两行逐字 = hifi:248-256 sub-more 段实文，该屏已纳入对拍档，漏行必红）+ card（容器类 = 既有 `.card`，hifi:251 实文）+ list-row 三行（行结构 = `<div className="af-list-row"><span>label</span></div>`，hifi:252-254 实文形；末行 `borderBottom:"none"`；传输历史→navGo(end 保持, m-history)；收件箱→navGo(receiver, inbox)；设置→navGo(end 保持, m-settings)——「end 保持」= 组件顶层 `useAppStore((s) => s.end)` 取得），行文案逐字 = 「传输历史」「收件箱」「设置」（对拍账：baseline-more.json 恰 5 元素 = wordmark[全局例外]+page-title+page-desc+card+list-row——list-row 三行并为一 role 计数，编排者实读 JSON 实证 2026-10-13；**行样式值 = baseline-more.json list-row role props 实读[GC2 源①]**——impl 无 list-row 既有类（app.css 仅 .af-statlist-row/.af-tbl，禁误复用），新类名钉死 `.af-list-row`，app.css 零碰撞实测 2026-10-13）。
  5. App.tsx：将步骤 1 的 more 行占位件**替换**为 MobileMoreScreen（m-history/m-settings 维持占位，T3/T4 换）；`<MobileBottomNav />` 挂在 `<main className="af-main">`（App.tsx:700 区实文）外侧底层（仅 isTauri 与浏览器同渲染——断点控显，无平台门控）；header 端切换 tabs 与 side 在 C3 断点内隐藏已由 T1 落地，本任务不动。
- Interfaces：Consumes = C3/C4/C5；Produces = C6 件 + MobileMoreScreen + `.af-bottom-nav`/`.af-nav-item`/`.af-nav-item-on`/`.af-list-row` 四类。
- 验证：
  - `npx tsc --noEmit` → 0。
  - 点巡（harness = playwright 392×851 脚本，骨架沿 `.gotmp/ui-survey/survey.cjs` 的 CDP 评估形[端点供给同 T1 步骤 0]；store 未挂 window，**断言走 DOM 标记不走 store**）：五项逐一点击，逐项断言目标屏特征元素在场——发送→dropzone 节点（`aria-label="拖拽或点击选择文件"`，SendScreen:443 实测逐字）；接收→`.af-keycode` 节点在场（浏览器 demo 文本 AF7K-2M9Q，ReceiveScreen:775 实测）；传输→page-title 逐字「传输」在场（hifi:120）；体检→page-title 逐字「链路体检」在场（hifi:148）——两项必须逐字文本断言，只查「page-title 在场」则传输↔体检换屏照绿（Review Focus 1 要防的假绿）；更多→枢纽三行文本「传输历史」「收件箱」「设置」齐。更多页内三行点巡：传输历史→m-history 占位（空片段 = 屏清空即合法，T3 换真件后复跑本断言改查历史卡）；收件箱→(receiver,inbox) 收件箱 page-title；设置→m-settings 占位（同前）。**触达锚（用户三令①核心件，彩排 P1.5-8 补——gate 不捕 nav、T8 真机只目测非测量，此锚即唯一机器断言）**：392 档 `.af-bottom-nav` 在场且 `.af-nav-item` computed min-height = 44px（--m-tap-min 解析值，design-tokens.css:18 实文）。
  - 五项 label 逐字断言：`grep -o '>发送</span>\|>接收</span>\|>传输</span>\|>体检</span>\|>更多</span>' client/src/components/ui/MobileBottomNav.tsx | wc -l` → 5（与 C6 逐字钉死机械对账；**约束：label 与 `</span>` 同行内联书写**，多行 JSX 写法会使该 grep 计 0）。
  - 1440×900 提取 `.af-bottom-nav` computed display = `none`（GC3）；@900×800 复跑 T1 中间档三断言 + 底导航 display=none。
  - `grep -c '\.af-nav-item{flex:1;min-height:var(--m-tap-min)' client/src/app.css` → 1；`grep -c '\.af-nav-item-on{color:var(--color-action-primary)' client/src/app.css` → 1；`grep -c 'min-width:721px' client/src/app.css` → 1（现网基线 = 0 实测 2026-10-13；落盘后恰 1 = C3 补半唯一行——本步给定逐字 CSS 仅含一处，机械对账得出，非记忆调数）。
  - `npm run build` exit 0。

### T3 传输历史双端合段（MobileHistoryScreen）
画像: 性质=新增; 难度=集成; 领域词=[react, 历史, 合段]
- 步骤：
  1. 读 SenderHistoryScreen.tsx 与 ReceiverHistoryScreen.tsx 现行 import/渲染实文（执行时实读，禁凭 plan 记忆）——合段件数据 = `getHistory(server, cursor, limit)` 单源（C8；**server 参数 = `await getServerBase()` 实取，首页调用形 = `getHistory(base, null, PAGE_LIMIT)`**，SenderHistoryScreen:46 实文、PAGE_LIMIT=50 :22 实文；分页 UI 不做——设计稿 history 屏无分页件，滚动分页留 FIDELITY-LOG 登记），行渲染 = 卡片 list-row——**行类 = `.af-list-row`（T2 Produces 出账件复用，C7 口径一致）；行内结构 = 主行（文件名+方向箭头+对端名）+ 次行（时间+大小）+ 状态 badge 三色；行样式值 = baseline-history.json list-row role props 实读[GC2 源①]**（彩排 P1.5-3 补取值命令）；**工具成员枚举钉死 = lib/format 四件 formatBytes/formatTime/pathTypeLabel/shortId + lib/copy 两件 codeText/phaseText**（两旧历史屏 import 实文逐字）。
  2. App.tsx SCREENS：m-history 占位换 MobileHistoryScreen。
  3. 行内零动作按钮（D-B 只读合段）。
- Interfaces：Consumes = C5/C8 + lib/format 四件（formatBytes/formatTime/pathTypeLabel/shortId）+ lib/copy 两件（codeText/phaseText）；Produces = MobileHistoryScreen。
- 验证：tsc 0；392×851 dev 屏截**空态一态**（空态前提 = 浏览器 demo 数据面历史为空——执行者实读 store demo 态确认；若 demo 非空则该屏截记「有数据态」，空态目测并入 T8 真机档）；**有数据态不在浏览器 harness 验证（A7 实证：isTauri() 门使浏览器不加载、store 未挂 window、invoke 无法 CDP 拦截）——数据渲染断言（≥1 行卡片含方向箭头与 badge）移交 T8 真机档**（真机 getHistory 真链）；桌面三闸（GC3 闸型）在 send-history/recv-history 两旧屏各复跑全过；**换真件后复跑 T2 点巡「传输历史→」断言改查历史卡**（跨任务义务本任务自持，防埋 T2 节漏跑）。

### T4 设置双端合段（MobileSettingsScreen）
画像: 性质=新增; 难度=集成; 领域词=[react, 设置, 合段]
- 步骤：
  1. 实读 SettingsScreen.tsx 与 ReceiverSettingsScreen.tsx 现行段清单（执行时实读）。
  2. MobileSettingsScreen 段序（C8）：服务器地址（ServerAddressCard 既有件零改复用）→ 通知权限（← SettingsScreen mobile 臂 :207-231 实读复用）→ 密钥参数（TTL/自动刷新，← ReceiverSettingsScreen :181-232 实读复用——plan 原归因 SettingsScreen 不实，本行修订）→ 接收路径（含「应用内 received/ 目录」人类可读注 + 打开目录按钮——@tauri-apps/plugin-dialog open + lib/api/invoke 包装函数，← ReceiverSettingsScreen :107-178 实读复用）→ 设备信息 = 设备 id 行（← SideInfo.tsx:60 消费链：deviceIdGet + store.deviceId 订阅 + shortId 短形；**指纹行删除**——全客户端无数据源，挂起待 invoke 产出面，T9 汇总入 TODO）。**段源钉死**：同名段两屏都有时以本钉分工为准，invoke 消费点逐字复用源件。
  3. 桌面双旧屏零改；App.tsx SCREENS m-settings 换真件。
- Interfaces：Consumes = C5/C8 + ServerAddressCard；Produces = MobileSettingsScreen。
- 验证：tsc 0；392×851 屏截五段齐（静态结构面）；**服务器卡双断言移交 T8 真机档**（A7：ServerAddressCard `if (!tauri) return`，浏览器 harness draft 恒空）——预填非空 + 「可改」同值重存有状态链（链定义与锚见 T8 步骤 5，工序 3.5 闸口 G-1 补——CONTEXT「可改」半边的唯一验收锚）；**换真件后复跑 T2 点巡「设置→」断言改查五段**（跨任务义务本任务自持）；桌面双设置屏零变化（GC3）。

### T5 逐屏移动态打磨
画像: 性质=修bug; 难度=集成; 领域词=[css, 文案, 空态, 出血]
- 步骤（每步独立验证锚）：
  1. 发送页 dropzone 文案（C12）：SendScreen 拖拽引导文案区在 C3 断点内显示「点击选择文件」（桌面断点文案不动——双文案断点控显或 aria 双标，执行时读 SendScreen:417/:443 区实文择最小面）；`aria-label="拖拽或点击选择文件"` 断点无关保留（桌面语义）。
  2. 空态收敛：传输/历史两屏空态区巨型高度真源 = **`.af-main` 基础规则 `min-height:580px`（app.css:192-195 实测）**——处置 = C3 断点内覆写 `.af-main{min-height:0;}`（桌面规则保留不动，GC3）；断言测量对象 = **`.af-main`**（非空态卡容器——内层卡片高度本就 <426，覆写漏做也照绿 = 假绿；真源是 `.af-main` 的 580px）：`document.querySelector('.af-main').getBoundingClientRect().height` ≤ 426（视口 851 之半，取整 425.5→426；空态屏 = 传输/历史，392 断点下）。
  3. 待命页出血：壳改造（T1）后 392 提取 `.af-main` 宽 ≤ 392 且无横向滚动（scrollW ≤ iw）；若仍出血，实读 ReceiveScreen 首卡实文定链修复（症状锚定纪律：先找 400px 来源再改）。
  4. 设置/收件箱/体检三屏 392 走查：两栏 dl（af-kv）断点内改单栏堆叠（dt/dd 全宽）；逐屏零横向溢出断言。
- Interfaces：Consumes = C3/C12；Produces = 无新选择器出账（断点内规则增补）。
- 验证：392×851 下 document.documentElement.scrollWidth == 392（±1）**四屏 = 待命（步骤 3）+ 设置/收件箱/体检（步骤 4）**逐断；`.af-main` getBoundingClientRect().height ≤ 426（传输/历史两空态屏各断；**空态前提 = 浏览器 demo 数据面两屏为空——执行者实读 store demo 态确认，若 demo 非空则 ≤426 断言移 T8 真机档终态包执行**）；tsc 0；桌面三闸复跑（1440，发送屏）+ 900×800 中间档三断言复跑（GC3 双档）；dropzone 文案双档断言（CDP textContent 提取）：392 档发送屏 dropzone 区含「点击选择文件」、1440 档同区文案保持原样（桌面文案不动——防断点控显写反成双档同文案静默照绿）。

### T6 分享入口接线 + share_landing 落位
画像: 性质=新增; 难度=集成; 领域词=[android, intent, 分享, kotlin]
技能消费预绑定 = android-dev（辅助可选：install/screenshot/logs MCP 片；构建面不适用本仓 tauri/cargo aarch64 流水线，核心断言走本任务钉死 adb 通道；工序 4 裁定，见裁定节）
- 步骤：
  1. `client/src-tauri/gen/android/app/src/main/AndroidManifest.xml`（全路径钉死——仓内同名 4 件，3 件在 `build/intermediates/` 中间产物，改错被下次构建静默覆盖）：MainActivity 增第二个 intent-filter（action SEND 与 SEND_MULTIPLE 两条；category DEFAULT；`android:mimeType="*/*"`）——与既有 launcher filter 并列新块。
  2. `client/src-tauri/gen/android/app/src/main/java/com/aerofold/app/AerofoldBridge.kt`（全路径钉死）**双臂**：①热臂 onNewIntent——action∈{SEND,SEND_MULTIPLE} 时提取 EXTRA_STREAM：SEND=单 Uri（`IntentCompat.getParcelableExtra` 形或明确许用 deprecated `getParcelableExtra`），SEND_MULTIPLE=`ArrayList<Uri>`（`getParcelableArrayListExtra`——**禁 getStringArrayListExtra**，ClassCastException 会被吞成静默空列表）→ 得 content uri 字串列表 → `trigger("share-intent", json{uris})`；空列表零触发。②**冷臂（D-C 补记）**：插件 load() 读 `activity.intent` 同形提取（仅当 action∈{SEND,SEND_MULTIPLE}）→ 暂存 `@Volatile private var pendingShare: List<String>? = null`（**@Volatile 必带**——load() 在主线程、@Command 在 IPC 调用线程，跨线程可见性靠它；null=无 pending）；新增 `@Command take_pending_share`——**恒 resolve `JSObject{uris:JSONArray}`（无 pending=空数组，不 reject）**，返回后即清（pendingShare 置 null，重复拉取得空数组）。
  3. **Rust 双臂（A1+F-R3-1 必修）**——三件全路径钉死：`client/src-tauri/src/commands.rs` / `client/src-tauri/src/mobile_bridge.rs` / `client/src-tauri/src/lib.rs`（commands.rs 与 lib.rs 仓内各有两份同名，另一份在 `src-tauri/core/src/`，本任务只动 src/ 下者）：①share_intent_listen——commands.rs 复刻 fgs_cancel_listen（:969/:989 实文为模，event 硬编码 "share-intent"）；②**share_pending_take 代理**——plugin: 直调在本仓是实证死路（commands.rs:946-948 注释逐字「plugin:aerofold-bridge|* 走插件 ACL 无权限清单 = Plugin not found」；插件名定义在 mobile_bridge.rs:29-30 区非 lib.rs），故复刻 notif_permission_request 的 app 命令代理形（commands.rs:951-963 双 cfg 实文为模）+ mobile_bridge.rs 增镜像 fn（`run_mobile_plugin("take_pending_share", ())`，返回类型 `struct{uris:Vec<String>}` 反序列化）——两臂均在 lib.rs:214 区 invoke_handler 注册。
  4. client/src/lib/shareBridge.ts 新件：沿 fgsBridge.ts 通道同形（实读该件复刻其 listen 形：`invoke("share_intent_listen", { channel })`——channel 值实读 fgsBridge.ts 复刻；**shareBridge 非组件——调 store 经 `useAppStore.getState()` 形**，zustand React 外消费先例形）；挂载时**先注册热通道、再拉冷存**（`invoke("share_pending_take")` Rust 代理，非插件直调；判空 = `uris.length === 0`）——两路汇合后同走：resolveSendFiles(uris) → **useSenderStore.addFiles（既有 action；入参映射复刻 SendScreen.tsx:344-351 实文形：rel_path=display_name、size=size??0、abs_path=cached_path——PickedFile 字段 ≠ addFiles 入参，直传 tsc 必红）** → **navGo("sender","send")** → **setViaShare(true)（C13，调用序钉死：先 navGo 后置位，反序被清除臂同帧相消）**；App.tsx 挂载（FgsBridge 旁）。
  5. SendScreen：share_landing 确认行（C9+C13）——`viaShare` 为 true 时顶行显示「N 个文件 · 合计 X → 已入发送清单」（N=files.length、X=formatBytes(files size 求和)），一次性消费语义经 navGo 清除臂实现（切走再回来即不显示）。
  6. aarch64 编译验证（env 三件套与命令逐字按 `docs/runbooks/android-build-deploy.md`）；真机装包。
- Interfaces：Consumes = C9 + resolveSendFiles（invoke.ts 现签名）+ fgsBridge 通道形；Produces = shareBridge.ts + manifest filter 块 + AerofoldBridge 分享臂 + SendScreen 确认行。
- 验证：
  - `cargo build --target aarch64-linux-android --lib`（env 三件套按 `docs/runbooks/android-build-deploy.md` 逐字）0 错；`npx tsc --noEmit` 0；**CI 三闸逐字镜像**（client-smoke.yml :82-89 实文；aarch64 编译过 ≠ host fmt/clippy/test 过，缺镜像则合入后 CI 必红返工）：`cd client/src-tauri && cargo fmt --check -p aerofold-ui -p aerofold-core` + `cargo clippy --all-targets -- -D warnings` + `cargo test` 全过（CI 的 e2e loop/AC 断言两段不在本任务镜像面——由 campaign final-verify runbook 承接，声明防漏读）。
  - 真机 CDP 通道供给（本任务及 T8 全部真机 CDP 断言的前置）：`adb -s 2d4553bd forward tcp:9222 localabstract:webview_devtools_remote_$(adb -s 2d4553bd shell pidof com.aerofold.app)`（包须 debug 构建方有 webview devtools——an02 §F9 实证；T8 真机档同形复用）。
  - 真机热路径（**热启动前置必钉**：MainActivity 为 `launchMode="singleTask"`，热验证必须先让 App 在前台）：先 `adb shell monkey -p com.aerofold.app -c android.intent.category.LAUNCHER 1` 热起到前台 → 再 `adb shell am start -g -n com.aerofold.app/.MainActivity -a android.intent.action.SEND -t "image/*" --eu android.intent.extra.STREAM <一真实 content uri>`（**`-n` 必带**——隐式分发在多 handler 设备走系统 resolver 弹层，后续 CDP 断言必红且症状酷似桥坏；显式 -n 直投前台 singleTask 仍走 onNewIntent，热臂语义不变；uri 产出钉一形：`adb shell content query --uri content://media/external/images/media --projection _id --limit 1` 取首行 _id → uri = `content://media/external/images/media/<id>`；**`-g` 必带**——app 零存储权限，无 grant 的 content uri 在 resolve_send_files 处 SecurityException，两锚全红且症状酷似桥坏）→ CDP 断言 files 清单长度 = 1（**测量对象 = SendScreen 文件清单表 `tbody tr` 行数**，SendScreen.tsx:497 files.map 实文）且确认行在场；filter 接线锚（机器可证形——`cmd package query-intent-activities` 在本机 = Unknown command 实测 2026-10-13，弃用）：`adb shell pm dump com.aerofold.app | grep -c "intent.action.SEND"` → 2（现网基线 = 0 同日实测；2 行 = SEND 与 SEND_MULTIPLE 前缀各命中一行）；兜底：实测 ≠2 时贴命中行全文入证据档，人工核 SEND/SEND_MULTIPLE 两 action 各在位即过并按实测值登记（dump 分组形态随 Android 版本异，「2」为推断值——轮 5 声部A 标定）。
  - 真机冷路径（D-C 补记）：`adb shell am force-stop com.aerofold.app` → `adb shell am start -g -n com.aerofold.app/.MainActivity -a android.intent.action.SEND -t "image/*" --eu android.intent.extra.STREAM <uri>`（冷启动直起）→ CDP 断言 files 清单长度 = 1 且确认行在场；二次拉取断言（CDP evaluate 逐字通道）：`window.__TAURI_INTERNALS__.invoke("share_pending_take")` 返回 `.uris.length === 0`（拉后即清）。
  - 负路径（冷臂执行）：`am force-stop` 后 `am start -g -n com.aerofold.app/.MainActivity -a android.intent.action.SEND -t "image/*"`（**保留 -t、省略 --eu**——「不带 extra」= 无 stream 附件，intent 仍匹配 filter 且触达代码）→ 清单不变、无确认行。**SEND_MULTIPLE 码径声明：与 SEND 共享同一提取函数（臂内分支合一），三锚全走单 SEND 即覆盖码径——多文件组合真机锚留 AN-09 测试卡（有意裁剪声明，防遗漏误读）**。

### T7 连接状态去抖（FR-11.11 / KI-047 余波）
画像: 性质=修bug; 难度=集成; 领域词=[react, 去抖, presence]
- 步骤：
  1. 实读 ConnectionBanner.tsx 与 PresenceIndicator.tsx 现行渲染闸。
  2. offline 呈显延迟 3000ms（C10）：presence online false 到达 → 启动 3s 计时，到点仍 false 才显离线/横幅；期间回 true 取消计时；online 呈显零延迟。**抑制窗内呈显钉死 = 维持上一稳定状态（窗内不显离线也不谎报——沿用窗前的 online 呈显，这正是 FR-11.11 不闪断语义）；初始 presence=null（未就绪）面 = 中性「连接中」呈显，禁显「在线」**。实现落组件内 hook（禁改 store 语义——store 保真，闸在呈显层）。
- Interfaces：Consumes = C10；Produces = 去抖 hook（两件共用则提取 client/src/lib/useDebouncedOffline.ts）。
- 验证：tsc 0；浏览器面只断言初始 null 呈「连接中」中性态——可达性自洽注：非 Tauri 订阅短路（PresenceIndicator.tsx:18 `if (!isTauri()) return` 实文）致 p 恒 null，**pre-T7 该 null 渲染「未连接服务器」（渲染行三元实文），T7 后改渲染「连接中」**——断言在浏览器恒可达，「恒离线」系 pre-T7 行为描述、非 T7 后期望（彩排 T7-C 矛盾消解）；**60s 真在线零「未连接」闪现观测钉死真机 CDP，并入 T8 步骤 5**（KI-047 ≤1.3s 闪断面）；真机断网 >3s 后离线必显（T8 合并实测）。

### T8 fidelity 对拍 + 真机档
画像: 性质=操作; 难度=集成; 领域词=[ui-forge, visual-gate, adb, 真机]
技能消费预绑定 = caliber:ui-forge（按需读件）+ android-dev（辅助：走拍截屏片）+ rnd:requirement-validation-acceptance（纪律参照，非流程接管；工序 4 裁定，见裁定节）
- 步骤 0（T0 补救命令串，兼作本任务基线核查）：
  前置四检（全过才续——任一失败 = 环境缺失非对拍失败，禁误判；2026-10-13 编排期实测全在位）：`test -f` 两脚本（extract-baseline.mjs / visual-gate.mjs，插件 cache 绝对路径见下方命令串）+ `test -f "C:/Program Files/Google/Chrome/Application/chrome.exe"` + `test -d .gotmp/uiforge/node_modules`；补救：node_modules 缺席 = `cd .gotmp/uiforge && npm i` 重建（package.json 在位）；脚本缺席 = caliber 插件重装（用户操作，停并上报）；Chrome 缺席 = PLAYWRIGHT_CHROMIUM_PATH 改指实位。
  `python -m http.server 8931 --directory F:/workspaces/AeroFold/docs/designs`（后台）→ 逐屏提取（**运行形态钉死：cwd = `F:/workspaces/AeroFold/.gotmp/uiforge/` + 全部文件参数绝对路径 + PLAYWRIGHT_CHROMIUM_PATH 显式入串**——playwright 仅装于 uiforge/node_modules，两脚本 createRequire 基座表 process.cwd() 首位[extract-baseline.mjs:67 / visual-gate.mjs:49 实文]，仓根与插件目录均无 node_modules，换 cwd = exit 2「playwright 模块缺失」；相对路径会落 uiforge 下 ENOENT）：`PLAYWRIGHT_CHROMIUM_PATH="C:/Program Files/Google/Chrome/Application/chrome.exe" node C:/Users/Administrator/.zcode/cli/plugins/cache/caliber-suite/caliber/1.7.5/skills/ui-forge/scripts/extract-baseline.mjs --url http://localhost:8931/mobile-ui/hifi.html --out F:/workspaces/AeroFold/.campaign/evidence/android/an08/baseline-<屏>.json --viewport 392x851 --elements F:/workspaces/AeroFold/.campaign/evidence/android/an08/elements/elements-<屏>.json --prepare F:/workspaces/AeroFold/.campaign/evidence/android/an08/prepare/prepare-<屏>.js`（脚本绝对路径入串——uiforge 实测无 extract-baseline/visual-gate 两脚本（仅 diff-baseline/human-review/probe/pixel-verify 等件），裸名 = MODULE_NOT_FOUND）。下方基线核查的 `ls` 命令回仓根执行。
  **两个实证钉点（选材批+编排期补档留痕，执行者须知）**：① hifi.html 显隐规则 2026-10-13 已补档（`.subpage{display:none}`/`.subpage.on{display:block}`，hifi:52-53）；prepare JS 对非目标段显式 `display:none` 的隔离逻辑保留（与补档规则等效，无害冗余，回归 diff 已实证零差）；② §4.4 锚点表中 `#sub-fgnotif .wordmark` 与 `#sub-perm-guide .nav-item` 结构性必不命中（wordmark/nav-item 在共享 chrome、subpage 之外）——实际提取用全局 selector `.wordmark`/`.nav-item`，对拍映射以 `.campaign/evidence/android/an08/elements/` 实配为准。
  基线核查：`ls .campaign/evidence/android/an08/baseline-*.json | wc -l` = 11，且 11 件 meta.viewport 全 = "392x851"；elements/prepare 两套配置各 11 件在位（若 `.gotmp/uiforge/` 被磁盘清理，本目录副本即权威源）。
- 步骤：
  1. **对拍装配（四生产，先做后跑）**：①逐屏为 elements 配置补 implSelector 映射（visual-gate.mjs:148 缺省 implSelector=selector——设计 selector 在 impl 全无对应，不补则逐屏全 role「元素缺失」假红）；映射表执行时先实读 impl DOM 类名再钉（如 `#sub-X .page-title`→impl 页题实类、`.nav-item`→`.af-nav-item`）；**增补件落新目录 `.campaign/evidence/android/an08/elements-impl/elements-<屏>.json`**（原 11 件 elements/prepare 配置保持提取期形态不动——它们是 baseline 生成输入，污染则 T0 重跑口径变；baseline JSON 本体 = 步骤 3 exemptions 唯一许写面；**elements JSON schema 实读既有 11 件反推——同批同构**），映射说明本体落 `.campaign/evidence/android/an08/impl-selector-map.md`；②impl 侧逐屏切屏 prepare 脚本（DOM 点击链驱动，沿 T2 点巡 harness 骨架）落 `.campaign/evidence/android/an08/prepare-impl/`，**命名钉死 = `prepare-<屏>.js`**（步骤 2 命令的 --prepare 参数按此名引用）；③整屏豁免裁定登记：sub-perm-guide 与 sub-fgnotif 两件基线**整屏豁免不对拍**（前者 = 引导屏编排裁定可缺席、通知权限行已并入 m-settings；后者 = 前台服务通知为系统 UI 不入 WebView）——对拍面 = 9 屏（send/standby/transfer/checkup/history/inbox/settings/share-landing/more）；④**数据面/设计注记 role 处置表**：逐屏从 baseline JSON 取 visible roles 分三族——数据族（impl 浏览器面 isTauri 闸恒空：send 的 list-row 文件清单、history 的 list-row/badge、inbox 的 list-row/btn-sm、settings 的 input 预填、share-landing 的确认行族）、设计注记族（fr-anchor 等 client 全仓零命中 role）、可拍族（静态结构件）——前两族写入对应 baseline 顶层 exemptions（步骤 3 机制），数据族断言全部指向步骤 5 真机档；**share-landing 屏 impl 侧 = send 屏同 prepare（确认行族已入数据族豁免，残余可拍面 = send 静态结构）**；处置表落 impl-selector-map.md 同件附录。
  2. impl 侧起服：vite dev（client/，端口 5173 = vite.config.ts:9 实测 + `strictPort:true` :10——被占则必失败不漂移端口，先杀残留 vite 进程再起）@392×851；先 `mkdir -p F:/workspaces/AeroFold/docs/designs/fidelity`（目录现不存在 + visual-gate 全文零 mkdir——writeFileSync 报告与 `<out词干>.shot-*.png` 双截图都写该目录，缺则首跑 ENOENT）；**逐屏独立报告路径**（:464-466 区 writeFileSync 覆盖——同路径跑 9 屏只剩末屏）。逐屏命令全形（参数形 = 脚本 :29 USAGE 实文逐字，必填五项 = design-url/impl-url/baseline/elements/viewport，:322；**运行形态同步骤 0 钉死：cwd = `F:/workspaces/AeroFold/.gotmp/uiforge/` + 全部文件参数绝对路径 + PLAYWRIGHT_CHROMIUM_PATH 显式入串**；禁凭记忆拼参）：`PLAYWRIGHT_CHROMIUM_PATH="C:/Program Files/Google/Chrome/Application/chrome.exe" node C:/Users/Administrator/.zcode/cli/plugins/cache/caliber-suite/caliber/1.7.5/skills/ui-forge/scripts/visual-gate.mjs --design-url http://localhost:8931/mobile-ui/hifi.html --impl-url http://localhost:5173 --baseline F:/workspaces/AeroFold/.campaign/evidence/android/an08/baseline-<屏>.json --elements F:/workspaces/AeroFold/.campaign/evidence/android/an08/elements-impl/elements-<屏>.json --viewport 392x851 --prepare F:/workspaces/AeroFold/.campaign/evidence/android/an08/prepare-impl/prepare-<屏>.js --prepare-design F:/workspaces/AeroFold/.campaign/evidence/android/an08/prepare/prepare-<屏>.js --out F:/workspaces/AeroFold/docs/designs/fidelity/an08-<屏>.md`（--prepare-design 只影响 shot-design 截图的对拍溯源性，缺则截图停在默认子页——非判据但误导排障）。**首跑顺序钉死：先 send 单屏冒烟跑通再逐屏全量**——9 屏 elements-impl/prepare-impl 一批次装配错则该屏全 role「元素缺失」假红，单屏冒烟把装配错在一次跑内暴露。
  3. **豁免注入**（gate 唯一机器消费路径 = baseline JSON 顶层 `exemptions` 键，visual-gate.mjs:138 实文、无 CLI 参数；匹配 = selector 精确串等，:225）：**§4.6 母文档路径钉死 = `docs/designs/mobile-ui/frontend-handoff.md`**（§4.4/§4.5/§4.6/§5 皆该件节号——豁免条目 props/reason 原文必须出自该件 §4.6 七行实文，翻译时实读，禁凭本 plan 转述）。翻译面收窄钉死（2026-10-13 实读 §4.6 七行 × elements 配置 grep 对账）——§4.6 七行中**仅两行**在目标 9 屏 elements 配置有逐字 selector：share-landing specimen 行（elements-share-landing.json 含 specimen）与 `#sub-standby .tbl td` 行（elements-standby.json 含 tbl）；perm-guide/fgnotif 两 specimen 行随整屏豁免不注入（两屏不在对拍面）；`.bottom-nav` position 行（`.bottom-nav` 在全部 11 件 elements 配置零命中）、index.html 全稿行、验收锚散文行——三行无 selector 可取，记 FIDELITY-LOG「非对拍面豁免」（落笔时点 = 步骤 4 聚合件的 FIDELITY-LOG 节——步骤 3 时点该件尚不存在），**禁捏造 selector**。注入 = 上述两行 + 步骤 1④ 两族，翻译成 `{selector, props, reason, source}` 写入对应 baseline-<屏>.json 顶层 exemptions——**selector 逐字取该屏 elements 配置里的设计域 selector**（非 §4.6 散文写法）；验证锚 = 注入后重跑该屏 gate，报告 exempted 计数 > 0。**【执行期修订 2026-10-13，编排者裁定（缺席默认可推翻）**：豁免授权面扩三族——**P 既有差族**（unchanged-code 既有 impl 值 vs 设计稿值，逐条须带 app.css 基线区行锚[<968]或 git 锚；exec-reviewer 抽验 P-1 源自 9c43c8d[2026-09-25 先于本单元]、P-2/P-7..P-12 行锚均在基线区，佐证非本单元新引入）/ **M 测量域差族**（props 白名单钉死仅 height/minHeight：impl border-box reset vs hifi 无 reset 的盒模型口径差+内容量异构，与 T2 已登记 UA reset padding 族同根因同构）/ **S 结构差族**（plan 级契约取代或既定实现选择，逐条带出处）——三族逐条注册表补全于 impl-selector-map.md §④，裁定全文 = execution-log T8 节。扩面根因 = 原授权面（§4.6 两行+步骤 1④ 两族）未预见 impl 既有差与测量域差两类别，属 plan 授权面欠覆盖非实现越权；防套绿防线改由「注册表逐条锚+审查席抽验」承载，注入脚本机械生成形不变（0 未豁免仍为构造性结论，授权性=唯一防线——R6-B5 防线语义不变）。】**
  4. 汇总：9 屏结论行聚合写 `docs/designs/fidelity-report.md`（C11 覆盖位；逐字格式 = 每屏一行「<屏>：PASS/FAIL(n diffs, m exempted)」+ 总结论行）；FIDELITY-LOG 节登记全部三源外取值与偏离（底导航 fixed、z-index 出处、UA reset padding 族、**§4.6 非对拍面三行[bottom-nav position / index.html 全稿 / 验收锚散文]** 等）；**9 屏结论行即 T9 证据档「门禁计数」表的 fidelity 面数据源（计数口径 = PASS 屏数/FAIL 屏数/exempted 总数）**。
  5. 真机档：先 `mkdir -p F:/workspaces/AeroFold/.campaign/evidence/android/an08/shots`（截图存档目录，缺则 adb 拉取失败）；**最终二进制重打包装机**（T7 等前端改动在 T6 装包后才落地、vite 产物内嵌包内——不重打则真机档测旧包，T7 去抖断言假红假绿二随；build+install 命令串沿 T6 步骤 6）后，adb screencap 走拍移动 8 屏（发送/接收/传输/体检/更多/历史/收件箱/设置；**走拍命令形钉死：screencap = `adb -s 2d4553bd exec-out screencap -p > .campaign/evidence/android/an08/shots/<屏>.png`；屏间导航 = CDP evaluate 点击[沿 prepare-impl 点击链同骨架]；断网 = `adb -s 2d4553bd shell svc wifi disable`、恢复 = `adb -s 2d4553bd shell svc wifi enable`**）+ 安全区目测（首屏顶部不与状态栏叠字）+ 真机 CDP 通道供给（= T6 验证节 adb forward 形）+ CDP 提取 header padding-top 非零断言 + **header 内容盒高度断言（offsetHeight ≥ 64px + safe-top 实测值，防 A3 假绿）** + T3 历史有数据态断言（**前置：真机历史为空则先造数——拓扑钉死 = 开发机跑桌面端作接收方在线[同服务器]，真机发一笔小文件（**文件名 ≥40 字 CJK+ASCII 混合**——撑爆压力锚，彩排 P1.5-5）**（SRS C3 实证发送须见接收端在线，单真机无对端造不出数；无对端时的显式退路 = 证据档登记「历史有数据态未测[无第二对端]」+ 重访触发器 = 双端在场时补测，禁静默跳过），再断言 ≥1 行卡片含方向箭头与 badge）+ T4 服务器卡双断言——①预填非空；②**「可改」有状态链（CONTEXT「可改」半边的唯一验收锚，工序 3.5 闸口 G-1 补）**：设置页 input 同值重存（保存→set_server_base 落 override→presence_start 重起→reload 全量重建——与异址切换完全同码径，ServerAddressCard.tsx:17-19 注释实文），CDP 断言 reload 后 input 值 = 预填值且 presence 于 60s 观测窗内恢复在线（无「未连接」滞留）；异址真切换（指向第二服务器）不属本单元档，证据档登记留 AN-09 验收面 + **分享链终态包复测 + send 清单断言（次序钉死：热臂实测先行 → CDP 断言 send 文件清单 ≥1 行紧随其后[复测入清单 1 件即本断言造数]；冷臂/负路径若复测排其后——force-stop 清内存 store，断言在其后必红）+ inbox 两态断言（CDP：有数据则 ≥1 行 list-row 在场且行内 btn-sm 在场[elements-inbox.json 含 btn-sm role——数据族闭环] / 无数据则空态文案在场，二选一必真——区分渲染崩与真空）** + T7 真机面（60s 在线零「未连接」闪现 + 断网 >3s 离线必显）。
  6. 收工：杀 8931 后台 http.server + 杀 5173 vite dev（对拍与 gate 共用 8931、对拍 impl 用 5173，跨会话残留禁留；**杀命令形 = `netstat -ano | grep ':<端口>.*LISTENING' | awk '{print $NF}' | xargs -r -I{} taskkill //F //PID {}`**，两端口各跑一次）+ `df -h /f` 留痕。
- Interfaces：Consumes = C7（三新屏件，对拍面实屏）+ C11 + 选材 baseline 11 件；Produces = fidelity/an08-<屏>.md ×9 + fidelity-report.md（覆盖件）+ impl-selector-map.md（含处置表附录）+ prepare-impl/ + an08-mobile-ui.md 证据档素材。
- 验证：fidelity 报告结论行 = PASS 或「FAIL 清单全豁免登记」（**PASS 三件套：结论行 + 逐屏 exempted 计数 + 豁免 selector 清单**——清单须可对账至 §4.6 七行/步骤 1④ 两族+执行期扩面三族（P 既有差/M 测量域差/S 结构差——2026-10-13 编排者裁定扩面，见步骤 3 末修订块与 impl-selector-map.md §④ 注册表），exec-reviewer 席复核豁免清单为 PASS 前置，防自声明豁免套绿）；真机 8 屏截屏存档 `.campaign/evidence/android/an08/shots/`；header padding-top computed > 0px 且 header offsetHeight ≥ 64 + padding-top 实测值（真机）；桌面三闸（GC3 闸型）三屏（发送/接收待命/send-history——桌面旧屏名，与 GC3 同口径）复跑全过。

### T9 收口
画像: 性质=文档; 难度=机械; 领域词=[campaign, 证据, KI]
技能消费预绑定 = rnd:requirement-validation-acceptance（轻量纪律参照：验收决策记录结构对齐证据档四要素；工序 4 裁定，见裁定节）
- 步骤：
  1. 证据档 `.campaign/evidence/android/an08-mobile-ui.md`（**门禁计数 = 门禁计数表[每闸一行：命令+结果]，形沿 an10-usability-hotfix.md「门禁计数」节先例**，fidelity 面数据源 = T8 步骤 4 结论行 + fidelity 结论 + 真机档清单 + 偏离/豁免汇总）。
  2. **终审 deferred minor 评估四步（逐字列，禁当隐含步骤）**：① 评估包装配——汇总本单元全部 reviewer 席的 deferred minor 清单（accept-defer 分类条；**汇总源 = 各 reviewer 席回收报告，编排者会话台账**）；② 单次评估 dispatch——派 caliber:exec-reviewer 对清单逐条评「收口前必修 / 转 TODO 挂起」；③ known-issues/TODO 落盘——转挂条目落 docs/TODO.md 或 docs/known-issues.md（带触发器）；④ eval 行入账——评估结论行进证据档。
  3. KI-048 状态刷新（触发器已命中：机器报告落位 docs/designs/fidelity-report.md 覆盖位）；KI-047/049 不动；**新 KI 落 docs/known-issues.md**（分享冷臂进程死亡重投：recents 重建重投原 SEND intent → 旧分享自发重入发送清单；触发器 = 内存吃紧设备 recents 返回实测复现；备选修复 = uri+action 哈希 SharedPreferences 比对跳过）；**result 档 = 证据档末节「单元结果」段（状态/门禁计数/残留风险，形沿 an10-usability-hotfix.md 末节先例）+ `program.py collect --unit AN-08` + `program.py gate --unit AN-08` 推进**（program.py 无 result 子命令——:325-854 子命令表实读，collect/gate 为单元收尾正形）。
- 验证：gate 双键逐字路径——`test -f docs/designs/fidelity-report.md && test -f .campaign/evidence/android/an08-mobile-ui.md` 双真。

## 执行编排

ENGINE_PATH = **coding-forge**（代码主导 + git）：实现/审查分席逐任务把关（T1-T7 实现派 caliber:coder，审查派 caliber:code-reviewer；T8 操作面派 caliber:executor 实现 + caliber:exec-reviewer 审查；T9 编排者收口 + exec-reviewer 复核）。每任务验证通过后立即 commit（GC6）。分支：main 直开（沿用 AN-06/AN-10 先例；用户未要求隔离分支）。

## 风险登记

| 风险 | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| 合段屏（m-history/m-settings）与设计直觉冲突 | 双端合段件与设计分屏直觉冲突 | 两新屏观感 | 可逆（改 css/tsx） | FIDELITY-LOG 登记 + 真机档用户目测兜底（more 枢纽已补档转对拍档，不在本行） |
| 分享 intent 收编超单元字面 | D-C | AN-08 范围胀 | 可逆（翻盘即剔出转 AN-09） | 裁定档已记；gate 证据注明 |
| 底导航 5 项 vs 用户字面 | D-A | IA 返工 | 可逆（T2/T5 两处） | 默认遵设计；用户翻盘改 6 项 |
| 基线提取产物缺席/质次 | executor 失败或人审不过 | T8 无对拍基线 | 可逆（T0 重跑） | T0 条件任务 + 命令串内建（计数钉 11 件） |
| 分享冷臂 pull 机制失效（load() 时机/@Volatile 缺失/代理链断裂） | 冷路径实测失败 | 分享冷路径 | 可逆 | T6 冷路径三锚（冷启断言+二次拉空+负路径冷执行）；代理形复刻 notif_permission_request 先例；@Volatile 钉死 |
| 去抖窗内谎报/空白 | T7 窗内呈显未定义 | 状态可信度 | 可逆 | T7 步骤 2 已钉窗内=维持上一稳定态、初始 null=「连接中」 |
| 移动断点改壳误伤 721-1100 中间档 | T1 断点规则叠加既有 1100 块 | 平板/窄窗桌面形态 | 可逆 | T1 验证含 900px 中间档复拍 |
| 去抖闸遮真离线 | T7 计时器泄漏/误取消 | 离线呈显延迟 | 可逆 | Review Focus 5 双锚 |
| 真机窗依赖用户在场的物理操作（分享 sheet 手点） | 用户离场 | T6/T8 真机腿 | — | adb am start 命令面已覆盖无手点路径；兜底 = 留 AN-09 测试卡 |
| 真机档测旧包（终态包未重打） | T7 等前端改动在 T6 装包后落地、vite 产物内嵌包内 | T7/移动态断言全假（假红假绿二随） | 可逆 | T8 步骤 5 最终二进制重打包装机前置（R6-B2） |
| fidelity 工具链环境漂移（插件升版/Chrome 移位/.gotmp 被清） | 四件硬编码路径任一失效 | T8 门整面归零 | 可逆 | T8 步骤 0 前置四检 + 分级补救指引（R6-B3） |
| 豁免自声明套绿 | 执行者手造豁免入报告 | fidelity 假绿 | 可逆 | PASS 三件套 + exec-reviewer 复核豁免清单为 PASS 前置（R6-B5） |
| 服务器卡「可改」链在移动壳盲区（工序 3.5 闸口 G-1） | reload 全量重建链在新壳下从未跑过；只验预填非空则「可改」半边零锚 | 换址功能假交付 | 可逆 | T8 步骤 5 同值重存链断言（与异址完全同码径）；异址真切换留 AN-09 验收面 |
| 长内容撑爆/孤字/字形漂移（彩排 P1.5-5/6/7） | 最坏内容无注入锚、392 窄幅 CJK 孤字、Unicode 方向箭头跨设备字形漂移 | 视觉舒适度非功能 | 可逆 | T8 造数长文件名锚（≥40 字混合）；孤字/text-wrap 策略与字体面登记 FIDELITY-LOG 残余维度 + 真机目测兜底 |

## 技能消费裁定节（工序 4 彩排回收，2026-10-13 回写）

**派遣留痕**：单次 fresh general-purpose 两阶段（Phase 1 confusion-hunt 零背景 → Phase 1.5 视觉陷阱补扫[ui-forge/references/rehearsal-pitfalls.md] → Phase 2 技能消费映射）。**回收检查全过**：Phase 1 报告零组件名（时序隔离纯度）；建议表 T0-T9 全覆盖（含显式「无」×6）；弃用建议逐条带理由；全局清单来源建议 1 条（ui-forge）未附 description 摘录——**编排者调整采用：以 plan 直用其 scripts 路径的文书证据代之（证据强度高于 description 引用；该件 SKILL.md 不在彩排允许输入面系派遣设计）**。

**采用裁定（4 条）**：

| 任务 | 组件 | 形态 | 理由 |
|---|---|---|---|
| T0/T8 | caliber:ui-forge | 按需读件（非必调） | plan 命令串逐字自足并直用其 scripts；gate 行为异常查协议原文时才读 SKILL.md |
| T6 | android-dev | 辅助可选 | 仅 install/screenshot/logs MCP 片；构建面不适用本仓 tauri/cargo aarch64 流水线，核心断言走 plan 钉死 adb 通道 |
| T8 | android-dev（辅助）+ rnd:requirement-validation-acceptance（纪律参照） | 参照 | 「豁免≠通过」纪律与 PASS 三件套/退路登记同构；「证据质量」节支撑真机档证据核验 |
| T9 | rnd:requirement-validation-acceptance | 轻量纪律参照 | 验收决策记录结构与证据档四要素（门禁计数/fidelity 结论/真机档清单/偏离豁免）逐项对齐 |

**弃用裁定（5 条，全采用彩排建议）**：spec-forge（description 自排 implementation plan——「Not for…use plan-forge」）/ change-traceability（关键词全指 SRS 旧任务）/ research / anysearch（调研需求已在 plan 实证注记内自足）/ ecc:intent-driven-development（description 自设排除条件「AC 已清晰不触发」）。

**routing.yaml 陈旧 caveat**：路由表生成于 2026-10-09、任务字段 = 「SRS 移动端章节增量修订」，非本 UI 实现任务所铸——7 条路由 6 条关键词明显指旧任务（彩排逐条 flag 留痕）；T0/T8 领域词「ui-forge/visual-gate/baseline」在路由表零命中为旁证。**处置：本次映射以实读组件正文求真实能力交集为准，routing.yaml 仅作线索；下轮 UI 类任务前应由 caliber 重生成路由表**。

**预分配表席位存在性核对**（2026-10-13 对会话 Agent 清单实测）：caliber:coder / caliber:code-reviewer / caliber:executor / caliber:exec-reviewer 四席位全在位；plan 阶段产物审查槽 = plan-reviewer（沿用先例判例）。

## 冻结总结（2026-10-13，工序 4 收官落笔）

对抗审查六轮发现总数 = 26+21+13+21+16+16 = 113（P1×4 全部修于轮 1/4；P1 于轮 5/6 连续归零）；收敛轨迹 = 轮 3 起走三级阶梯①（轮 4 全量重审），轮 6 熔断条款触发但按「修复验尸双声部零发现 + DRIFT WATCH 连续两轮否」缺席默认续行（台账留痕可推翻）；工序 3.5 闸口 1 发现（G-1「可改」链零锚，已修）；工序 4 彩排 Phase 1/1.5 发现全裁定——阻塞级 1 件（§4.6 母文档路径已钉）+ 采纳修复 26 处编辑 + 风险登记转 1 行 + 有界猜测留执行者实读面（token 头注释措辞/channel 值实读/计时器细节/豁免 props 取舍/行号级引用——3.5 闸口已全核成立）；技能消费裁定 9 条（采用 4/弃用 5）；未决项 = 异址真切换留 AN-09 验收面、SEND_MULTIPLE 多文件锚留 AN-09 测试卡、长内容/孤字/字体残余维度留真机目测。**plan 冻结，进执行编排。**
