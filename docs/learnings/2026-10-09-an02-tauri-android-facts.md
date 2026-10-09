# AN-02 彩排：Tauri 2 Android 真机全链事实集

> 来源：aerofold-android 程序 AN-02（2026-10-09，rehearsal golden，verdict concerns）。
> 证据全文 = `.campaign/evidence/android/an02-shell-rehearsal.md`（F1-F14 逐条带实测）；
> 本文只收**跨单元/跨项目可复用的平台事实与方法论**，程序内消耗品不进。

## 一、Tauri 2 Mobile 构建面事实

1. **`tauri android build --apk --target aarch64 --target x86_64` 产单个 universal APK**（双 ABI .so 各约 255MB 打进同一包，debug 总 521MB）——出包单元不必按 ABI 分包，但包体预算要按「ABI 数 × 单 ABI 体积」估。
2. **tauri CLI 自选 NDK 绕开环境钉版**：env 钉 27.1.12297006（CC/AR/LINKER target-scoped 六变量全设），CLI 仍解析到 NDK 28.1.13356709 编过（与 27.1 混编绿=侥幸）。出包/CI 须 `ndk.dir` 强制，env 钉版对 tauri CLI 无效。
3. **`#[cfg(desktop)]` 门控是裁剪桌面-only 面的正解**（tauri-build 发出 desktop/mobile cfg）：12 错工作面（tray×5/autostart×3/窗口事件等）封闭在 lib.rs+commands.rs 两份文件、双目标（host+aarch64）首遍编译零错。tauri-plugin-autostart 2.6.0 crate 本体整个 `#![cfg(not(any(android,ios)))]`，只需门控使用面；`toggle_autostart` 做双形态（desktop 真 / not(desktop) 存 settings 镜像的 stub）可保 generate_handler 清单不变。
4. **冷构建一过性竞态实录**：src-tauri target 全冷（339 编译任务）首跑报「crate reqwest required to be available in rlib format」exit 101（rlib 实际已在盘上，mtime 在窗口内），重跑即绿 147 test。判据=同命令原样重跑，绿则归档勿当回归修。

## 二、Android 平台语义事实（与桌面直觉相左处）

5. **`app_data_dir()` on Android = 应用数据根**（`/data/data/<pkg>/`），**不是** `files/`——identity 落在 `<root>/aerofold/identity.json`。找「丢失」的私有文件先查数据根再查 files/。
6. **tauri-plugin-dialog `open()` on Android 只回 `content://` URI**，不回 fs 路径——任何「拿到路径再 stat/read」的桌面管线假设在 SAF 世界结构性断裂（本程序 F1 阻断级缺口的根）。发送/读取类功能必须有 content://→可读流（或缓存副本）翻译层，这是设计项不是 bug。
7. **`adb push` 的文件 SAF 选择器不可见**——push 不触发 MediaStore 注册；须补 `am broadcast -a android.intent.action.MEDIA_SCANNER_SCAN_FILE -d file:///sdcard/...`（广播后 MediaStore 可查行）。MIUI 的 SAF picker 还隐藏「下载」root，走「文档」分类 + 搜索框按文件名找。
8. **MIUI/13 真机后台网络管控会拍振长连**：WS presence ~50-70s 周期断重连（心跳×服务端 idle 死判错配是主要嫌疑，KI-047 立案待查）。移动端在线判定逻辑设计时按「连接会周期性死」为常态前提。

## 三、Android UI 自动化取证基座（三通道分工）

9. **uiautomator dump 看得见 WebView a11y 树**（Tauri WebView 内容入 a11y 节点）——元素存在性/文本断言用它，无需截图。
10. **CDP 全量 Runtime.evaluate 通道**：`adb forward tcp:<port> localabstract:webview_devtools_remote_<pid>` → fetch `:port/json` 取 page target → WebSocket 发 `Runtime.evaluate`（awaitPromise+returnByValue）。debug 构建可用。注意：**`withGlobalTauri` 关闭时 `window.__TAURI__` 不存在**，用 `window.__TAURI_INTERNALS__.invoke(cmd, args)`；React 受控输入须 native value setter + `new Event('input',{bubbles:true})`；role=radio 的 div 靠 React 委托（`el.onclick===null`，直接 `.click()` 即可）。
11. **CDP 合成点击没有 user-gesture，打不开 SAF picker**（F13）——系统 UI 交互必须物理注入 `adb shell input tap x y`（CSS 坐标 × dpr 换算，本机 dpr=2.75）。结论：**断言走 uiautomator/CDP，系统手势走物理 tap，双通道缺一不可**。

## 四、MSYS/Git Bash 调 adb/python 纪律

12. 带 Android 设备路径（`/sdcard/...`）的 adb 命令一律前置 **`MSYS_NO_PATHCONV=1`**——否则 `/sdcard/x` 被路径转换改成 `C:/Program Files/Git/sdcard/x`。转换关闭时 **adb push 的源参数须用 Windows 形** `F:\...`（`/f/...` 不再被转换，adb 不认识）。Windows python 脚本内同理用 `F:\...` 不用 `/f/...`。

## 五、彩排方法论回执

13. **plan-review 的「首败预测」可以被 plan 修复预先消解**：本单元首败预测（S1 cargo check 撞 E0308/E0599）因审查发现的 F1/F2（stub 返回型/缺 Manager import）在落 plan 前修掉，执行期零触发——预测行不是算命，是 plan 质量的最后一道探针。
14. **彩排纪律（发现物全走 collect、单元内零修复循环）在真机上成立**：14 件发现物（含 1 阻断级产品缺口）全部带回编排面，单元内唯一动手的是链前置（12 错 cfg-out+构建环境）——golden 彩排的价值恰在「不顺手修」，缺口清单比修补后的绿分值钱。
15. **模拟器视觉档脆弱**：521MB 安装 + swiftshader 渲染负载下 SystemUI ANR、activity 服务短暂消失（uptime 3h 时钟冻结），app 待 settle 后自愈——模拟器只配做「装得上、起得来」档，渲染/交互断言以真机为准（与 R4 真机档裁定互证）。
