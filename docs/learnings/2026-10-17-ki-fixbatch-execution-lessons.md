# 2026-10-17 修复批执行教训：codegen 时序 / 逐字文本守卫 / 报告准确性同模式 / 灭弧匹配

> 来源：2026-10-17 relay-retry-and-ki-fixbatch（caliber ML，coding-forge 阶段 4 全环）。
> 证据：`.caliber/exec/2026-10-17-relay-retry-and-ki-fixbatch/progress.md`（Ruling 行）与
> 各 task-N-report.md / review-logs 同名件。

## 何时需要

- 改 Tauri Android `gen/` 生成物或给生成代码打补丁时。
- 审 plan/brief 里「逐字 replace 串」型指令时。
- 读实现者报告的数值断言/机制描述做闸门判断时。
- 设计「抑制标记/灭弧/去重」类状态匹配时。

## 一、Tauri codegen 时序陷阱（平台级）

`tauri android android-studio-script` 由 `BuildTask` 在 **gradle 执行期任务动作内**全量重写
`gen/**/generated/*.kt`——任何挂在 `preBuild` 的补丁都会被中段重生成抹掉。正确挂点=
`rustBuild*` finalizedBy（生成后）+ `compile*Kotlin` dependsOn（编译前）双时序。
实证：T7 v1 preBuild doFirst 补丁三构建不达 dex；改双时序后 dex 内 grep 到补丁（classes8.dex
retriedUrls=1）。钩子存活另依赖「codegen 不重写 build.gradle.kts」间接实证——发版 runbook 应加
钩子在位 grep 绊线（TODO 已挂）。

## 二、逐字 replace 串要对照**被替换目标的完整上下文**（2026-09-22 规则 A 的新变体）

plan 钦定 `request.url != lastInterceptedUrl || retriedUrls.add(...)` 照抄，会把模板原条件
`if (X && Y && A)` 变成 `(X && Y && A) || B`——守卫（ERROR_CONNECT/主框架）对 B 臂失效，
子框架错误可劫持 WebView 导航。逐字文本的风险载体不只是串内引用/编号，**还有它在宿主表达式里的
位置与结合**。审查动作：把 replace 串放回 find 串的宿主语法结构里重解析一遍（括号归属写全）。
同批第二例：gradle 钩子点「preBuild doFirst」也是 plan 逐字机制选择被实证否决。

## 三、报告准确性同模式六发（家族 1）：弱执行者报告=未验证声称

同批 6 个任务报告出现数值/机制失真（截断输出求和漏计 69、stat 行数误读、优先级解析断言为假、
行号口径混用、归因文件错、grep 分解标签错）——其中「优先级短路保护」假断言直接为代码缺陷背书。
机制应对已固化：审查门「叙事性断言事实性核对」+ 报告准确性类**当场原位修正**（不过夜、不动产物、
无需 scoped 重审）。写作纪律：数值断言「值+命令」成对；机制断言给完整解析式而非结论短语。

## 四、抑制标记用内容匹配，不用引用匹配

程序性 no-op 操作（filter 空删/map 回填）恒产新数组引用——引用相等的灭弧/去重标记会被无害重放
击穿。用 key 列表（如 abs_path 逐项）内容比较，失配才自清。实证：T4 引用匹配被 T6 复核臂 no-op
removeFiles 击穿（终审 F-I2）；改 sameAbsPaths 后 applyFileSizes 同类竞态一并免疫（E4 核销）。
INDEX 补记见 INDEX.md 同日行。
