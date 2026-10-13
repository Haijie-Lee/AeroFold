# AeroFold Mobile UI 前端交接说明书

> 交付物 · 面向 **Android v1 / iOS 需求面（实现后置）** 移动端前端实现（React 响应式单库，C25）
> 视觉风格锁定：**NHSUK 蓝白**（继承 web-ui，token 纪律见 `README.md` GC1/GC2——只增不改、值出处三选一）
> 参照原型：`hifi.html`（高保真，静态稿）；`index.html`（线框）；状态契约见 `state-data-contract.md`
> 需求面：SRS `docs/AeroFold-需求规格与技术架构方案.md` FR-11 移动端章（v1.5）

---

## 0. 交接物清单

| 文件 | 作用 | 谁用 |
|---|---|---|
| `hifi.html` | 移动高保真（11 段移动态+3 系统 UI 标本） | 前端对照 |
| `index.html` | 移动线框（结构参照） | 前端对照 |
| `design-tokens.css` / `.json` | 视觉契约（移动档扩展） | 主题层 / 工程化 |
| `state-data-contract.md` | 移动屏状态机契约 | 前端 + 测试 |
| `token-gap-map.md` | token 差集映射表（义务件） | 实现 + 审查 |
| 本文件 | 组件清单/交互态/ui-forge 桥义务（§4） | 前端 + 测试 |

> ⚠️ hifi/index 是**静态原型不是生产代码**：React 重建，勿直接搬运。

## 1. 移动形态总则

- **静态服须以 `docs/designs/` 为根**（实测 2026-10-10：以 mobile-ui/ 为根时 `@import "../web-ui/design-tokens.css"` 404，token 继承链断）；extract/gate 起服同此。
- 底部导航五项：发送/接收/传输/体检/更多（映射钉死：→sub-send/→sub-standby/→sub-transfer/→sub-checkup/→sub-history+sub-inbox+sub-settings；3 标本段不经导航直达）。
- 表格→卡片（管理型数据例外：固定密钥槽位表保留 `tbl` 行形态）；dialog→bottom sheet（锚 `sheet`）。
- 触控最小 44px（`--m-tap-min`，主按钮/输入/导航等主触控目标）；**例外登记**：`.btn.sm` 紧凑档 `min-height:var(--space-32)`＝次级行内操作（移除/取消/更换/打开目录），沿 web-ui `.btn.sm` 先例——不是触控违规豁免，是紧凑档设计位；安全区 `--m-safe-*` 透传；断点几何类化给覆写口。

## 2. 组件清单（=义务节组件清单，同表复用）

| 屏段 | 组件 | 移动适配要点 | FR 锚 |
|---|---|---|---|
| sub-send | 文件清单/KeyInput/发送按钮 | SAF 选件+分享落地双入口；9 文件纵排；粘贴态 | FR-11.1/11.5/FR-4.x/TR-1 |
| sub-standby | TempKeyCard/槽位卡/白名单卡/暂停条 | keycode 30px 保值；槽位表保留 tbl 形态 | FR-3.x/C2 |
| sub-transfer | SessionCard/计量确认弹窗/sheet | 进度+前台服务通知联动；metered_awaiting_confirm | FR-11.7/11.12/FR-9.16/FR-8.7 |
| sub-checkup | 三层体检卡/计量确认入口 | 计量网络任一档显式确认+预估流量 | FR-11.12/FR-9.16 |
| sub-history | 历史卡片/empty 态 | 表格→卡片 | FR-5.x |
| sub-inbox | 待续收卡/empty 态 | .part 倒计时+清理二次确认 | FR-5.9/6.16 |
| sub-settings | 表单/镜像缓存路径 | app_data_dir 语义注 | FR-11.3/C12 |
| sub-share-landing | 分享落地标本+确认行 | [iOS-面] 对照 FR-11.6 Share Extension（需求面·未仓内实证） | FR-11.5 |
| sub-perm-guide | pre-prompt 理由页/降级横幅 | 拒绝后完整可用路径 | FR-11.8/11.4 |
| sub-fgnotif | 持久通知标本/无权限降级 | [iOS-面] 对照 FR-11.9 后台存活差异（需求面·未仓内实证） | FR-11.7/11.8/C24 |
| sub-more | 枢纽页：历史/收件箱/设置入口 | 零新 token，全用既有 card/list-row | AN-08 D-D |

## 3. 交互六态移动增补

- 十态口径（沿 web-ui §3 逐字）：`default/hover/focus-visible/active/selected/disabled` + 列表类 `loading/empty/error/success`。
- 移动增补：hover=触屏不适用（登记不画）；focus-visible=3px `--color-focus-ring` 环；触控目标 44px（`.btn.sm` 例外见 §1 登记）。
- 禁用不可只靠灰：原因文案+恢复提醒并显（FR-4.6b/4.6c）。

---

## 4. ui-forge 桥义务节

> 本节是 AN-08 ui-forge 保真对拍的机械消费口：样式值只能来自 baseline 映射表/token 差集映射表；
> 表内无档时禁止就近取整或自造值——记 FIDELITY-LOG 一行待清算，按最近档占位并标注。

### 4.1 组件清单

见 §2（同表复用，写一次）。

### 4.2 状态清单（十态覆盖登记）

| 状态 | 覆盖 | 说明 |
|---|---|---|
| default | 画 | 常态本体（每段即常态） |
| hover | 不画 | 触屏不适用（登记） |
| focus-visible | 画 | 3px 焦点环（hifi .btn:focus-visible） |
| active | 画 | hifi sub-send 状态行 |
| selected | 画 | hifi sub-send 状态行/底导航 nav-on |
| disabled | 画 | hifi sub-send（含原因文案） |
| loading | 画 | hifi sub-transfer（spin 态） |
| empty | 画（仅 sub-history/sub-inbox） | 其余段登记 empty=不适用 |
| error | 画 | hifi sub-transfer（failed 徽标） |
| success | 画 | 绿徽标承载（hifi `.badge` 在线/启用/completed 成功色实例），不设独立标本 |

### 4.3 动效清单（v1 仅登记不验收）

| 动效 | 出现处 | 登记 |
|---|---|---|
| 进度条推进 | sub-transfer/通知标本 | 常规进度动画 |
| 倒计时环 | sub-standby | 秒级刷新 |
| sheet 升起 | sub-transfer | bottom sheet 进场 |

### 4.4 逐屏锚点元素清单（baseline 映射表义务行）

| 屏段 | role | selector | token 引用 |
|---|---|---|---|
| sub-send | page-title | .page-title | --fs-24/--font-display |
| sub-send | btn primary | .btn.primary | --color-action-primary/--m-tap-min |
| sub-standby | keycode | .keycode | --fs-30/--font-mono（30px 保值锚） |
| sub-standby | tbl | .tbl | --fs-13/--color-border |
| sub-transfer | card-title | .card-title | --fs-16 |
| sub-transfer | sheet | .sheet | --color-bg-surface/--radius-card |
| sub-checkup | alert-title | .alert-title | --fs-15/--color-state-danger |
| sub-history | badge | .badge | --color-state-success/--fs-11 |
| sub-inbox | card-desc | .card-desc | --fs-13/--color-text-secondary |
| sub-settings | input | input | --fs-14/--m-tap-min |
| sub-share-landing | specimen | .specimen | --color-bg-muted |
| sub-perm-guide | nav-item | .nav-item | --m-tap-min/--fs-13 |
| sub-fgnotif | wordmark | .wordmark | --fs-22/--font-display |

> 注记（2026-10-13 提取批实证）：role `wordmark` / `nav-item` 的 selector 取全局 `.wordmark` / `.nav-item`，因二者分别属于共享 topbar / bottom-nav，物理位置在所有 `section.subpage` 之外；`#sub-fgnotif .wordmark` / `#sub-perm-guide .nav-item` 结构性必不命中，本表已修正。
>
> impl 类名映射（AN-08 GC5 语义类前缀纪律）：`.bottom-nav → .af-bottom-nav` / `.nav-item → .af-nav-item` / `.nav-on → .af-nav-item-on`。

（缺席登记：`end-tab`/`side-item`/`side-cap` 三 role 移动形态缺席——侧导航移除并入底导航；新增 role=`nav-item`/`sheet`/`specimen`，selector 见上表；新增 `sub-more` 段 role 沿用 `page-title`/`page-desc`/`card`/`list-row`。）

### 4.5 视口钉定记录

视口钉定：392×851（2026-10-12 adb/CDP 实测 innerWidth×innerHeight，dpr 2.75，真机 Mi 10 Pro 2d4553bd；原推算 393×851 勘误）

### 4.6 豁免预登记表

| selector | prop | 原因 | source |
|---|---|---|---|
| [data-system-ui="1"]（sub-share-landing .specimen） | 全部 | 系统分享 sheet=系统 UI 不入 WebView，不走 getComputedStyle | GC3 |
| [data-system-ui="1"]（sub-perm-guide .specimen） | 全部 | 系统权限弹窗=系统 UI，不走 getComputedStyle | GC3 |
| [data-system-ui="1"]（sub-fgnotif .specimen） | 全部 | 持久通知样式=系统 UI，不走 getComputedStyle | GC3 |
| #sub-standby .tbl td | height | 设计窄口形态：槽位表行高换行点敏感 | 判例 2026-09-25 |
| `.af-bottom-nav`(impl) vs `.bottom-nav`(design) | `position` | fixed vs sticky——短内容屏 sticky 留文档流中腰不贴视口底，实现改 fixed 并由 .af-main padding-bottom 让位（AN-08 T2 登记） | AN-08 plan T2 步骤 3 / 2026-10-13 |
| index.html 全稿 | 全部 | 线框灰阶=结构参照非视觉契约 | 线框语义 |
| （sub-share-landing/sub-fgnotif 验收锚） | — | 分享 sheet 与通知样式在 SRS §8.3 无专属验收行 | 验收豁口 |

### 4.7 差集映射表指针

见 `token-gap-map.md`（孤值原样登记，禁就近取整）。

---

## 5. 诚实文案（诚实优先于好看）

- **D21 体量阈值裁定中**——移动档体量/缓存上限数字禁止出现在任何文案（含 mock），只写「阈值裁定中（D21）」。
- 计量确认显式：传输启动/体检任一档在计量网络必弹确认+预估流量；传输中切计量网络暂停再确认（FR-11.12/FR-9.16）。
- 权限拒绝降级完整：无横幅仍可收发，进度应用内可见（FR-11.8）。
- 在线语义按「连接周期性死」为常态：重连去抖、UI 不闪断（FR-11.10/FR-11.11）。
