# token 差集映射表（义务件）

> 审计对象：`hifi.html`+`index.html` 全部样式值（`<style>` 块+内联）；方法=值集−刻度集（禁就近取整，ui-forge 铁律）。
> 处置值域：`补档已回写`（≥2 复用→回写 design-tokens 补档）/ `孤值登记`（原样登记）。

| 屏段 | selector | 属性 | 设计值 | 处置 |
|---|---|---|---|---|
| （全局控件） | .btn / input / .nav-item | line-height | normal | 补档已回写（--m-lh-control:normal，出处=learnings 2026-09-25 控件行高实证） |
| sub-standby | .keycode | letter-spacing | 0.08em | 孤值登记（字距族无刻度档） |
| sub-standby | .ring | width | 120px | 孤值登记（几何值不属七族刻度审计面，由 AN-08 基线提取实测捕获） |
| sub-standby | .ring | height | 120px | 孤值登记（几何值不属七族刻度审计面，由 AN-08 基线提取实测捕获） |

## 审计记录

- 值族审计：色/字号/行高/圆角/字距/间距/触控 七族全过
- 差集统计：登记 2 行；补档回写 1 项
- 逐族结论：色=全 var() 零差集（index.html 线框灰阶=豁免面）；字号=全 16 档零差集；行高=tight/body 之外 `normal` 一值（已回写）；圆角=全 scale 零差集；字距=无刻度档，孤值 1 行登记；间距=全 space 档零差集；触控=tap-min 自身即档
- 域外注：几何值（宽高/描边宽/百分比）不属七族刻度审计面，由 AN-08 基线提取 getComputedStyle 实测捕获进 baseline.json
