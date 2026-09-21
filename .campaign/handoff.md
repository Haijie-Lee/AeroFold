# handoff — AeroFold（程序侧生存包）

> 迁移时点：2026-09-21。由 campaign-suite 的 W1–W4 handoff 摘出 AeroFold 专属部分，供 M1 续跑。

- 当前程序：aerofold-m0（**6/7 complete + U-M0-07 blocked，挂起收官**）
- 下一程序：**M1 服务端骨架**（境内 iroh-relay + 自建 STUN 部署）
- 证据根：`.campaign/evidence/m0/`（u01–u06 + u05 决策记录 + u06 标定）
- 程序账本：`.campaign/program/aerofold-m0-ledger.jsonl`
- 对账①：无漂移（complete=5 触发，fresh agent）@2026-09-21

## 已过门

- U-M0-01 需求冻结：Q18/Q19 → C10/C11，SRS 升 **v0.7**
- U-M0-02 API 契约 v1.0：REST 26 + WS 30 + 错误码 16；缺口 G1/G2 已补（`/diag/policy`、`/diag/*` REST 入口风格）
- U-M0-03 UI 原型三屏：C7/C8 四件全覆盖
- U-M0-04 技术栈决策门①：**Rust + Tauri 2 确认**（2043 vs 1372 MB/s；13 vs 33 MB）
- U-M0-05 iroh 1.2.0 工程闭环五项实证（直连 225 MB/s）；**决策门②挂起待国内实测**
- U-M0-06 Layer A 标定四条参数（超时 300ms / 多 STUN 并行 / UDP 三级 / STUN 降级）

## 挂起（重访触发器 = M1 中继部署后）

1. 决策门②：国内 NAT 打洞成功率实测（用户更严证据标准）
2. U-M0-06 B/C 层标定（仅完成 Layer A）
3. U-M0-07 中继限速裁决（C8/R22/D20：5/15/30/60s 吞吐曲线 + 节点择优收益）
4. macOS 复测 + 安装包体积 + 签名公证 + 杀软（M1 打包流水线期）
5. 三档体检参数正式值（随 B/C 标定，联动 U03-A1）
6. Python 长稳性（仅当启用降级 Python 路径时）

## 环境实测坑（复跑必读）

- 公共 STUN 全不可达（4 个），UDP 53 通 → **必须自建 STUN**
- iroh 1.2 三坑：builder 必传 preset（禁 N0）/ crypto_provider 必挂 builder / ALPN 双端配置
- Git Bash 喂 Windows python 一律 `cygpath -w`；`/tmp` = `C:\Users\Administrator\AppData\Local\Temp`
- PoC 源码在 `poc/`（已剔除 `target/` 与 512MB 测试文件，避免仓库膨胀）
