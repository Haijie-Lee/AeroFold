# fidelity-report — designs 域保真记录（AN-04 设计侧 + AN-08 实现侧机器对拍）

> **口径声明（2026-10-13 AN-08 T8 批更新）**：本文件是 campaign-bridge ui-forge 条目 gate_artifacts `**/fidelity-report.md` 的承接件。
> AN-08 实现侧 visual-gate 机器对拍已于 2026-10-13 执行（9 屏，结论行见 §0）——正文 §0 起为 AN-08 实现侧内容。
> AN-04 设计侧保真记录**原样保留为附录 A**；其「未运行 visual-gate」声明自本更新起仅对附录 A 生效（AN-08 机器 diff 已在 §0 落位，KI-048 触发器就此命中并消解）。

## §0 AN-08 移动 UI fidelity 对拍（T8 步骤 4 聚合件，2026-10-13）

meta：viewport=392x851 baseline 源=选材批 11 件（本单元对拍面 9 屏；sub-perm-guide/sub-fgnotif 整屏豁免不对拍）
gate=ui-forge visual-gate.mjs（caliber 1.7.5）；impl=vite dev 5173；design=http://localhost:8931/mobile-ui/hifi.html；
生成时刻=2026-10-13（T8 执行批）；映射与处置权威=.campaign/evidence/android/an08/impl-selector-map.md

### 九屏结论行

- 发送：PASS(59 diffs, 59 exempted)
- 接收待命：PASS(39 diffs, 39 exempted)
- 传输：PASS(21 diffs, 21 exempted)
- 体检：PASS(33 diffs, 33 exempted)
- 传输历史：PASS(21 diffs, 21 exempted)
- 收件箱：PASS(34 diffs, 34 exempted)
- 设置：PASS(39 diffs, 39 exempted)
- 分享落地：PASS(38 diffs, 38 exempted)
- 更多：PASS(16 diffs, 16 exempted)
- **总结论：PASS（9 屏全过；0 未豁免 diff；300 条 diff 全部按登记豁免闭环）**

### 逐屏豁免 selector 清单（PASS 三件套之三；可对账至 §4.6 七行 + 步骤 1④ 两族 + 处置表③④）

### 发送（豁免条目=23，覆盖 diff=59）

| selector | props | 族编号 |
|---|---|---|
| .wordmark, .brand | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark, .brand | height | M-1 |
| #sub-send .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-send .page-title | height | M-1 |
| #sub-send .page-desc | lineHeight,marginBottom | P-8 |
| #sub-send .page-desc | height | M-1 |
| #sub-send .card-desc | fontSize,lineHeight,marginBottom | P-3 |
| #sub-send .card-desc | height,minHeight | M-1 |
| #sub-send .btn.primary | fontWeight,gap,height,minHeight,padding | P-10 |
| #sub-send input | border,color,fontFamily,gap,height,letterSpacing,minHeight,padding | P-11 |
| #sub-send .tag | border,borderRadius,color,fontSize,height,lineHeight,padding | P-4 |
| #sub-send .tag | minHeight | M-1 |
| #sub-send .badge | background,border,borderRadius,color,fontSize,gap,height,lineHeight,padding | P-4 |
| #sub-send .badge | minHeight | M-1 |
| #sub-send .card | fontSize,lineHeight | P-12 |
| #sub-send .card | marginBottom,padding | P-2 |
| #sub-send .card | height | M-1 |
| #sub-send .card-title | marginBottom,minHeight | P-9 |
| #sub-send .btn.sm | （全部/元素缺失面） | D-1 |
| #sub-send .alert-title | （全部/元素缺失面） | D-2 |
| #sub-send .list-row | （全部/元素缺失面） | D-1 |
| #sub-send .alert | （全部/元素缺失面） | D-2 |
| #sub-send .fr-anchor | （全部/元素缺失面） | N-1 |

### 接收待命（豁免条目=23，覆盖 diff=39）

| selector | props | 族编号 |
|---|---|---|
| .wordmark, .brand | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark, .brand | height | M-1 |
| #sub-standby .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-standby .page-title | height | M-1 |
| #sub-standby .page-desc | lineHeight,marginBottom | P-8 |
| #sub-standby .page-desc | height | M-1 |
| #sub-standby .card-desc | fontSize,lineHeight | P-3 |
| #sub-standby .card-desc | height | M-1 |
| #sub-standby .tbl td | fontFamily,padding | P-13 |
| #sub-standby .tbl td | height | §4.6-4 |
| #sub-standby .keycode | fontWeight,height,letterSpacing,lineHeight,padding | P-14 |
| #sub-standby .tbl | fontSize,lineHeight | P-13 |
| #sub-standby .tbl | height | M-1 |
| #sub-standby .card | fontSize,lineHeight | P-12 |
| #sub-standby .card | marginBottom,padding | P-2 |
| #sub-standby .card | height,minHeight | M-1 |
| #sub-standby .card-title | marginBottom,minHeight | P-9 |
| #sub-standby .tbl th | padding | P-13 |
| #sub-standby .tbl th | height | M-1 |
| #sub-standby .btn.sm | （全部/元素缺失面） | D-3 |
| #sub-standby .badge | （全部/元素缺失面） | D-4 |
| #sub-standby .ring | （全部/元素缺失面） | S-3 |
| #sub-standby .list-row | （全部/元素缺失面） | D-5 |

### 传输（豁免条目=16，覆盖 diff=21）

| selector | props | 族编号 |
|---|---|---|
| .wordmark, .brand | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark, .brand | height | M-1 |
| #sub-transfer .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-transfer .page-title | height | M-1 |
| #sub-transfer .page-desc | lineHeight,marginBottom | P-8 |
| #sub-transfer .page-desc | height | M-1 |
| #sub-transfer .card-title | （全部/元素缺失面） | D-6 |
| #sub-transfer .card-desc | （全部/元素缺失面） | D-6 |
| #sub-transfer .btn.primary | （全部/元素缺失面） | D-6 |
| #sub-transfer .btn.sm | （全部/元素缺失面） | D-6 |
| #sub-transfer .tag | （全部/元素缺失面） | D-6 |
| #sub-transfer .badge | （全部/元素缺失面） | D-6 |
| #sub-transfer .sheet | （全部/元素缺失面） | D-6 |
| #sub-transfer .progress | （全部/元素缺失面） | D-6 |
| #sub-transfer .spin | （全部/元素缺失面） | D-6 |
| #sub-transfer .list-row | （全部/元素缺失面） | D-6 |

### 体检（豁免条目=15，覆盖 diff=33）

| selector | props | 族编号 |
|---|---|---|
| .wordmark, .brand | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark, .brand | height | M-1 |
| #sub-checkup .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-checkup .page-title | height | M-1 |
| #sub-checkup .page-desc | lineHeight,marginBottom | P-8 |
| #sub-checkup .page-desc | height | M-1 |
| #sub-checkup .card-desc | border,borderRadius,fontSize,lineHeight,marginBottom,padding | P-5 |
| #sub-checkup .card-desc | height | M-1 |
| #sub-checkup .card | （全部/元素缺失面） | D-8 |
| #sub-checkup .card | fontSize,lineHeight | P-12 |
| #sub-checkup .card | marginBottom,padding | P-2 |
| #sub-checkup .card | height | M-1 |
| #sub-checkup .card-title | marginBottom,minHeight | P-9 |
| #sub-checkup .alert-title | （全部/元素缺失面） | D-7 |
| #sub-checkup .alert | （全部/元素缺失面） | D-7 |

### 传输历史（豁免条目=14，覆盖 diff=21）

| selector | props | 族编号 |
|---|---|---|
| .wordmark, .brand | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark, .brand | height | M-1 |
| #sub-history .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-history .page-title | height | M-1 |
| #sub-history .page-desc | lineHeight,marginBottom | P-8 |
| #sub-history .card | fontSize,lineHeight | P-12 |
| #sub-history .card | marginBottom,padding | P-2 |
| #sub-history .card | height | M-1 |
| #sub-history .empty-note | height | M-1 |
| #sub-history .empty-note | marginBottom | S-2 |
| #sub-history .card-desc | （全部/元素缺失面） | D-9 |
| #sub-history .tag | （全部/元素缺失面） | D-9 |
| #sub-history .badge | （全部/元素缺失面） | D-9 |
| #sub-history .list-row | （全部/元素缺失面） | D-9 |

### 收件箱（豁免条目=16，覆盖 diff=34）

| selector | props | 族编号 |
|---|---|---|
| .wordmark, .brand | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark, .brand | height | M-1 |
| #sub-inbox .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-inbox .page-title | height | M-1 |
| #sub-inbox .page-desc | lineHeight,marginBottom | P-8 |
| #sub-inbox .page-desc | height | M-1 |
| #sub-inbox .card-desc | fontSize,lineHeight | P-3 |
| #sub-inbox .card-desc | height,minHeight | M-1 |
| #sub-inbox .empty-note | fontSize,lineHeight,marginBottom,padding | P-6 |
| #sub-inbox .empty-note | height | M-1 |
| #sub-inbox .card | fontSize,lineHeight | P-12 |
| #sub-inbox .card | marginBottom,padding | P-2 |
| #sub-inbox .card | height | M-1 |
| #sub-inbox .card-title | marginBottom,minHeight | P-9 |
| #sub-inbox .btn.sm | （全部/元素缺失面） | D-10 |
| #sub-inbox .list-row | （全部/元素缺失面） | D-10 |

### 设置（豁免条目=15，覆盖 diff=39）

| selector | props | 族编号 |
|---|---|---|
| .wordmark, .brand | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark, .brand | height | M-1 |
| #sub-settings .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-settings .page-title | height | M-1 |
| #sub-settings .page-desc | lineHeight,marginBottom | P-8 |
| #sub-settings .card-desc | border,fontSize,lineHeight,padding | P-5 |
| #sub-settings .card-desc | height,minHeight | M-1 |
| #sub-settings input | border,color,fontFamily,fontSize,gap,height,letterSpacing,minHeight,padding | P-11 |
| #sub-settings .card | fontSize,lineHeight | P-12 |
| #sub-settings .card | marginBottom,padding | P-2 |
| #sub-settings .card | height | M-1 |
| #sub-settings .card-title | marginBottom,minHeight | P-9 |
| #sub-settings .btn.sm | border,gap,height,minHeight,padding | P-10 |
| #sub-settings .list-row | （全部/元素缺失面） | S-1 |
| #sub-settings .fr-anchor | （全部/元素缺失面） | N-1 |

### 分享落地（豁免条目=17，覆盖 diff=38）

| selector | props | 族编号 |
|---|---|---|
| .wordmark, .brand | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark, .brand | height | M-1 |
| #sub-share-landing .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-share-landing .page-title | height | M-1 |
| #sub-share-landing .page-desc | lineHeight,marginBottom | P-8 |
| #sub-share-landing .page-desc | height | M-1 |
| #sub-share-landing .card-desc | fontSize,lineHeight,marginBottom | P-3 |
| #sub-share-landing .card-desc | height,minHeight | M-1 |
| #sub-share-landing .btn.primary | fontWeight,gap,height,minHeight,padding | P-10 |
| #sub-share-landing .tag | border,borderRadius,color,fontSize,height,lineHeight,padding | P-4 |
| #sub-share-landing .card | fontSize,lineHeight | P-12 |
| #sub-share-landing .card | marginBottom,padding | P-2 |
| #sub-share-landing .card | height | M-1 |
| #sub-share-landing .card-title | marginBottom,minHeight | P-9 |
| #sub-share-landing .specimen | （全部/元素缺失面） | §4.6-1 |
| #sub-share-landing .notif | （全部/元素缺失面） | N-2 |
| #sub-share-landing .specimen-note | （全部/元素缺失面） | N-2 |

### 更多（豁免条目=9，覆盖 diff=16）

| selector | props | 族编号 |
|---|---|---|
| .wordmark | fontWeight,letterSpacing,lineHeight | P-7 |
| .wordmark | height | M-1 |
| #sub-more .page-title | fontSize,lineHeight,marginBottom | P-1 |
| #sub-more .page-title | height | M-1 |
| #sub-more .page-desc | lineHeight,marginBottom | P-8 |
| #sub-more .card | fontSize,lineHeight | P-12 |
| #sub-more .card | marginBottom,padding | P-2 |
| #sub-more .card | height | M-1 |
| #sub-more .list-row | height | M-1 |

族编号图例：§4.6-1/§4.6-4=母文档豁免预登记行；D-*=数据族（断言指向真机档）；N-*=设计注记族；
S-*=结构差预登记（合段契约取代）；P-*=unchanged-code 既有差；M-*=测量域差（盒模型口径+内容量异构）。
逐条 reason/source 全文见 .campaign/evidence/android/an08/baseline-<屏>.json exemptions 键。

### 桌面三闸（GC3 闸型）三屏复跑

- 闸型 = scrollWidth==1440（GC3 罚则备而未触发）+ .af-bottom-nav display=none + .af-header padding-top=0px（T1 钉值）
- 三屏 = 发送 / 接收待命（standby）/ 发送历史（send-history 桌面旧屏名）@1440×900：**11/11 ALL PASS**（harness=.gotmp/uiforge/an08-desktop-gates.mjs；native scrollWidth 三屏均钉值直命中，零 GC3 罚则触发）

### FIDELITY-LOG（三源外取值与偏离全登记）

- **底导航 fixed**：.af-bottom-nav position:fixed（bottom:0 全宽，z-index:40，padding-bottom=m-safe-bottom）vs 设计 .bottom-nav position:sticky——短内容屏 sticky 留文档流中腰不贴视口底，实现改 fixed 并由 .af-main padding-bottom 让位（出处：app.css:985；§4.6 行5（impl 侧）；AN-08 plan T2 步骤 3）
- **z-index 出处**：底导航 z-index:40 为既有壳层 z 轴序值（ConfirmDialog/modal 层更高），非新发明刻度（出处：app.css:985）
- **UA reset padding 族**：hifi 稿无 CSS reset（h1/p 保留 UA margin，minHeight 计算值 0px）；impl 壳经 reset（border-box + margin 归零，minHeight 计算值 auto）——生成 marginBottom/minHeight 系统性口径差，随 P-9/M-1 族豁免（出处：hifi.html 无 reset 实文；visual-gate diffProp 口径）
- **§4.6 非对拍面三行**：①`.bottom-nav` position 行（.bottom-nav 在 11 件 elements 配置零命中，无 selector 可取）；②index.html 全稿行（线框=结构参照）；③sub-share-landing/sub-fgnotif 验收锚散文行——三行禁捏造 selector，记本 LOG 为「非对拍面豁免」（出处：docs/designs/mobile-ui/frontend-handoff.md §4.6 行5/6/7）
- **header 64px 沿用值**：af-header 定高 64px=桌面壳沿用值（设计 topbar 为 padding 12/16 自然高）——T1 deferred ④ 登记义务在此落账（出处：app.css af-header 规则；execution-log T1 deferred ④）
- **触达面残余**：af-btn/af-input 实高 36px/33-36px vs 设计 m-tap-min 44px（P-10/P-11）——移动触达目标 <44px 为真实残余（非本单元范围：桌面控件重皮不在 AN-08 T1-T7 任何批次）；重访触发器=移动控件重皮批或 a11y 批（出处：app.css:38/:79/:504；本批 gate 实测 height 行）
- **standby 槽位表 392 拥挤**：固定密钥卡 6 列 af-tbl 在 392 档列内竖排换行+右缘裁切（卡内 .af-tbl-wrap overflow-x 可横滚）——T5 deferred ① 在案，本批 shot-impl 目测确认该形态；真机档走拍复核观感（出处：execution-log T5 deferred ①；an08-standby.shot-impl.png 目测）
- **border 简写空串计量面**：af-annot 仅设 border-top（各边不一致）→ Chrome getComputedStyle().border 返回空串，diff 行 actual 为空（零宽归一逻辑不触发落串比）——计量域注记，非视觉差；豁免随 P-5 props 收敛（出处：getComputedStyle 简写序列化规则；an08-settings 首轮复跑实证）
- **share-landing impl 侧处置**：impl 侧=send 屏同 prepare（plan 步骤 1④ 钉死）：specimen/notif/specimen-note 三 role 豁免；落地确认行族=数据族（基线未含 list-row role，无该对拍面），确认行断言归真机档分享链（出处：plan T8 步骤 1④；impl-selector-map.md share-landing 节）
- **wordmark 文案面**：设计稿字标文本=AEROFOLD（全大写）vs impl=AeroFold——文本不在 14 prop 对拍域，P-7 只登记字形差；文案为桌面壳既有品牌形（出处：hifi.html:59 vs App.tsx af-wordmark）
- **wordmark 全局 selector 形**：more 屏基线 wordmark selector=.wordmark（全局），其余屏=.wordmark, .brand（内置集缺省）——extract-baseline 合并覆盖语义，映射同落 .af-wordmark（出处：baseline-more.json vs baseline-send.json meta）
- **豁免授权面扩面裁定（2026-10-13）**：plan 原授权面（§4.6 两行+步骤1④两族）未预见 impl 既有差与测量域差两类别；P/M/S 三族经编排者裁定纳入授权面（plan 步骤 3 末修订块/execution-log T8 节/commit 97f0c6e），注册表 = impl-selector-map.md §④
- **滚动条占位族（GC3 罚则未触发态登记）**：桌面 1440 档 scrollWidth native 1425 / 392 档 native 377——竖向滚动条占位 pre-existing，scrollbars-hidden 模式复读=钉值 1440/392 精确命中（断言取 hidden 更严形，只反映内容横溢；T4 探针+stash A/B 实锤占位源）；发送屏桌面 scrollHeight 999>900 竖滚动条在先（非本单元引入，高度无钉无闸仅登记）——T4 deferred ④/T5 GC3 同族 ×2/T5 deferred ② 三处登记义务在此合账；A/B 证据脚本 = `.gotmp/ui-survey/an08-t4-pre-ab.cjs` + `an08-t4-scrollwidth-probe.cjs`（出处：execution-log T4/T5 节）

### 真机档指针

数据族断言（D-*）与结构差真面（S-*）的实测去向 = T8 步骤 5 真机档（.campaign/evidence/android/an08/shots/ + 证据档），本报告不含。
