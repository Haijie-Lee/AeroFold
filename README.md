# AeroFold — 工程目录

> 大文件直传工具（P2P 优先、中继兜底、服务端零存储）。
> 本目录于 **2026-09-21** 从 `C:\WorkSpace\campaign-suite`（campaign 插件仓库）迁出的是**AeroFold 工程资产**，
> 使插件仓库回归「纯插件」，工程侧进入独立可开发目录。（原路径已不存在；工具现位于插件缓存，见下）

## 目录导览

| 路径 | 内容 | 来源 |
|---|---|---|
| `docs/` | 需求规格与技术架构（SRS **v0.9**：C1–C23 / Q1–Q20 全部已确认）+ 可视化报告 HTML（与 SRS 同版）+ 报告生成脚本 | 会话目录 `2026-09-20-19-14-14` |
| `poc/` | 技术栈与 P2P 引擎 PoC 源码 + 三组实测基准数据 | `/tmp/u04-poc`（已排除 `target/` 与 512MB 测试文件） |
| `acceptance/` | 验收基座：36 条 AC 注册表 + 36 个骨架脚本 + `run_all.py` runner | `campaign-suite/campaign/acceptance/` |
| `.campaign/` | campaign 插件状态层：`evidence/m0/`（M0 交付证据）、`program/`（DAG + 账本 + 单元简报/结果）、`review-logs/`、`graph/`、`ingest/` | `campaign-suite/.campaign/`；**本地状态层，不入 git**（2026-09-22 起），克隆后不出现 |
| ~~`qwenwork/`~~ | 原 UI 设计稿目录，实测 2026-09-21 已不存在；设计资产已收编至 `docs/designs/web-ui/` | 已废止 |
| `docs/designs/` | Web UI 设计交付物收编（原型 / token / 交接说明 / 状态机契约 + 溯源清单） | 外部工具产出，2026-09-21 收编 |

## M0 里程碑状态（迁移时点）

7 个单元：**6 complete + 1 blocked**。

| 单元 | 标题 | 状态 | 关键结论 |
|---|---|---|---|
| U-M0-01 | §3.4 待定项 Q18/Q19 对齐清零 | complete | Q18→C10、Q19→C11，SRS 升 v0.7 |
| U-M0-02 | API 契约定版 | complete | REST 26 + WS 30 + 错误码 16；补 `/diag/policy`、`/diag/*` 风格统一 |
| U-M0-03 | UI 原型 | complete | 三屏：体检入口 / 报告卡片 / 降级因果链 + 前置确认 |
| U-M0-04 | 技术栈 PoC 与决策 | complete | **Rust + Tauri 2 确认**（BLAKE3 吞吐 2043 vs 1372 MB/s，峰值内存 13 vs 33 MB） |
| U-M0-05 | P2P 引擎 PoC | complete | iroh 1.2.0 五项实证（公钥身份/E2E 加密/直连 225 MB/s）；**决策门②挂起**待国内打洞率实测 |
| U-M0-06 | 链路体检探针标定 | complete | Layer A 四条参数：超时 300ms / 多 STUN 并行 / UDP 三级探测 / STUN 降级 |
| U-M0-07 | 中继限速裁决 | **blocked** | 需真实中继 + 双端环境 |

### 挂起重访窗口（三合一，M1 中继部署后统一验证）

1. 决策门②：国内 NAT 打洞成功率实测
2. U-M0-06 B/C 层标定（本次仅完成 Layer A）
3. U-M0-07 中继限速裁决（5/15/30/60s 吞吐曲线）

## 下一个程序

**aerofold-m1（M1 服务端骨架）已宣告**（2026-09-22，五项裁定通过）：7 单元 DAG，预算合计 ≈154 h ≈ 4 周单人（对齐 §8.1 M1 排期）。

依赖形态：`01 骨架/部署基线 → 02 注册/密钥/白名单 → 03 在线/配对/状态机（45 s 口径 + 409 二次校验）→ {04 候选交换/地址过滤, 05 tus 降级+/diag/*} 并行 → 07 三合一重访`；`01 → 06 境内中继部署 → 07`。

- 程序定义：`.campaign/program/aerofold-m1.yaml`（campaign 状态层，**本地不入 git**，克隆后不出现）
- **U-M1-06 资源前提**（用户供给）：境内云主机 + 独立域名 + TLS 证书 + 带宽预算；不到位则程序推进到 05 后停住，06/07 挂起等资源（与 U-M0-07 blocked 同因）
- **U-M1-07 三合一重访**：中继部署完成后统一收口上方三个挂起重访项（决策门②打洞率实测 → D10 了结 / U-M0-06 B/C 层标定 / U-M0-07 中继限速裁决 → D20 定案）；需双端 ≥2 运营商真实网络且用户参与实测，窗口等资源到位再定

> M2（发送端 MVP）的 UI 实现输入：`docs/designs/web-ui/`（设计基线 + 勘误后的契约），接口以 API 契约 v1.0 为准。

## 环境实测结论（易踩坑，勿忘）

- 公共 STUN（`stun.miwifi.com` / `stun.chat.bilibili.com` / `stun.qq.com` / `stun.ekiga.net`）在本机**全部不可达**，但 UDP 53 出网正常 → **必须自建 STUN**。
- iroh 1.2 工程三坑：① `Endpoint::builder` 必传 preset（禁 `N0`）② `crypto_provider` 必须挂到 builder（全局 `install_default()` 无效）③ ALPN 必须双端配置，否则 connect 失败。
- 本机 IPv4 地址枚举耗时中位数 29ms（p95 30ms，max 50ms）→ 体检时间窗取值依据。

## 与 campaign 插件的关系

- 插件与工具：`C:\Users\Administrator\.zcode\cli\plugins\cache\campaign-suite\campaign\0.3.0\`（含 `tools/`、`skills/`、`acceptance/`）；原插件仓库路径已废弃（实测 2026-09-21 不存在）
- 编排入口：`campaign/skills/program-forge` + `campaign/tools/program.py`
- 在本目录继续推进时，工作目录切到本目录，`.campaign/` 即程序状态根。
- 迁移采用**复制**方式：`campaign-suite` 原件保留（其 git 历史即插件狗食证据链），是否清理原件由用户裁定。
