# AeroFold Mobile UI 设计资产（仓内生成）

| 文件 | 来源 | 权威车道 | 说明 |
|---|---|---|---|
| `index.html` | 仓内生成 2026-10-10 | 线框参照（非生产代码） | 移动线框：10 段骨架 + 底导航映射 |
| `hifi.html` | 仓内生成 2026-10-10 | 视觉/结构参照（非生产代码） | 移动高保真：9 屏移动态 + 3 系统 UI 落地态标本 |
| `design-tokens.css` | 仓内生成 2026-10-10 | **视觉契约权威（移动档扩展）** | 纯增量：@import web-ui，只增不改 |
| `design-tokens.json` | 仓内生成 2026-10-10 | **视觉契约权威（机器可读）** | $extends web-ui json + mobile 段 |
| `frontend-handoff.md` | 仓内生成 2026-10-10 | 交接说明 + ui-forge 桥义务节 | 组件清单/九态/锚点映射/豁免预登记 |
| `state-data-contract.md` | 仓内生成 2026-10-10 | **移动屏状态机契约** | 五态增章（接口权威=API 契约 v1.0） |
| `token-gap-map.md` | 仓内生成 2026-10-10 | **token 差集映射表（义务件）** | 差集孤值登记，禁就近取整 |
| `README.md` | 仓内生成 2026-10-10 | 治理外壳 | 本清单 |

## token 纪律（GC1）

- 只增不改：本目录 token 文件只允许 ①@import web-ui ②新增声明（`--m-*`/`--fs-*` 补档）③既有 token 的 `var()` 引用；重新定义 web-ui 既有 token 名=FAIL。
- 值出处三选一（GC2）：web-ui 既有档 / 本目录补档（注出处）/ `token-gap-map.md` 孤值登记；三源外禁发明、禁就近取整。
- 视觉风格锁定 NHSUK 蓝白（继承 web-ui，不裂系）；组件禁止写死色值。

> 参照权威：`docs/designs/web-ui/`（收编先例，2026-09-21）；需求面：SRS FR-11 移动端章（v1.5）。
