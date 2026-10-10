# AN-04 mobile-ui 设计基线仓内生成 — ML 级 plan

> 执行者契约：本 plan 是逐字执行文本。产物目录 = `docs/designs/mobile-ui/`（下称 mobile-ui/，新建）。
> 执行形态：T1–T7 全部主线程 inline（设计创作=判断类，§动态组合收回条款）；独立审查收口（visual-reviewer 视觉质量 + exec-reviewer 契约合规）。
> 值纪律：样式值出处三选一——①web-ui token 文件既有档 ②本单元 token 补档（差集 ≥2 复用回写，出处=实测先例随注）③token-gap-map 孤值登记；三源外禁发明（ui-forge §5 铁律）。
> 命令均在仓库根 `F:/workspaces/AeroFold` 下执行；计数期望值已预检（2026-10-10，本 plan 附件规格机械推得）。

## 1 方案确认记录（ML 级；阶段 1 双轨收口，缺席默认可翻盘）

**选定=镜像形态+移动增量**（挑战者方案 A 基底+主轨修正合并）：产物镜像 web-ui 收编形态（**六件=类型口径**：线框/hifi/tokens〔css+json 双载体〕/交接说明+状态机契约；**八件=文件口径**：另含 README 治理外壳与 token-gap-map 义务件），内容全做移动态；token 纯增量文件结构强制不裂系；ui-forge 义务节内置交接说明；系统 UI 三件=落地态标本非仿真。对照表全录 `.caliber/exec/2026-10-10-an04-mobile-ui-baseline/progress.md`（收敛 4/借鉴 3〔含分歧转正 1：系统 UI 标本〕/否决 4）。
**子档=ML**（设计资产无测试自证→审查兜底；产物=AN-08 绑定权威）。**挂起清单**（2026-10-10 否决，可温和复活一次）：同 DOM 复用案 B、全量独立基线、契约先行、design-in-code（重审触发器=移动批保真审查现系统性翻译偏差时议新车道，需用户裁定）。
**前提清单**：①AN-08 沿同套 React 响应式（C25 已裁定）②extract-baseline.mjs/visual-gate 消费方真实存在（ui-forge 插件在场）③web-ui 六件为参照权威（hifi class 约定源）④FR-11 五簇需求面冻结（AN-03）⑤Mi 10 Pro 视口推算值须执行期 adb 实测覆盖。

## 2 Global Constraints

- **GC1 token 不裂系=结构强制**：mobile-ui/design-tokens.css 只允许 ①`@import "../web-ui/design-tokens.css";` ②`:root{}` 内新增 `--m-*`/`--fs-*` 补档 ③既有 token 的 `var()` 引用；**禁止重新定义任何 web-ui 既有 token 名**（`--c-white`/`--c-blue`/`--c-text`/`--c-text-2`/`--c-panel`/`--c-green`/`--c-red`/`--c-border`/`--color-*`/`--fs-12..48`/`--space-*`/`--radius-*`/`--font-*`/`--lh-*`/`--shadow-*` 原名出现在定义位=FAIL）。json 同理：只增 `mobile` 段与 fs 补档键，`$extends` 指 `../web-ui/design-tokens.json`。
- **GC2 值出处三选一**：见执行者契约；差集值 ≥2 元素复用→回写 token 补档（注出处），孤值→token-gap-map.md 原样登记（禁就近取整）。
- **GC3 系统 UI 三件=落地态标本**：分享 sheet、系统权限弹窗、前台服务通知均不在 WebView DOM 内——hifi 只画「落地态」（分享后发送页清单 / 权限 pre-prompt 理由页与拒绝后应用内降级横幅 / 通知样式标本卡），标本元素带 `data-system-ui="1"` 标注并在豁免预登记登记（不走 getComputedStyle 对拍）；禁自造系统 UI 仿真样式。真机验收归属：SRS §8.3 验收 40（通知权限拒绝降级）为权限件主锚、验收 38（杀进程续传）间接背书前台服务存活；**分享 sheet 与通知样式在 §8.3 无专属验收行**——豁免表 source 值登记 `验收豁口`，验收归 AN-09 真机手工测试卡档。注意：计量确认弹窗（验收 41）是**应用内 WebView DOM 件**（`metered_awaiting_confirm` 态，sub-transfer 画之），属正常对拍对象，不在本条豁免面。
- **GC4 诚实红线**：D21 未裁定——mobile-ui/ 全目录禁出现移动体量/缓存上限数字（禁串=`GB 上限|TB|缓存上限 [0-9]`；文案只写「阈值裁定中（D21）」）；iOS 面行沿 FR-11 三口径标注「需求面·未仓内实证」。
- **GC5 逃逸词禁**：任务文本不得含「适当|视情况|必要时|类似|照做|合理|尽量|等等|按需|妥善处理」及英文等价（GC5 规则定义行自嵌豁免）。
- **GC6 覆盖硬顶**：9 屏移动态（7 段）+3 新增件标本（3 段）全落，hifi.html 与 index.html 各 10 段；缺一段=FAIL。

## 3 Review Focus（≤5；审查者先读）

1. token 结构纪律（GC1）：mobile token 文件是「引用+新增」还是「复制+改值」——后者=裂系。
2. 系统 UI 三件标本形态（GC3）：落地态+豁免登记双齐，无仿真样式。
3. 义务节可机械消费性：锚点清单/gap-map/豁免预登记三件是否逐屏逐元素落到 selector 粒度（AN-08 能否不看其他文档逐字消费）。
4. 覆盖矩阵闭合：9 屏×移动适配要点+3 新增件×FR 锚（台账草底）与产物逐条对得上。
5. 值出处链：抽 5 个样式值反查三源；孤值是否全部入 gap-map。

## 4 契约矩阵

| 契约 | 定义（字面） | 生产 | 消费 |
|---|---|---|---|
| CTR-M1 文件形态 | mobile-ui/ 八件：`README.md`（车道表 8 行，列名逐字=`文件|来源|权威车道|说明`）、`index.html`（线框）、`hifi.html`（高保真）、`design-tokens.css`、`design-tokens.json`、`frontend-handoff.md`、`state-data-contract.md`、`token-gap-map.md` | T1–T6 | T7 验证 |
| CTR-M2 段锚约定 | 两 HTML 各 10 段 `id="sub-*"`（逐字）：`sub-send`/`sub-standby`/`sub-transfer`/`sub-checkup`/`sub-history`/`sub-inbox`/`sub-settings`/`sub-share-landing`/`sub-perm-guide`/`sub-fgnotif`；结构同形 web-ui hifi 的 `.page/.subpage`+`on` class 形态（**静态稿不带 JS**：全部段纵向平铺展示，`on`=常态展示位标注，验证只认段锚） | T2/T3 | T7 |
| CTR-M3 角色锚 class | role 同名锚沿 `ui-forge references/visual-baseline-protocol.md` §3 默认 selector 表逐字——class 形 11 个：`wordmark`/`page-title`/`page-desc`/`card-title`/`card-desc`/`alert-title`/`tag`/`badge`/`btn primary`/`btn sm`/`tbl`（表格 class，th/td 为其子标签；**tbl 落位=sub-standby 槽位表**——管理型数据保留表格行形态供对拍）；标签形 1 个：`input`（`<input>` 标签本身，无 class 要求）；`end-tab`/`side-item`/`side-cap` 三 role 移动形态缺席=预期（义务行登记缺席原因）；新增移动 role 三件=`nav-item`/`sheet`/`specimen`（登记宿主=义务节锚点清单表 role 列；selector 值由执行者设计后逐字登记，登记即契约） | T2/T3 | AN-08 `--elements` |
| CTR-M4 义务节内容 | `frontend-handoff.md` 含「ui-forge 桥义务节」五件：①设计解剖三清单（组件清单=与正文②同表复用写一次；状态清单**十态**逐字=`default/hover/focus-visible/active/selected/disabled` + 列表类 `loading/empty/error/success`——沿 web-ui frontend-handoff §3 逐字〔勘误 2026-10-10：原稿漏 `success`，web-ui §3 实为 6+4=十态，exec-reviewer 复核捕获〕，逐态登记「画/不画/不适用」；动效清单 v1 仅登记不规格）②逐屏锚点元素清单表（列逐字=`屏段|role|selector|token 引用`，=baseline 映射表义务行）③视口钉定记录（393×851，标「推算，待 adb 实测」）④豁免预登记表（列逐字=`selector|prop|原因|source`；source 值域=`GC3`/`设计窄口`/`判例 2026-09-25`；行=系统 UI 三件+设计窄口形态；**设计窄口形态**=设计稿自身窄口形态特征（非实现缺陷）需豁免对拍者——如表格列逐字竖排、栏比失真、换行点敏感行高（判例=2026-09-25 保真豁免登记 6 条同类）；执行中遇到即登记，无则写「无」）⑤gap-map 指针 | T4 | AN-08 选材 |
| CTR-M5 状态机契约增章 | `state-data-contract.md` 新增「移动屏状态机契约」章，五态逐字：`share_landing`（分享落地深链入文件清单）/`permission_denied_degraded`（无横幅仍可收发，进度应用内可见）/`fg_service_notification`（持久通知=进度+取消）/`metered_awaiting_confirm`（计量暂停待确认，含预估流量）/`reconnect_debounce`（网络切换重连去抖，UI 不闪断，FR 锚=FR-11.10/FR-11.11） | T5 | AN-08 状态层 |
| CTR-M6 token 值域 | fs 全集 16 档=基础 8（12/13/14/16/18/24/36/48，web-ui 既有）+补档 8（9/10/11/15/17/22/26/30，出处=client/src/tokens/design-tokens.css:55-62 实测 2026-10-10）；触控 `--m-tap-min:44px`（出处=web-ui frontend-handoff.md:103 既有行）；安全区=env(safe-area-inset-*) 透传零发明。**刻度集枚举（T6 审计基准，逐字）**：色=primitive 9（white/blue/blueDark/text/textSecondary/panel/success/danger/border，web-ui design-tokens.json 实测 2026-10-10）；行高=tight 1.15/body 1.55；圆角=4/4/9999（control/card/pill）；间距=4/8/12/16/24/32/48；字距=**未设档**（字距实测值一律登记 gap-map） | T1 | T2/T3/T6 |
| CTR-M7 验证口径 | 计数断言=BRE/`grep -c` 行数语义；每条命令自带 `M=docs/designs/mobile-ui` 前缀或字面路径自足；零命中 grep 退出码 1=正常 | T7 | T7 |

## 5 任务块

> commit 时点：每任务验证通过后立即 commit；message 前缀 `docs(design): AN-04 T<n> —— <一句>`。

### T1 token 扩展 + README 车道表

画像: 性质=文档; 难度=判断; 领域词=[design-tokens, token 继承, 视觉契约]

步骤：
1. 建目录 `docs/designs/mobile-ui/`。
2. 写 `design-tokens.css`：首行 `@import "../web-ui/design-tokens.css";` + `:root{}` 块——**token 声明行恰两空格缩进**（验证断言依赖此形态）；内容①fs 补档 8 个（`--fs-9/10/11/15/17/22/26/30`，值 9/10/11/15/17/22/26/30px，逐个注 `/* 出处：client/src/tokens 补档先例 2026-09-25 */`）②`--m-tap-min:44px` ③`--m-safe-top/right/bottom/left:env(safe-area-inset-*)` ④设计过程中 ≥2 复用的新值随 T3/T6 回写为 `--m-*` 档。**CSS 注释纪律**：注释指针式——只写族名/出处指针，禁止在注释里枚举 token 名清单（尤其禁 `--x-*/` 形态：`*/` 会提前闭合注释致后续规则静默失效，实证 2026-09-25 learnings ui-slice §5；且注释枚举会污染 GC1/T1 计数断言）。
3. 写 `design-tokens.json`：顶层 `"$extends": "../web-ui/design-tokens.json"` + `"mobile"` 段（tapMin/safeArea/fsSupplement 与 css 同值镜像）；**不设 color/typography/spacing/radius/elevation/a11y/nudge 顶层键**（=零重定义 json 形态）。
4. 写 `README.md`：车道表——列名逐字 `| 文件 | 来源 | 权威车道 | 说明 |`，8 数据行（八件各一行）；来源列=「仓内生成 2026-10-10」；权威车道列语义沿 web-ui README 车道表（本件为仓内生成无 sha256 列）；加一段「token 纪律」引用 GC1。

Interfaces：Consumes=CTR-M6；Produces=design-tokens.css/.json+README.md。
验证期望：
- `M=docs/designs/mobile-ui && grep -c '@import "../web-ui/design-tokens.css"' "$M/design-tokens.css"` → `1`
- `M=docs/designs/mobile-ui && grep -c '^  --fs-9:' "$M/design-tokens.css"` → `1`（补档 8 个逐个 `grep -c '^  --fs-N:'` 各 1，N∈{9,10,11,15,17,22,26,30}）
- `M=docs/designs/mobile-ui && grep -cE '^  --(c-[a-z0-9-]+|color-[a-z-]+|font-[a-z-]+|lh-[a-z]+|shadow-[a-z-]+|space-[a-z0-9-]+|radius-[a-z]+|fr-[a-z]+|fs-(12|13|14|16|18|24|36|48)):' "$M/design-tokens.css"` → `0`（GC1 零重定义全族闸：c-*/color-*/font-*/lh-*/shadow-*/space-*/radius-*/fr-* 全族+fs 基础 8 名；fs 补档 8 与 `--m-*` 不在禁集；零命中 exit 1 正常）
- `M=docs/designs/mobile-ui && grep -cE '"(color|typography|spacing|radius|elevation|a11y|nudge)":' "$M/design-tokens.json"` → `0`（json 零重定义；零命中 exit 1 正常）
- `M=docs/designs/mobile-ui && grep -c '\$extends' "$M/design-tokens.json"` → `1`；`grep -c '"mobile"' "$M/design-tokens.json"` → `1`
- `python -c "import json; json.load(open('docs/designs/mobile-ui/design-tokens.json',encoding='utf-8')); print('JSON-OK')"` → `JSON-OK`（json 可解析性冒烟——`$extends` 为本仓新形态，消费语义由 R-M7 兜底）
- `M=docs/designs/mobile-ui && grep -c '^| ' "$M/README.md"` → `9`（表头 1+数据 8；分隔行 `|---|---|---|---|` 无 `| ` 前缀不计）

### T2 index.html 移动线框

画像: 性质=文档; 难度=集成; 领域词=[线框, 移动布局, 切屏]

步骤：写 `index.html`——单文件 10 段（CTR-M2 段锚逐字），`.page/.subpage`+`on` 结构同形（静态稿不带 JS，全段纵排）；粗骨架线框（灰阶框+占位符文字——**线框灰阶属豁免面**：线框稿=结构参照非视觉契约，灰阶占位值不入 gap-map，义务节豁免表记一行 source=`线框语义`），每段顶部一行段名+FR 锚注（锚值以 §9 FR 锚列为准）；3 新增件段=落地态骨架（share-landing=文件清单落位框/perm-guide=理由页+降级横幅框/fgnotif=通知标本卡框）；移动形态注记：底导航（`nav-item`×5，**映射钉死**：发送→sub-send/接收→sub-standby/传输→sub-transfer/体检→sub-checkup/更多→sub-history+sub-inbox+sub-settings；3 标本段不经导航直达，页首注「标本段」）、表格→卡片、dialog→bottom sheet。

Interfaces：Consumes=CTR-M2/M3；Produces=index.html。
验证期望：
- `M=docs/designs/mobile-ui && grep -c 'id="sub-' "$M/index.html"` → `10`
- 逐段锚 `grep -c 'id="sub-send"' "$M/index.html"` 等 10 个逐字 id 各 → `1`（命令自带 `$M/index.html` 路径，id 名沿 CTR-M2 逐字）
- `M=docs/designs/mobile-ui && grep -c 'class="nav-item"' "$M/index.html"` → `5`（底导航五项；class 串精确匹配，nav-item 不追加其他 class）

### T3 hifi.html 移动高保真（核心交付）

画像: 性质=文档; 难度=判断; 领域词=[高保真, 移动态, NHSUK, 系统 UI 标本]

步骤：写 `hifi.html`——单文件 10 段（CTR-M2），`<link rel="stylesheet" href="design-tokens.css">` 引 token（禁写死色值），自带 `<style>` 块承载布局/形态样式（样式值一律走 `var()` 引用 token；T6 差集审计对象=`<style>` 块+内联值）；内容按 **§9 覆盖矩阵**逐屏落移动态（Send=SAF 选件按钮+分享落地入口+9 文件清单纵排/Receive=TempKeyCard 大倒计时环+keycode 30px 保值+槽位卡纵排（槽位表保留 `class="tbl"` 表格行形态——CTR-M3 tbl 落位）/Transfer=SessionCard+计量确认弹窗态（WebView DOM 件）/Checkup=三层体检纵流+计量确认入口/History 双端=卡片列表/Inbox=待续收卡/Settings 双端=表单纵排）；3 新增件段按 GC3 落地态标本（`data-system-ui="1"`）；role 锚按 CTR-M3 落位（含新增 role：底导航 `nav-item`×5、bottom sheet 态 `sheet`≥1、标本容器 `specimen`×3）；每段带 FR 锚注（锚值以 §9 FR 锚列为准）；状态标本画 6 类（逐段落位，命名沿 web-ui frontend-handoff §3 十态口径）：`focus-visible`（3px 环）/`active`/`selected`/`disabled`（含原因文案）/`loading`/`error`，`hover`/`default` 不画（hover=触屏不适用、default=常态本体；义务节状态清单登记「不画」原因）；`success` 态由绿徽标承载（hifi 既有 `.badge` 成功色实例）不设独立标本，义务节登记「画」；`empty` 态仅 History/Inbox 段画，其余段义务节登记「empty=不适用」。

Interfaces：Consumes=CTR-M2/M3/M4/M6、GC3；Produces=hifi.html。
验证期望：
- `M=docs/designs/mobile-ui && grep -c 'id="sub-' "$M/hifi.html"` → `10`；10 个逐字段锚各 `grep -c 'id="sub-<名>"' "$M/hifi.html"` → `1`（id 名沿 CTR-M2 逐字）
- 12 组 role 锚逐个 `grep -c` 各 ≥1（命令自带 `"$M/hifi.html"` 路径）：class 形 11 个——`class="wordmark"`/`class="page-title"`/`class="page-desc"`/`class="card-title"`/`class="card-desc"`/`class="alert-title"`/`class="tag"`/`class="badge"`/`class="btn primary"`/`class="btn sm"`/`class="tbl"`（各 ≥1）；标签形 1 个——`<input`（≥1）
- 新增 role 三件：`grep -c 'class="nav-item"' "$M/hifi.html"` → `5`；`grep -c 'class="sheet"' "$M/hifi.html"` → `≥1`；`grep -c 'class="specimen"' "$M/hifi.html"` → `3`（三标本容器各一）
- `M=docs/designs/mobile-ui && grep -c 'data-system-ui="1"' "$M/hifi.html"` → `3`（三标本各一）
- `M=docs/designs/mobile-ui && grep -c 'design-tokens.css' "$M/hifi.html"` → `≥1`（link 引用在场——防禁色值断言 vacuous PASS）
- `M=docs/designs/mobile-ui && grep -cE '#[0-9A-Fa-f]{6}' "$M/hifi.html"` → `0`（禁写死色值；零命中 exit 1 正常）

### T4 frontend-handoff.md 交接说明+ui-forge 桥义务节

画像: 性质=文档; 难度=判断; 领域词=[交接说明, 义务行, 状态清单]

步骤：写 `frontend-handoff.md`——①头部（面向 Android v1/iOS 需求面移动端前端实现、token 纪律指针）②组件清单（移动形态×FR 锚，**§9 覆盖矩阵全 10 行**逐行落；sub-share-landing 与 sub-fgnotif 两行带 iOS-面注：`[iOS-面]` 对照 FR-11.6/FR-11.9「需求面·未仓内实证」）③交互六态移动增补（触屏无 hover、44px 触控、focus-visible 3px 环沿 web-ui）④**ui-forge 桥义务节**（CTR-M4 五件逐件落，三清单标题逐字=`组件清单`/`状态清单`/`动效清单`）：三清单（组件=与②同表复用；状态十态覆盖登记〔勘误 2026-10-10 同 CTR-M4：补 success 行〕；动效 v1 仅登记）、逐屏锚点元素清单表（列=`屏段|role|selector|token 引用`，=baseline 映射表义务行）、视口钉定记录（**模板行逐字**：`视口钉定：393×851（推算，待 adb 实测）`）、豁免预登记表（系统 UI 三件+设计窄口形态+线框灰阶，列=`selector|prop|原因|source`）、gap-map 指针（指 `token-gap-map.md`）⑤诚实文案节（D21 阈值裁定中禁编数字、计量确认显式、权限拒绝降级完整）。

Interfaces：Consumes=CTR-M4；Produces=frontend-handoff.md。
验证期望：
- `M=docs/designs/mobile-ui && grep -c 'ui-forge 桥义务节' "$M/frontend-handoff.md"` → `1`
- `M=docs/designs/mobile-ui && grep -c '^| sub-' "$M/frontend-handoff.md"` → `≥10`（锚点清单表 ≥10 段覆盖行）
- `M=docs/designs/mobile-ui && grep -c '视口钉定：393×851（推算，待 adb 实测）' "$M/frontend-handoff.md"` → `1`（模板行整行单断言，数值与标注同串）
- `M=docs/designs/mobile-ui && grep -c 'data-system-ui' "$M/frontend-handoff.md"` → `≥3`（豁免预登记三件各一行）
- `M=docs/designs/mobile-ui && grep -c '阈值裁定中' "$M/frontend-handoff.md"` → `≥1`（诚实文案）
- 三清单+gap-map 指针存在性（F 面）：`grep -c '组件清单'` → `≥1`、`grep -c '状态清单'` → `≥1`、`grep -c '动效清单'` → `≥1`、`grep -c 'token-gap-map.md'` → `≥1`（命令均自带 `"$M/frontend-handoff.md"` 路径）
- iOS 面标注（GC4 落点）：`grep -c -F '[iOS-面]' "$M/frontend-handoff.md"` → `2`（sub-share-landing/sub-fgnotif 两行）；`grep -c '需求面·未仓内实证' "$M/frontend-handoff.md"` → `≥2`

### T5 state-data-contract.md 移动屏状态机契约

画像: 性质=文档; 难度=集成; 领域词=[状态机, 移动态, 数据契约]

步骤：写 `state-data-contract.md`——头部指针（派生视图语义沿 web-ui 同件；接口权威=API 契约 v1.0〔`.campaign/evidence/m0/u02-api-contract.md`〕、状态语义=SRS §5.4+FR-11〔`docs/AeroFold-需求规格与技术架构方案.md`〕——指针文字写路径，不复制内容）+「移动屏状态机契约」章：五态逐字（CTR-M5）每态一行（状态|语义|进入条件|UI 呈现|FR 锚）+系统 UI 三件的事件映射行（分享落地=SEND intent→`share_landing`；权限拒绝→`permission_denied_degraded`；前台服务通知=`fg_service_notification` 绑定 transferring/paused）。

Interfaces：Consumes=CTR-M5；Produces=state-data-contract.md。
验证期望：
- `M=docs/designs/mobile-ui && grep -c '移动屏状态机契约' "$M/state-data-contract.md"` → `1`
- 五态键逐字 `grep -c` 各 → `≥1`（命令均自带 `"$M/state-data-contract.md"` 路径；`share_landing`/`permission_denied_degraded`/`fg_service_notification`/`metered_awaiting_confirm`/`reconnect_debounce`——键可在五态表行与事件映射行重复出现，故取存在性非恰一行）

### T6 token-gap-map.md + 差集审计闭环

画像: 性质=文档; 难度=判断; 领域词=[差集审计, gap-map, 值出处]

步骤：写 `token-gap-map.md`——①表头列=`屏段|selector|属性|设计值|处置`（处置值域=`补档已回写`/`孤值登记`）②差集审计方法（逐字）：枚举 hifi.html 与 index.html 内全部样式值（`<style>` 块声明值+元素内联值），逐个比对刻度集（色=primitive 9 色〔CTR-M6 枚举〕、字号=fs 16 档、行高=tight/body、圆角=control/card/pill、间距=space 档、触控=tap-min、**字距=无刻度——字距实测值一律登记本表**）；命中刻度集=跳过；差集值被 ≥2 个元素复用→回写 T1 token 文件为 `--m-*` 档并在本表记「补档已回写」；孤值→原样登记禁规整；**豁免面**：index.html 线框灰阶占位不入本表（T2 豁免行）③审计记录节固定行两条：「值族审计：色/字号/行高/圆角/字距/间距/触控 七族全过」+「差集统计：登记 N 行；补档回写 M 项」（N/M 实测数，0 亦写 0）。

Interfaces：Consumes=CTR-M6/GC2；Produces=token-gap-map.md（T1 回写并行）。
验证期望：
- `M=docs/designs/mobile-ui && grep -c '^| 屏段 | selector | 属性 | 设计值 | 处置 |' "$M/token-gap-map.md"` → `1`（表头逐字）
- `M=docs/designs/mobile-ui && grep -c '七族全过' "$M/token-gap-map.md"` → `1`（审计记录节固定行：「值族审计：色/字号/行高/圆角/字距/间距/触控 七族全过」）
- `M=docs/designs/mobile-ui && grep -c '差集统计' "$M/token-gap-map.md"` → `1`（固定统计行：「差集统计：登记 N 行；补档回写 M 项」——N/M 为实测数，0 亦写 0；登记表数据行数不设断言）

### T7 全局验证 + 证据 + result

画像: 性质=文档; 难度=判断; 领域词=[验证, 证据, 追溯]

步骤：
1. 复跑 T1–T6 全部验证期望（逐条独立执行，含 ≥ 形态展开核对）。
2. 覆盖矩阵闭合核对：**§9 覆盖矩阵全 10 行** ↔ 产物逐条勾对（表格式记录进证据件）。
3. GC4 禁串扫描：`grep -rnE 'GB 上限|TB|缓存上限 [0-9]' docs/designs/mobile-ui/` → 0 行（模式与 GC4 禁串逐字一致；零命中 exit 1 正常）。
4. HTML 结构冒烟：4a 将下方脚本块**原样**写入 `.caliber/exec/2026-10-10-an04-mobile-ui-baseline/html_balance.py`（文件写入工具落盘，不经 heredoc）；4b 执行 `python .caliber/exec/2026-10-10-an04-mobile-ui-baseline/html_balance.py docs/designs/mobile-ui/index.html docs/designs/mobile-ui/hifi.html` → 恰两行 `HTML-BALANCE PASS`：

```
import sys
from html.parser import HTMLParser
VOID = {'input','br','img','meta','link','hr','source','area','base','col','embed','track','wbr'}
class P(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack = []
        self.bad = []
    def handle_starttag(self, tag, attrs):
        if tag not in VOID:
            self.stack.append(tag)
    def handle_endtag(self, tag):
        if tag in VOID:
            return
        if self.stack and self.stack[-1] == tag:
            self.stack.pop()
        else:
            self.bad.append(tag)
for f in sys.argv[1:]:
    p = P()
    p.feed(open(f, encoding='utf-8').read())
    ok = (not p.stack) and (not p.bad)
    print(f, 'HTML-BALANCE', 'PASS' if ok else 'FAIL stack=%r bad=%r' % (p.stack, p.bad))
```
5. 证据落盘：先 `mkdir -p .campaign/evidence/android .campaign/program`，再写 `.campaign/evidence/android/an04-mobile-ui-baseline.md`（**gate 锚**）——G1-G6 计分板（**映射钉死**：G1=GC1 零重定义〔T1 两条零命中断言〕/G2=值出处三源闭环〔T6 审计记录〕/G3=系统 UI 标本+豁免双齐〔T3 data-system-ui=3 + T4 豁免表 ≥3〕/G4=诚实红线零数字〔步骤 3 + iOS 标注断言〕/G5=覆盖闭合〔步骤 2 十行勾对〕/G6=义务节五件齐〔T4 三清单+锚点表+视口行+豁免表+gap-map 指针七断言〕）+ 视觉/契约审查回执摘要（**审查机制钉死**：T6 完成后、T7 复跑前，编排者派 visual-reviewer（视觉质量）+ exec-reviewer（契约合规）双席全产物审查，回执摘要随计分板落档——inline 收回不等于免审）+ 缺席默认清单（可翻盘标注）。
6. result 五行：`.campaign/program/AN-04-result.md`（verdict/结论/证据/实测/ruling；open_questions 第六行 ≤3）。
7. commit：`docs(design): AN-04 T7 —— 收口（证据+result 归 .campaign 不入 git）`——八件已逐任务 commit、证据/result 不入 git，本 commit 为收口痕：`git commit --allow-empty -m "<上述 message>"`（预检裁定：T7 无 git 可载内容，空 commit 为收口语义；工作树若现计划外未提交件则含之并不加 --allow-empty）。

Interfaces：Consumes=CTR-M1..M7；Produces=证据件+result。
验证期望：
- `test -s .campaign/evidence/android/an04-mobile-ui-baseline.md && echo OK` → `OK`
- `test -s .campaign/program/AN-04-result.md && echo OK` → `OK`
- 步骤 1–4 逐条输出记录进证据件 G1–G6

## 6 执行编排预分配表（exec-forge 路径；阶段 4 入口确认对象）

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 注入档 | 领域组件（预绑定） |
|---|---|---|---|---|---|---|---|
| T1 | 文档 | 判断 | inline | 主线程 | exec-reviewer | 无 | 无（设计提取弃用：值纪律已由 GC2+ui-forge 铁律自足） |
| T2 | 文档 | 集成 | inline | 主线程 | exec-reviewer | 无 | product-design:mobile页面设计（**只读参照限**：导航选型/质量标准/红线节；禁跑 4-step 管线与链路产物） |
| T3 | 文档 | 判断 | inline | 主线程 | visual-reviewer+exec-reviewer | 无 | product-design:mobile页面设计（同上参照限）+ product-design:设计走查（借清单 3.4 色值/5 异常态/8 触屏反馈类；禁跑管线） |
| T4 | 文档 | 判断 | inline | 主线程 | exec-reviewer | 无 | （ui-forge 义务节=inline 参照 `references/visual-baseline-protocol.md`，非注入） |
| T5 | 文档 | 集成 | inline | 主线程 | exec-reviewer | 无 | 无 |
| T6 | 文档 | 判断 | inline | 主线程 | exec-reviewer | 无 | 无（设计提取弃用降级：usage_count 同构思想已内联 T6 方法②） |
| T7 | 文档 | 判断 | inline | 主线程 | exec-reviewer | 无 | 无 |

- 执行序=T1→T2→T3→T4→T5→T6→T7 串行（同目录产物互引，禁并行写）。
- 每任务 commit 时点=验证通过后立即 commit。
- inline 因素=设计创作判断类（§动态组合收回条款）；收回不等于免审——审查者槽逐任务把关，T3 双审查（视觉+契约）。

## 7 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R-M1 | 视口推算 393×851 失真 | 基线 meta 错位，AN-08 对拍视口错 | git revert | 义务节标注「推算，待 adb 实测」；AN-08 选材首跑 adb 实测覆盖 |
| R-M2 | 设计者发明样式值（最大风险） | 值域漂移，AN-08 无表可咬 | 可回 | GC2 三源+T6 差集审计闭环+Review Focus 5 抽查 |
| R-M3 | 系统 UI 仿真样式混入 | 对拍假 diff 泛滥 | 可回 | GC3 标本+`data-system-ui` 标注+豁免预登记 |
| R-M4 | role class 漂移（写成新名） | extract 默认 selector 失配 | 可回 | CTR-M3 逐字+T3 验证 12 组 role 锚 grep+新增 role 三件断言 |
| R-M5 | D21 数字泄漏进文案 | 诚实红线破 | 可回 | T7 禁串扫描 |
| R-M6 | hifi 段锚多/少（合段错位） | 覆盖矩阵断链 | 可回 | CTR-M2 十锚逐字 grep 双文件 |
| R-M7 | json `$extends` 跨文件继承为本仓新形态，消费方（Style Dictionary/Tailwind 管线）不解析 | AN-08 工程化取 token 时继承链断 | 可回 | T1 json 可解析性冒烟（JSON-OK）；若 AN-08 消费方实证不解析 `$extends` → 降级为内联镜像+注释指针（值同源不裂系不变） |

## 8 技能消费裁定（工序 4 彩排 Phase 2 回写，2026-10-10）

| 任务 | 彩排建议 | 裁定 | 理由 |
|---|---|---|---|
| T1 | 设计提取→无（弃用建议） | **弃用** | 其正文=三模式抽取管线（designlang CLI/AST）与 spark-output/ 产物红线，与 T1 逐字转写形态直接冲突；值出处纪律由 GC2+ui-forge 铁律②完整承载 |
| T2 | mobile页面设计（只读参照） | **采用（限参照）** | description 真交集=「TabBar 导航骨架/权限引导流程/导航模式选型：底部 tab（≤5）/权限请求前有自定义说明页」；但其 4-step 管线强制产物（spark-output/context、React codegen、逐步 AskUserQuestion）与 inline 逐字执行冲突——只读导航选型/质量标准/红线节 |
| T3 | mobile页面设计+设计走查（只读参照） | **采用（限参照）** | check description 交集=「完成后交付前自检，逐项发现问题」；借 3.4（裸色值检查）/5（异常态）/8（触屏反馈）三类清单；其 check.json/链路面产物与审查者槽冲突——只借清单 |
| T4 | ui-forge inline 参照 | **采用** | 义务节五件=ui-forge artifact 概念逐一对齐（道层②值必有出处③豁免必登记）；其「Not for design creation」边界与 T4 消费基线生产协议（非创作）相容；执行期读 `references/visual-baseline-protocol.md`（§3 role 表/§5 铁律在 references 不在 SKILL 正文） |
| T5 | 无 | **无** | 五态语义已内联 CTR-M5，纯契约文档 |
| T6 | 设计提取（弱参照） | **弃用降级** | usage_count≥2 收录思想已内联 T6 方法②（≥2 复用回写/孤值登记）；不调用 |
| T7 | 无 | **无** | grep/python 断言+证据归档；visual-gate.mjs 属 AN-08 对拍门勿在此调用 |

总结行：彩排发现数=Phase 1 四类点位 25+（内部不一致 6 全修/未定义对象 5 全补/步骤缺失 4 全补/隐含格式约束全钉）+ Phase 2 映射裁定 7；修复分级=字面级补全（零 WHAT 变更，无结构级）；预绑定 7 行回写 §6；路由表状态=routing.yaml 系 AN-03 任务装配零命中本任务（沿用裁定确认，未命中走全局默认）；未决项=NO UNRESOLVED。

## 9 覆盖矩阵（T2/T3/T4/T7 消费基准；自足于本 plan）

| 屏段（id） | 覆盖屏（client/src/screens/） | 移动适配要点 | FR 锚 |
|---|---|---|---|
| sub-send | SendScreen | 拖拽→SAF 选件按钮+分享落地入口；9 文件清单纵向堆叠；KeyInput 带粘贴态（扫码=TR-1 裁剪面，只留带外粘贴/分享链接） | FR-11.1/11.5、FR-4.x、TR-1 |
| sub-standby | ReceiveScreen | TempKeyCard 倒计时环大化（keycode 视觉锚 30px 保值）；FixedKeySlotTable→纵向卡片；AllowlistTable→卡片 | FR-3.x、C2 |
| sub-transfer | TransferScreen | SessionCard（进度/速率/链路类型）；计量确认弹窗态；前台服务通知标本交叉引用 sub-fgnotif | FR-11.7/11.12、FR-9.16、FR-8.7 |
| sub-checkup | CheckupScreen | 三层体检纵向流；计量网络下任一档显式确认+预估流量 | FR-11.12、FR-9.16 |
| sub-history | SenderHistoryScreen+ReceiverHistoryScreen（双端合段） | 表格→卡片列表；empty 态标本 | FR-5.x |
| sub-inbox | InboxScreen | 待续收残件卡片；.part 倒计时清理二次确认；empty 态标本 | FR-5.9/6.16 |
| sub-settings | SettingsScreen+ReceiverSettingsScreen（双端合段） | 表单纵向；镜像缓存路径注（app_data_dir 语义） | FR-11.3、C12 |
| sub-share-landing | （新增件）分享落地 | 系统分享 SEND/SEND_MULTIPLE→发送页文件清单落位态（GC3 标本）；**iOS-面对照=[iOS-面] FR-11.6 Share Extension「需求面·未仓内实证」** | FR-11.5（iOS 对照 FR-11.6） |
| sub-perm-guide | （新增件）权限引导 | pre-prompt 理由页+拒绝后应用内降级横幅（无横幅仍可收发）（GC3 标本） | FR-11.8/11.4 |
| sub-fgnotif | （新增件）前台服务通知 | 持久通知标本卡：进度+取消入口；无权限降级=应用内进度条（GC3 标本）；**iOS-面对照=[iOS-面] FR-11.9 后台存活差异「需求面·未仓内实证」** | FR-11.7/11.8、C24（iOS 对照 FR-11.9） |

（UI 侧 iOS-面行沿 FR-11 三口径规则标注「需求面·未仓内实证」；移动态断点/触控/安全区值入 T1 token 档。）
