# Android 真机取证：叠加故障纪律与数据清空归因链（2026-10-17）

> **【2026-10-17 当日更正】** §4/§5 的「数据清空」案例结论系**取证路径错误**：App 数据在应用数据根
> `/data/data/<pkg>/`（an02 事实 5），当时只查了 `files/`。复查数据根一切完好，无数据丢失。
> §4 的排除链方法论仍有效，但新增首条铁律：**「数据丢失」取证第一步=数据根，第二步才是 files/**。
> 叠加故障纪律（§1）已实战兑现：00:16 复盘据此把「重选失败」从 KI-059/KI-060 改判 KI-063（relay 建连失败）。

> 史实层。出处：用户物理窗腿A复测连败 + 白屏 + 数据清空（KI-059/060/061/062 同批）。
> 缺陷台账在 docs/known-issues.md；本篇只存方法、坑与验证结论。

## 1. 「绕行法无效」≠ 绕行法错——叠加故障纪律

用户按绕行法（重选文件）操作后仍失败，第一反应不是重申旧结论，而是**拿新证据**。本例实证：
旧缺陷（KI-059 陈旧副本指针）+ 新缺陷（KI-060 选件回执被系统 NPE 吞）叠加，绕行法在执行层被吞。
锚：logcat `E/ActivityThread fail in deliverResultsIfNeeded NullPointerException`（10-17 00:16:05）
紧跟文件选择器返回（00:16:03）；同窗 00:15 三次选件无 NPE。**教训：用户报告与旧根因吻合时，
也要先取执行链证据（回执/日志/时间戳），再断言复发。**

## 2. 文本级屏幕取证：uiautomator dump 优于读图

`adb shell uiautomator dump` + `adb exec-out cat` 直接拿到全屏文本（含 WebView 错误页的
URL 与错误码）——「网页无法打开」类报告第一步就读它，无需视觉席读截图。本例错误页原文
`位于 http://tauri.localhost/ 的网页无法加载，因为：net::ERR_CONNECTION_REFUSED` 一步定性：
是 Tauri 内嵌界面加载失败，**不是外网/服务器问题**。

Git Bash 坑（与 2026-10-09 an02 同源复发）：`adb shell cat /sdcard/...`、`df /data` 的设备路径
被 MSYS 改写成 `C:/Program Files/Git/...`——凡 adb 参数带 `/` 开头设备路径，一律 `MSYS_NO_PATHCONV=1` 前缀。

## 3. tauri.localhost 白屏机制与自愈路径

ERR_CONNECTION_REFUSED 出现 = `RustWebViewClient.shouldInterceptRequest` 未拦截（
`Rust.assetLoaderDomain` 与 `Rust.handleRequest` 双 null = Rust 内核未注册 webview），
请求落到真实网络 localhost:80。`onReceivedError` 自愈分支条件 `request.url != lastInterceptedUrl`
对**同 URL 首载失败**不触发，故停在错误页。验证结论：`adb shell am force-stop` + `am start`
+ 12s 后界面全量回归（10-17 00:33 实证）——白屏偶发可自愈，非砖。

## 4. MIUI 强杀特征与数据清空归因排除链

- SwipeUpClean 强停锚：logcat `ProcessSceneCleaner SwipeUpClean: force-stop` + `Killing <pid> ... due to SwipeUpClean`。
  强停 ≠ 清数据：shared_prefs 旧文件（10-14）存活可直接排除「清除数据/pm clear」。
- 归因排除链（本例产物）：①shared_prefs/旧文件存活 ⇒ 非 pm clear；②files/ 根文件（profileinstaller）
  存活、应用自有目录（aerofold/、picked/、mirror-cache/、aerofold-debug.log/）全消失 ⇒ 选择性目录删除；
  ③app 代码删除面全审计（`remove_dir_all|remove_file` 全 grep、逐条判 test/生产）——cache_gov 有
  state.json 门、picked 有 remove_file+starts_with 红线 ⇒ 代码排除；④身份其时在（WS auth 成功时间戳）
  ⇒ 删除窗口可夹逼。**仍未定凶手**（嫌疑=MIUI 垃圾清理或未知路径），下轮真机 fs watchdog 取证。

## 5. 身份丢失的表现

identity.json 丢失 ⇒ App 静默离线（WS auth IDENTITY_MISSING），UI 无任何「请重新注册」提示——
诊断时勿把「离线」只往网络方向想，先 `run-as ... ls files/aerofold` 查身份在不在。
