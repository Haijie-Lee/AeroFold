# Android 真机验收矩阵

> 最后更新：2026-10-13
> 用途：汇总 AeroFold Android 端真机验收点，覆盖 SRS §8.3 验收 37–42 与 AN-07/AN-08 移交批次。
> 执行入口：`.campaign/program/AN-09-manual-test-card.md`
> 治理归口：按 `docs/README.md` §2，本矩阵属可复现操作步骤，落 `docs/runbooks/`。

## 验收矩阵

| 编号 | 验收点（来源） | 方法 | 证据锚 | 状态 |
|---|---|---|---|---|
| AC-37 | SAF 选件全链：系统文件选择器选件 → 发送 → 接收端哈希一致（SRS §8.3 验收 37；FR-11.1–11.3） | 用户手点 SAF + 自动化席 adb 拉取对端文件比对 | AN-09 卡 A2；AN-02 F1（SAF 返回 content:// URI 实证） | 待跑 |
| AC-38 | 杀进程续传：强杀应用后重启，按 FR-6.3 对账续传，最终哈希一致（SRS §8.3 验收 38；FR-11.3） | `adb shell am force-stop com.aerofold.app` + 重启 + 哈希比对 | AN-09 卡 A3；AN-07 `22-kill-resume-trace.log` / `27-autoresume-sessionnotfound-diag.txt` | 席位预跑（AN-07 ② 部分：自动腿触发实证，闭环断 = F5 移交） |
| AC-39 | 网络切换续传：Wi-Fi↔蜂窝切换，会话不毁、断点续传、已确认分片不重传（SRS §8.3 验收 39；FR-11.10） | 用户物理操作关闭/开启 Wi-Fi，观察会话与 FGS 通知 | AN-09 卡 B1；AN-07 `06-cellular-leg-blocked.txt` | 挂起待 SIM（AN-07 因 SIM ABSENT 阻断） |
| AC-40 | 通知权限拒绝降级：拒绝 POST_NOTIFICATIONS 后仍可完整收发，进度在应用内可见（SRS §8.3 验收 40；FR-11.8） | 首启弹窗点「不允许」+ 完成一次收发 | AN-09 卡 A4；AndroidManifest.xml POST_NOTIFICATIONS 声明 | 待跑 |
| AC-41 | 计量确认弹窗：计量网络下传输启动必弹显式确认；传输中切计量网络暂停并再确认（SRS §8.3 验收 41；FR-11.12 / FR-9.16） | 用户切换蜂窝/计量 WLAN + 手点确认 | AN-09 卡 E1–E4 | 待跑（依赖计量网络开关可用性） |
| AC-42 | 真机渲染目测档：UI 在真机渲染正确，模拟器不作数（SRS §8.3 验收 42；C26） | 用户目测 8 屏 + 安全区 + 底部导航（冷启等待锚 ≥20s 再判渲染，防冷启白屏误报 F-AN09-4） | AN-09 卡 A1；AN-08 T8 8 屏走拍 PASS | 席位预跑（AN-08 T8 PASS） |
| AN-08-① | 历史 / 收件箱有数据态真机断言补测 | 完成真实收发后检查历史/收件箱非空态 | AN-09 卡 C1；AN-08 T8 显式退路登记 | 待跑（触发器 = 双端同网可达窗口） |
| AN-08-② | 服务器卡异址真切换验收 | 设置页改不同地址保存（两分支判据见测试卡 C2 注：可达址→上线；不可达址→offline+retry 活跃+恢复回线） | AN-09 卡 C2；AN-08 T8 仅测同值重存链 | 待跑 |
| AN-08-③ | 分享链 media content URI + SEND_MULTIPLE 多文件真机锚（含 Gallery 真实分享） | 用户从 Gallery/文件管理器分享 1/2–4/>10 个文件到 AeroFold | AN-09 卡 B3 / C3；AN-08 T6 D1 偏差 + SEND_MULTIPLE 移交 | 待跑 |
| AN-08-④ | KI-050 低内存 recents 重投观测窗口 | force-stop 后从 Gallery 冷分享，观察无双重投递 | AN-09 卡 C4；AN-08 T9 KI-050 open | 待跑 |
| AN-07-⑤ | 蜂窝切换续传腿重跑（同 AC-39，AN-07 ③ 移交） | 用户插 SIM 后重复 AC-39 | AN-09 卡 B1；AN-07 `06-cellular-leg-blocked.txt` | 挂起待 SIM |
| AN-07-⑥ | LAN strict 档 punch_timeout 排障矩阵 | 桌面端 e2e/CLI 配合移动对端，防火墙放行后验证 strict 腿 | AN-09 卡 D1；AN-07 `23-strict-leg-trace.log` | 待跑 / 可挂起（无移动 strict 开关） |
| AN-07-⑦ | FGS 长时静置存活观测（R-A4 补档） | 退后台 + 锁屏，静置 ≥10 min，检查 pid 与传输完成 | AN-09 卡 D2；AN-07 `ra4-t0.txt` / `ra4-t5.txt` / `ra4-t10.txt` | 席位预跑（AN-07 ⑧ 10 min pid 存活） |
| AN-07-⑧ | F3 取消后 STICKY 僵尸观察 | 取消传输后 dumpsys 观察 AerofoldFgsService 与残留通知 | AN-09 卡 D3；AN-07 `21-cancel-final-trace.log` | 待跑（AN-07 降级为现象叙述，原件未归档） |
| AN-07-⑨ | M-2 autoResume 缺口补齐（同 AC-38 失败路径） | 杀进程重启，观察 `[auto-resume]` 日志与会话恢复结果 | AN-09 卡 D4；AN-07 `27-autoresume-sessionnotfound-diag.txt` | 席位预跑（触发+失败路径实证），闭环待修复 |

## 状态释义

- **待跑**：AN-09 真机验收窗口尚未执行，需按测试卡步骤补跑。
- **席位预跑**：实现席/前序单元已执行并留下证据，本卡保留复验入口。
- **挂起待 SIM**：依赖用户插入 SIM 卡，无法在无 SIM 环境下推进。
- **待修复**：产品代码存在已知缺口（如 M-2 恢复闭环断裂 = AN-07 F5 / KI-051），文档席仅登记不修复。

## 相关文档

- `.campaign/program/AN-09-manual-test-card.md` — 用户可逐步执行的真机测试卡。
- `.campaign/evidence/android/an07-device-verification.md` — AN-07 移交事实源。
- `.campaign/evidence/android/an08-mobile-ui.md` — AN-08 移交事实源。
- `docs/AeroFold-需求规格与技术架构方案.md` §8.3 验收 37–42、FR-11 移动端章。
