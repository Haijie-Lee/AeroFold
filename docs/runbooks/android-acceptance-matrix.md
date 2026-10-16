# Android 真机验收矩阵

> 最后更新：2026-10-16（AN-11 解锁窗复验批回填 AC-39/AN-07-⑤/AC-41；证据 = `an11-fixbatch.md` 解锁窗复验节 + `an11-logs/` + `.gotmp/an11/shots|recv-out`；2026-10-14 AN-09 批回填 AC-37–42 与 AN-07/AN-08 移交行，证据 = `an09-acceptance.md` §3 + `an09-logs/` + `an09-shots/`）
> 用途：汇总 AeroFold Android 端真机验收点，覆盖 SRS §8.3 验收 37–42 与 AN-07/AN-08 移交批次。
> 执行入口：`.campaign/program/AN-09-manual-test-card.md`
> 治理归口：按 `docs/README.md` §2，本矩阵属可复现操作步骤，落 `docs/runbooks/`。

## 验收矩阵

| 编号 | 验收点（来源） | 方法 | 证据锚 | 状态 |
|---|---|---|---|---|
| AC-37 | SAF 选件全链：系统文件选择器选件 → 发送 → 接收端哈希一致（SRS §8.3 验收 37；FR-11.1–11.3） | 用户手点 SAF + 自动化席 adb 拉取对端文件比对（AN-09 注：uiautomator 驱动 SAF 点选，含 55 字 CJK 长名腿） | AN-09 卡 A2；AN-02 F1（SAF 返回 content:// URI 实证） | **PASS（AN-09 2026-10-14）**：5 腿完成、双端 md5 一致、CJK 名逐字一致（an09-logs/ a2-md5-both-ends.txt） |
| AC-38 | 杀进程续传：强杀应用后重启，按 FR-6.3 对账续传，最终哈希一致（SRS §8.3 验收 38；FR-11.3） | `adb shell am force-stop com.aerofold.app` + 重启 + 哈希比对 | AN-09 卡 A3；AN-07 `22-kill-resume-trace.log` / `27-autoresume-sessionnotfound-diag.txt` | **部分通过（AN-09 2026-10-14）**：双腿杀进程→paused 态 PASS；续传闭环仍断 = KI-051 精确复现（继续→「resume-state 上报失败」，v0.3.0 ×2 观测）= **待修复**（an09-shots/ 10-03~10-06） |
| AC-39 | 网络切换续传：Wi-Fi↔蜂窝切换，会话不毁、断点续传、已确认分片不重传（SRS §8.3 验收 39；FR-11.10） | 用户物理操作关闭/开启 Wi-Fi，观察会话与 FGS 通知 | AN-09 卡 B1；AN-07 `06-cellular-leg-blocked.txt`；AN-11 复验 `an11-logs/harness-recv-runA5.log` + `.gotmp/an11/switch-moments.log` + `logs-runA.log`（17:48-17:51 notifyUpdate/fgsStop 链） | **失败-登记（AN-11 解锁窗复验 2026-10-16；前任「跳过-无 SIM」已由实测取代）**：SIM 在位（联通 NR-SA，ICMP 服务器 57ms）实测 3 腿（runA5/6/7）全倒在 relay 控制面：attempt 1 `Closed`（m2relay guest-first 停靠窗 2s＝hub.go `GuestPairWait` 与 harness 喂 sid +2s vs app 引擎 dock +5-6s 的时序竞争）、attach 后零字节 `["Io"]` 144-173s（口径=receiver feed→终报 165/173/144s；手机侧泵窗 fgsStart→fgsStop 103.1/142.9/109.5s，引擎日志不达 logcat=**待定性**）。runA5 时序实排证伪「切换风暴」归因（relay 失败 17:48:20 先于 wifi 关断 17:50:06 达 106s；引擎恰死于关断瞬间 fgsStop=17:50:06.839，属杀死已饿死传输非致因）；runA6/A7 发送时实为 WiFi 腿（17:56:43 wifi 回拉后持续 validated）=「蜂窝腿三连败」系误名，纯蜂窝发送本批未取得。补跑被 10-16 ~19:03 服务器前门死亡窗（ICP 备案拦截在位= Beaver 403;443 TLS 全断，F-AN11-4）阻断，待 ICP/稳窗重开 |
| AC-40 | 通知权限拒绝降级：拒绝 POST_NOTIFICATIONS 后仍可完整收发，进度在应用内可见（SRS §8.3 验收 40；FR-11.8） | 首启弹窗点「不允许」+ 完成一次收发（AN-09 注：revoke→run-time 弹窗路径，「拒绝」两次） | AN-09 卡 A4；AndroidManifest.xml POST_NOTIFICATIONS 声明 | **PASS（AN-09 2026-10-14）**：拒权下 40MB 腿完整传输+应用内进度可见+通知 0 条（an09-shots/ 10-17）；回权后通知回归腿部分（relay 抖动未完成，同权限态通知在档 3 腿） |
| AC-41 | 计量确认弹窗：计量网络下传输启动必弹显式确认；传输中切计量网络暂停并再确认（SRS §8.3 验收 41；FR-11.12 / FR-9.16） | 用户切换蜂窝/计量 WLAN + 手点确认 | AN-09 卡 E1–E4；AN-11 修复批（T2 闸=T2 CDP 三裁决，`an11-fixbatch.md`）；AN-11 复验 T3 触发面 `shots/t3-dialog-runA-raw.png`+`t3-dialog-runB-raw.png`+dump `t3x/t3y/d1/d2/d3.xml` | **失败-登记（AN-09 2026-10-14）→ 修复已落地+触发面已证、行为臂待补（AN-11 复验 2026-10-16）**：AN-09 F-AN09-8（无弹窗）已由 AN-11 T2 gateMeteredSend 修复（CDP 三裁决背书）；传输中切计量双钮弹窗原文全证（「已切换至计量网络」「预估剩余流量 ≈ 96 MB…」[继续传输][取消传输]，t3-dialog-*双截图+dumps）；双臂行为断言（继续=恢复推进/取消=answerCancel-sendCancel 回流）因 19:03 服务器前门死亡窗（F-AN11-4）无在飞传输可驱动=未验；FR-11.12「暂停」字面偏差见 KI-054 |
| AC-42 | 真机渲染目测档：UI 在真机渲染正确，模拟器不作数（SRS §8.3 验收 42；C26） | 用户目测 8 屏 + 安全区 + 底部导航（冷启等待锚 ≥20s 再判渲染，防冷启白屏误报 F-AN09-4） | AN-09 卡 A1；AN-08 T8 8 屏走拍 PASS | **席位预跑 PASS（AN-08 T8）+用户目测 G7 待补（2026-10-14 挂账：23 张截图在档供过目，或用户亲巡 8 屏；触发=用户物理窗，与 AN-11 Gallery 复验同窗可办）** |
| AN-08-① | 历史 / 收件箱有数据态真机断言补测 | 完成真实收发后检查历史/收件箱非空态 | AN-09 卡 C1；AN-08 T8 显式退路登记 | **PASS（AN-09 2026-10-14）**：历史 ≥8 行混合徽章/方向/尺寸渲染正常，收件箱「待续收 10·已完成 2」（an09-shots/ 10-15/10-16） |
| AN-08-② | 服务器卡异址真切换验收 | 设置页改不同地址保存（两分支判据见测试卡 C2 注：可达址→上线；不可达址→offline+retry 活跃+恢复回线） | AN-09 卡 C2；AN-08 T8 仅测同值重存链 | **PASS（AN-09 2026-10-14，分支②）**：不可达址 → 未连接+重连横幅+新址请求错误行（override 生效）；恢复默认 → 服务器在线（an09-shots/ 10-11~10-14）；分支①可达址未测（无第二可用址） |
| AN-08-③ | 分享链 media content URI + SEND_MULTIPLE 多文件真机锚（含 Gallery 真实分享） | 用户从 Gallery/文件管理器分享 1/2–4/>10 个文件到 AeroFold | AN-09 卡 B3 / C3；AN-08 T6 D1 偏差 + SEND_MULTIPLE 移交 | **失败-登记（AN-09 2026-10-14，本批未建立成功例）**：分享导入 adb 注入形失败 = F-AN09-5（活体不投递 + 冷启 COPY_FAILED，产品面待定性；真实 Gallery 手点链未测 = AN-11 复验项）；MAX_FILES=9 闸 PASS（SAF 多选形，an09-shots/ 10-10）；pm dump filter=10 与 AN-08 T6 D3 锚一致（c3-pm-dump-filter-count.txt）；MIUI 相册面板不含 AeroFold = F-AN09-7 |
| AN-08-④ | KI-050 低内存 recents 重投观测窗口 | force-stop 后从 Gallery 冷分享，观察无双重投递 | AN-09 卡 C4；AN-08 T9 KI-050 open | **阻断（AN-09 2026-10-14）**：分享导入 adb 注入形失败（F-AN09-5）致 rows 恒 0，无双投递可观测；KI-050 维持 open，待 AN-11 手点链复验 |
| AN-07-⑤ | 蜂窝切换续传腿重跑（同 AC-39，AN-07 ③ 移交） | 用户插 SIM 后重复 AC-39 | AN-09 卡 B1；AN-07 `06-cellular-leg-blocked.txt`；AN-11 复验 `runB1-final.json` + `recv-out/runB1/`（同窗 WiFi 对拍反证腿） | **失败-登记（AN-11 解锁窗复验 2026-10-16，收发对拍+速率判据未取得）**：蜂窝收发对拍+速率腿零字节 ×3 未成立（详见 AC-39 行）；同窗 WiFi 对拍腿 runB1 反证 m2relay 与收发链本身通（40MB/3.998Mbps/0 重传/收发 md5 全等 e9ddeaee…，18:54-18:56）——失败限定于 relay 汇合面时序而非设备网侧；runB1c（19:03）5 连败 `["Closed"]` = 服务器前门死亡窗（F-AN11-4）独立根因，不入本行判据。纯蜂窝腿待 F-AN11-4 稳窗后按 AC-39 步骤补跑 |
| AN-07-⑥ | LAN strict 档 punch_timeout 排障矩阵 | 桌面端 e2e/CLI 配合移动对端，防火墙放行后验证 strict 腿 | AN-09 卡 D1；AN-07 `23-strict-leg-trace.log` | **挂起（AN-09 2026-10-14）**：D1.1 移动端无 strict 开关 PASS（d1-mobile-ui-no-strict-switch.txt）；strict 腿倒在 relay 控制面（punch 未达，`Closed`×3-5 = F-AN09-9 relay 抖动窗口），待稳窗补跑 |
| AN-07-⑦ | FGS 长时静置存活观测（R-A4 补档） | 退后台 + 锁屏，静置 ≥10 min，检查 pid 与传输完成 | AN-09 卡 D2；AN-07 `ra4-t0.txt` / `ra4-t5.txt` / `ra4-t10.txt` | **部分通过（AN-09 2026-10-14）**：锁屏 Dozing 下 t0/t5/t10（20:07:58→20:13:30→20:18:30）pid=23722 恒定 = FGS 10.5min 存活（d2-pid-samples.txt）；传输完成腿未取得（relay 抖动+F-AN09-9，续接收端 DEVICE_AUTH_FAILED = d2b-final-report.json），待稳窗补跑 |
| AN-07-⑧ | F3 取消后 STICKY 僵尸观察 | 取消传输后 dumpsys 观察 AerofoldFgsService 与残留通知 | AN-09 卡 D3；AN-07 `21-cancel-final-trace.log` | **PASS（AN-09 2026-10-14，v0.3.0）**：FGS_CANCEL 码径重放→FGS 立停+通知零残留；T+17min 复查无 STICKY 重启壳（d3-immediate-dumpsys.txt / d3-3min-followup.txt）——AN-07 F3 现象未复现 |
| AN-07-⑨ | M-2 autoResume 缺口补齐（同 AC-38 失败路径） | 杀进程重启，观察 `[auto-resume]` 日志与会话恢复结果 | AN-09 卡 D4；AN-07 `27-autoresume-sessionnotfound-diag.txt` | **复现确认（AN-09 2026-10-14，v0.3.0）**：收腿手动「继续」→「resume-state 上报失败」×2 观测 + PC sender-resume 120s 等窗超时（harness-send-resume-a3.log）；`[auto-resume]` diag 行 release 无 devtools 不可观测——KI-051 维持 open = **待修复** |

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
