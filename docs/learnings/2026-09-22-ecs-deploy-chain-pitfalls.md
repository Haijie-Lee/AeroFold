# 2026-09-22 ECS 部署与实录链三陷阱（U-M1-05）

场景：U-M1-05 过夜自动推进中的 ECS 重部署（rsync 同步）与实录链脚本分发。三条教训均为实际踩中（非理论推演），适用任何后续单元的 ECS 部署轮。

## 陷阱 1 — rsync 源/目标嵌套自食（exit 24 + 半同步态 + 误删无排文件）

`rsync -a --delete --exclude X src/server/ ./` 当**源目录位于目标目录内部**时：复制阶段完成后，delete 阶段把源自身也纳入回收扫描，报大量 `file has vanished`（exit 24）；更糟的是 `--exclude` 只豁免「传输比较」，delete 侧保护不完整——本次 `wsprobe` 二进制（源中不存在）被静默删除。半同步态下 `internal/` 等目录呈现「存在但内容缺失」的假象。
**正确姿势**：解压 tar 后用 `mv server/* .` + 显式 `rm -rf` 残壳（U-M1-05 最终做法）；或先 `rm -rf` 全目录再解压（保留件提前 `cp` 到 /tmp）。部署前后各跑一次关键文件存在性清单（tus.go/diag/service.go/0004.sql）。

## 陷阱 2 — Git Bash(MSYS) 路径转换吃掉以 `/` 开头的 grep 模式

`grep -n "/diag" file.md` 返回零命中——MSYS 把 `/diag` 当 Unix 路径转换为 Windows 路径（如 `C:/Program Files/Git/diag`）后再传给 grep，静默失配。同族：`grep "/api/v1"`。
**正确姿势**：模式前导斜杠时改写为 `grep -n "diag/"`、`grep -n "diag"` 或加 `//` 前缀（MSYS 转义）；怀疑中招时用 `grep -c` 对已知存在串做仪器校准（coding-forge §验证 仪器校准条）。

## 陷阱 3 — Bash 工具单命令长度上限截断长 heredoc（静默丢尾）

单条 Bash 命令里 `cat > file << 'EOF'` 写 ~14KB 脚本时，工具层在 ~8KB 处静默截断：heredoc 报 `delimited by end-of-file` 警告，落盘文件缺尾且**退出码为 0**（纯编排命令成功）。python heredoc 同样中招（SyntaxError 才暴露）。
**正确姿势**：>4KB 的脚本内容一律走 Write 工具落盘（有大小保护与显式报错），Bash 只负责执行；或分多次 `>>` append。scp 分发前 `wc -l` 对照预期行数。

## 关联纪律

- 部署属操作类：先侦察（compose ps / ls 配置件）→ 保留件清单（.env / compose.override.yaml / wsprobe 二进制）→ 每步验证 → 回滚路径（/tmp 备份）。
- 三条均已在本单元台账留痕（.caliber/exec/2026-09-22-u-m1-05-tus-diag-plan/progress.md 收尾块）。
