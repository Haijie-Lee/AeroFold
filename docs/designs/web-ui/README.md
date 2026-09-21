# AeroFold Web UI 设计资产（外部交付物收编）

| 文件 | 原路径 | 交付日期 | sha256 | 权威车道 |
|---|---|---|---|---|
| `hifi.html` | `aerofold-ui-handoff/hifi.html` | 2026-09-21 | `fdd4dcc81e45cfbcd2c5aa9b9874a2294c4c7390832e546126ee4f8330ff8c39` | 视觉/结构参照（非生产代码，已豁免生产代码核查） |
| `index.html` | `aerofold-ui-handoff/index.html` | 2026-09-21 | `c36c116701fa1412336d65209508ea3ec6bc587b0d701c29b8e2ca6d9eac4e0d` | 线框参照（非生产代码） |
| `design-tokens.css` | `aerofold-ui-handoff/handoff/design-tokens.css` | 2026-09-21 | `0a53655c134d3e5f8ee190028c3a51531a1102fde449c320ae3b385e8ef00438` | **视觉契约权威**（组件禁止写死色值） |
| `design-tokens.json` | `aerofold-ui-handoff/handoff/design-tokens.json` | 2026-09-21 | `4acb97522c4567c066e886267aec3db2e4dd4676e80e991cec0b3ae8e5e374c8` | **视觉契约权威**（机器可读，供 Tailwind/Style Dictionary） |
| `frontend-handoff.md` | `aerofold-ui-handoff/handoff/frontend-handoff.md` | 2026-09-21 | `39e33d04fefaeb3ff5182689d4757f5130f6b1103acf2145ec85db6aaa069cb3` | 交接说明（含收编勘误，勘误优先） |
| `state-data-contract.md` | `aerofold-ui-handoff/handoff/state-data-contract.md` | 2026-09-21 | `66f6d277b16c811dbb59043153c9ddb409036027623d3810572e4f37f1d8cf4c` | **派生视图**（接口以 API 契约 v1.0 为准） |

> 收编自 `aerofold-ui-handoff/`（2026-09-21 由外部工具产出）；原文保留不删，勘误以 `> 【收编勘误】` 标注。sha256 为**收编时点原物哈希**，收编勘误后不回写（本清单只记录收编前状态）。

> **勘误指针（2026-09-22）**：`index.html` 与 `hifi.html` 的 KPI 卡内引用 `NFR-3.4` 处写「判定延迟 ≤ 15 s」；该口径已于 SRS v0.9 统一为 **≤ 45 s**（见 `docs/AeroFold-需求规格与技术架构方案.md` NFR-3.4）。**原件不回改**——依据有二：① 本清单 sha256 为**收编时点原物哈希**，改则清单失真；② `docs/README.md` §2 designs/ 行的收编模型即「**原物入位 + 勘误标注**」（另见 §3 R4 外部文件豁免）。
