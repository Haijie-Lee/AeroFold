# campaign 程序编号与 SRS §8 里程碑错位——UI 开发尚未排入任何程序

- 日期：2026-09-24
- 类别：计划空档验证结论 + 编号陷阱

## 现象

读 campaign 文件里的「M0–M5」字样做进度推断时，campaign 程序编号与 SRS §8 里程碑编号**不再同义**：campaign M2 ≠ SRS M2（发送端 MVP）。SRS 原定承载 UI 开发的里程碑内容目前没有对应任何 campaign 程序单元。

## 证据（2026-09-24 全量核对清单）

- `.campaign/program/` 仅存在 m0/m1/m2 三个程序 yaml；`aerofold-m2.yaml` 7 个单元全部为中继/会合/QUIC/限速数据面工作，无任何 UI 单元；m3+ 程序定义与草案均不存在。
- `aerofold-m1.yaml` 7 单元全为服务端（骨架/密钥/presence/候选/tus/diag/STUN 中继部署）；m0 中 UI 仅 U-M0-03 **原型**（设计交付物，已过门），无开发单元。
- UI 开发在 SRS §8（`docs/AeroFold-需求规格与技术架构方案.md` :2275-2278 一带）明确在列：SRS M2 发送端 MVP（Tauri 壳 + Web UI + 拖拽 + 降级确认 UI + 进度展示）、SRS M3 接收端 MVP（托盘/弹窗/白名单管理/密钥轮换 UI）、SRS M5（体检报告 UI）。
- 设计侧输入已就绪：U-M0-03 三屏原型过门，资产在 `docs/designs/web-ui/`（hifi/index.html + design-tokens + 状态机数据契约，即 CONTEXT.md「设计基线」）。

## 根因

U-M1-07 三网实证 iroh 中继协议流被国内过滤 → D10 裁定（2026-09-23）转自研 Go WS 中继 + QUIC 直连，campaign 的 M2 被重定义为**中继/会合面程序**，SRS M2 的客户端工作（含全部 UI 开发）被整体后移且未在任何后续程序中显式补排。

## 影响

- 编号引用陷阱：任何按「M2」字样对表 SRS §8 的进度推断都会错位。
- 计划空档：UI 开发（SRS M2/M3/M5 内容）当前不在任何 campaign 程序的排期内。

## 何时需要 / 触发器

- **M2 中继面收口、下一程序（客户端面）立项时**：须显式把 UI 开发排入，并引用 docs/designs/web-ui/ 设计基线，勿假设「M3 程序 = SRS M3」。
- 任何读 campaign ledger/yaml 对表 SRS §8 里程碑做进度汇报时：先确认编号口径（campaign 程序号 vs SRS 里程碑号）。
