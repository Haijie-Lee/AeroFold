# UI 保真还原落差：四根因与五道工序

> 来源：aerofold-ui 三屏切片保真审查（2026-09-25）。用户体感「很接近但不舒服」，
> 以 1200×860 同视口对拍 + 双侧 getComputedStyle 提取取证，证据：
> `.campaign/evidence/ui/cmp-{hifi,impl}-{send,receive,settings}.png`。
> 所有数值均为实测 computed 值，非读 CSS 源码推断。

## 何时需要

- 按视觉稿（hifi.html / 设计交付 HTML）做保真还原实现**之前**（工序 1–3 是前置门）。
- 设计 token 交接、评审「看起来差不多但说不清哪里不对」的 UI 时。
- 用 Tailwind 等带 preflight 的框架对接手写 CSS 设计稿时（行高/字体默认行为必变）。

## 一、本次四根因（实证）

### 根因 1：token 刻度表规整漂移——逐字节拷贝 token ≠ 保真

设计稿实际使用字号集含 9/10/11/15/17/22/30/64px 等「非标值」，而交接的
`design-tokens.json` 刻度只声明 `[12,13,14,16,18,24,36,48]`。实现按 token 刻度
就近取整 → **9 处字号系统性漂移**：

| 元素 | 设计实测 | 实现 | Δ |
|---|---|---|---|
| 密钥码 keycode（接收屏视觉锚点） | 30px/47 高 | 24px/37 高 | **−6px，锚点塌陷** |
| 顶栏字标 wordmark | 22px | 24px | +2 |
| 拖拽区大字 | 22px | 24px | +2 |
| 圆环小字「剩余」 | 9px | 12px | +3 |
| 顶栏端切换 tab / 侧栏项 / 告警标题 | 15px | 14px | −1 ×3 处 |
| 侧栏说明 cap / 设备指纹行 | 11px | 12px | +1 ×2 处（连锁孤字换行） |

教训：**token 文件本身可能已是设计方的 lossy 导出**；「token 逐字节拷贝」
（当时作为保真纪律写进 plan）只保证了不造新色，没保证值域完整。

### 根因 2：全局行高渗漏进控件——「不舒服但说不出在哪」的典型机制

设计稿 body `line-height:1.55`，但控件走 UA 默认 `line-height:normal`。
实现侧 Tailwind v4 preflight 对按钮/输入框置 `font:inherit` → 控件继承 1.55：

| 控件 | 设计高度 | 实现高度 | Δ |
|---|---|---|---|
| 主按钮（14px 字） | 36px | 40px | +4 |
| 文本输入框（12px 字） | 32px | 37px | +5 |
| 顶栏 tab | 39px | 42px | +3 |
| 小按钮 | 30px | 32px | +2 |

全部控件「变胖」、字形垂直位置下移，整体密度被稀释——用户无法指认单点，
但整体观感劣化。**line-height 是 reset 框架最容易改变默认行为的属性，
控件上必须显式声明，禁止依赖 UA/框架默认。**

### 根因 3：grid `1fr` 不设 `minmax(0,1fr)` 被 min-content 撑爆

接收屏 `1fr 1fr`：右卡表格 min-content ≈449px > 单轨 ≈399px → 右列挤占左列
60px（设计 420:416 → 实现 360:457），左卡「旧密钥宽限 120 s」孤字掉行。
设计稿同写法没爆只因表格 410px < 轨道 416px「刚好够」——**临界布局不是
安全布局，实现侧内容稍宽（+5px）必爆**。

### 根因 4：壳层内容锚点不随视图切换

侧栏标题硬编码「AEROFOLD · 发送端」、信息盒「角色：仅发送」，接收/设置屏
不变（设计稿接收端页为「AEROFOLD · 接收端 / 常驻待命中 / 角色：仅接收」）。
切片合并角色壳的产物，但构成接收屏语义矛盾的违和点。

### 非实现偏差的记录（防止误判）

- 固定密钥表「状态」列竖排：1200px 视口下**设计稿同样竖排**（设计预期
  视口 ≈1480 max-width，1200 是其窄口表现）；实现因行高+比例失真放大丑感。
- FR-* 溯源 chips、五合一侧栏（传输/体检/历史缺席）为切片裁定排除项。
- hifi 顶部 winbar 三点为线框稿窗户装饰，正确省略。

## 二、保真五道工序（可复用）

1. **基线提取（实现前）**：设计稿本地起服，浏览器 `getComputedStyle`
   导出关键元素 JSON 落证据目录。**禁止肉眼读 CSS 抄值**——会漏 UA 默认、
   继承链、reset 框架干预三层行为。
2. **token 差集审计**：「设计实际值集 − token 刻度集」的差集必须回写
   token 补档（或逐元素标 component-token）；**禁止就近取整**。色、字号、
   行高、圆角、字距五族全过一遍。
3. **控件行高/字体隔离**：按钮/输入/选项卡/徽章/开关等控件类显式
   `line-height`（normal 或定值）与 `font-family`，与正文解耦；写一条
   「preflight 会改控件默认」进脚手架 checklist。
4. **同视口对拍验收**：设计稿与实现同视口（含设计预期视口与实际部署
   视口两种）逐屏截图对比。验收锚点 = **控件高度、视觉锚点字号、栏比例、
   孤字换行**四项，比「整体像不像」更可操作。
5. **布局抗压测试**：grid 轨道一律 `minmax(0,1fr)`；表格/长文本/不可
   压缩内容做 min-content 爆轨推演；设计稿自身的窄口表现单独记录，
   既不误判为实现 bug，也不让实现放大它。

## 三、本次落差修复 backlog（2026-09-25 第二批已实施，机器验证见 §四）

- [x] token 补档 9/11/15/22/30 五档（或 component-token 化）+ 9 处元素回改
  （实施为 8 档补档 --fs-9/10/11/15/17/22/26/30——新页还需 10/17/26；`client/src/tokens/design-tokens.css`）
- [x] 控件类（.af-btn/.af-input/.af-endtab/.af-side-item/.af-tag/.af-badge/
      .af-switch）显式 line-height:normal
  （**实施勘误**：实际只需表单控件 .af-btn/.af-input/.af-endtab/.af-side-item——
  .af-tag/.af-badge 是 span，两侧同样继承 body 1.55，加了反而制造 diff；见 §四-2）
- [x] 接收屏 grid 改 minmax(0,1fr)；表格列宽策略（状态列 nowrap 或定宽）
  （实施为全局 .af-g2/.af-g3/.af-g4/.af-g13 栅格类轨道全 minmax(0,1fr)；状态列保持
  设计窄口换行形态、按豁免登记处理——nowrap 会横向溢出，见 §四-5）
- [x] keycode 回 30px；ring small 回 9px
- [x] 侧栏标题/信息盒随角色视图切换
  （实施为三端架构改造：store EndId + App 端切换功能化，发送/接收端各 5 子页导航、
  云端管理端独立无壳整页；非仅改标题文案）
- [x] 微差：tag radius 3px、-webkit-font-smoothing、::selection、
  复制/手动刷新按钮两行布局、接收端卡片指纹行 11px
- [x] 卡片层溢出：11 处表格加 `.af-tbl-wrap` 横向滚动兜底；补搬 hifi 两段
      @media；`.af-page` 类化（2026-09-25 晚实施，实证见 §五）
- [x] hifi 第三段 @media（640px，onboarding 专属）随引导层保真重建补搬；
      引导层四偏离登记见 U-M2-08 checklist §3-6/7/8（2026-09-26）

## 四、第二批实施的新实证（2026-09-25，三端全量对拍门 9/9 绿）

证据：`.campaign/evidence/ui/gate/`（9 视图 design 侧基线 + fidelity-report + 双侧截图；
对拍工具 = caliber-suite ui-forge visual-gate.mjs + 本仓 design-extract.mjs 驱动）。
九视图 = 发送端 send/transfer/checkup/send-history/settings + 接收端 standby/inbox/
browser/history/settings + 云端 dashboard；1200×860 视口。

### 1. 「就近取整」不止字号——border 也会被 reset 框架改写

Tailwind preflight `*{border:0 solid}` 使**零宽度边框**的 computed 串为
`0px solid …`，而设计侧 UA 初始为 `0px none …`——零宽度、视觉零差异，但
逐字串比较全量误报（首轮 9 视图 65 条 diff 中 30+ 条是它）。解法 = base 层
`*,::before,::after{border-style:none}` 复位到设计侧行为；代价是显式用
tailwind 边框宽度工具类的组件要补 `border-solid`（StatusDot 实证）。

### 2. line-height:normal 的适用面 = 表单控件，不是「看起来像控件的都算」

backlog 原清单把 .af-tag/.af-badge 一并列入——实施后 gate 实证它们是 span，
设计/实现两侧同样继承 body 1.55，加 normal 反而制造 diff。判据不是视觉角色，
是**标签名**：button/input 才有 UA 默认字体与行高行为差异。

### 3. UA 按钮字体是隐形的第三层差异（新根因 5）

hifi `.side-item`（button）未声明 font-family → Chromium UA 按钮默认字体
**computed = "Arial"**；实现侧 preflight `font:inherit` → 继承完整字体栈。两侧
首字体虽同为 Arial，但 **CJK 回退路径不同**（栈内显式 YaHei vs UA 回退链），
11px cap 行盒 15px→14px、按钮高 59→57。对齐解法 = `.af-side-item{font-family:Arial}`
按 baseline 实测对齐 UA（探针实证 `.campaign/evidence/ui/gate/probe-2px.mjs`）。
**教训：按钮不声明字体时存在第三层（UA）默认值，肉眼与 CSS 源码都看不见。**

### 4. Button 组件默认 variant 是隐性偏差源

设计稿 `.btn`（白底）远多于 `.btn.primary`（蓝底），实现侧 Button 组件把
默认 variant 定为 primary → 十余处「裸写 <Button>」全部变蓝。交付纪律：
组件库默认值要按设计稿的**众数形态**定（本次改为 default），新页面写按钮时
primary 必须显式。

### 5. gate 的 pair/豁免工艺三坑（ui-forge 首次实战反馈）

- baseline 内同 selector 双条目（如 cloud 两个 page-title）会在 gate 的
  selector→baseline Map 里碰撞（后者覆盖前者）→ 多实例锚点用 :nth-child()
  差异化 selector，不靠 nth 键；
- 栏比例豁免的 selector 串 = gate 生成的 `${selA}[${nthA}] ~ ${selB}[${nthB]}`，
  nth 键缺省注记为 [0]，登记豁免时必须逐字对齐；
- 设计侧分屏提取：gate `--prepare` 只施 impl 侧，design 侧分屏由本仓
  `gate/design-extract.mjs` 驱动完成（T12 deferred ① 的落地方案）； prepare
  多步点击须 async IIFE + 步间 await（React 重渲染异步）。

### 6. 豁免登记清单（本批 4 条，全部设计侧形态而非实现缺陷）

| 视图 | selector | prop | 原因 |
|---|---|---|---|
| standby | 槽位表 row1 td | height | 1200px 设计窄口：状态列逐字竖排 112px（换行点敏感） |
| standby | 左/右卡 | height | 同上（grid 拉伸传导） |
| standby | 左右卡栏比例 | 栏比例 | **有意偏离**：设计 1fr 无 minmax 爆轨 421.5:451.6，实现按根因 3 修复为等宽 |
| send | 全部清空按钮 | height | 设计侧内嵌 FR 溯源 chip 撑行（chips 为裁定排除项） |
| inbox | 待续收标题 b | height | 右栏换行流差异（2 行 vs 1 行） |
| cloud | KPI kd | height | 设计侧 kd 内嵌 FR chips 致换行 |

## 五、溢出三层链：minmax 修复不是终点（2026-09-25 晚第三批补记）

触发：用户红框截图——impl 窄视口下槽位表「启用」列与表头黑下划线右端画出
卡片边框（复现件 `.playwright-mcp/receive-1200-overflow.png`）。

### 1. 溢出的三层与各自防线（全实测）

| 层 | 表现 | 防线 | 实测 |
|---|---|---|---|
| 轨道层 | `1fr` 轨被 min-content 撑爆、栏比歪（根因 3） | `minmax(0,1fr)` | impl@1200 栏比 399.5:399.5；hifi 同视口 421.5:451.6 |
| 卡片层 | 轨不爆后，表格 min-content > 卡片内容盒 → 画出卡片边框 | 修复前**无** | impl 修复前 @1200 越界 +36px、@1120 +76px；表格 min-content=414.6px，视口 ≈1285 起才放得下 |
| 滚动兜底层 | 卡内横滚 | `.af-tbl-wrap{overflow-x:auto}` 只包表格 | impl 修复后 @1200 wrap 415/358 可滚、@1440 无滚动条、@700 单列放下 |

**教训：minmax 修复不消除溢出，只把溢出从轨道层转移到卡片层。** 基线（hifi）
走第三条路：任轨道爆吸收之——表格恒刚好 fit 卡内（@1200/@1000 实测
pastBorder −21），代价是栏比歪（§四-6 已豁免登记，设计窄口预期）。三路线里
只有「minmax + 滚动兜底」同时拿到等宽栏与不出界。工序 5 的「min-content
爆轨推演」应升级为三层 checklist：轨道 minmax / 卡片 overflow 兜底 /
基线自身吸收方式登记（误判防线）。

### 2. 1:1 重建整块遗漏 @media 全局块

修复前 app.css **零 @media 规则**；hifi.html:260-277 实有两段兜底（≤1100
shell 单列 + 侧栏横滚条、≤720 g2/g3 单列 + 页面几何收缩）。重建的对拍按
组件 selector 逐个做，全局块不在对拍面内 → 整块遗漏（窄屏下 impl 比基线
更劣：基线 ≤1100 会收单列自救，impl 不会）。已补搬；`.af-page` 同时从内联
样式抽成类——**内联样式断点覆写不了**。

**checklist 增补：重建对拍面 = 组件 selector + 全局块（@media / @keyframes /
:root）；内联样式几何一律类化，给断点留覆写口。**

### 3. React 侧新增件在基线断点内破相

`.af-side-info`（设备信息盒）hifi 侧栏无对应件；≤1100 侧栏变横向 flex 条后
它撑破单行布局 → 断点内隐藏并注释偏离。**教训：React 侧新增件要逐件过一遍
基线断点内的形态；基线「没写」不等于「不用处理」。**
