# Android 构建与部署手册（AN-06 编译/部署面）

> 最后更新：2026-10-13
> [MODIFIED 2026-10-13] NDK 版本锚按 AN-08 T6 实证修订为 28.1；补充 am start 显式组件启动校验与发布包 sideload 前置注记。
> 用途：在 Windows/Git Bash 环境下复现 AeroFold Android 壳层的编译、出包与安装启动。
> 范围边界（F14 修）：**出包链固件（发布签名、多渠道 ABI 集、APK/AAB 上架形态）归 AN-09 收录**；本册只覆盖 AN-06 所需的编译闸、本地调试包构建与部署面。

## 环境三件套（Android 编译闸）

以下三条 env 为 `cargo build --target aarch64-linux-android` 与 `tauri android build` 的硬门槛，缺一不可（plan §2 验证口径⑥ / F8 修）。建议写进 `.gotmp/an06-env.sh` 一类的本地脚本，不要手敲。

```bash
# 1) NDK 钉 28.1.13356709
#    tauri CLI 实选 NDK 28.1（AN-08 T6 实测），env 必须显式指向同版本，否则 cargo 链接器
#    与 tauri 内部解析的 NDK 分叉会导致混编或符号找不到。
export ANDROID_NDK_HOME="C:/Users/Administrator/AppData/Local/Android/Sdk/ndk/28.1.13356709"

# 2) NDK clang bin 入 PATH
export PATH="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/windows-x86_64/bin:$PATH"

# 3) Cargo linker 必须用绝对路径
#    Git Bash 下只传 `aarch64-linux-android21-clang.cmd` 会解析失败，须钉绝对路径。
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="C:/Users/Administrator/AppData/Local/Android/Sdk/ndk/28.1.13356709/toolchains/llvm/prebuilt/windows-x86_64/bin/aarch64-linux-android21-clang.cmd"
```

活样例见本机 AN-06 T2 实测残留脚本 `.gotmp/an06-t2-aarch64.sh`（**`.gotmp/` 被 gitignore 不随仓**——复现以上方内联 env 块为准）。

## 磁盘与缓存重定向（避 C: 红线 + Gradle 代理）

本机 C: 盘余量紧张（AN-01 K2 实证仅 12G），Gradle 缓存与 AVD 必须落 F:；Gradle wrapper 大文件直连会断流（AN-01 K4），须走 7897 代理。

```bash
# Gradle 用户缓存落 F:，避免默认 C:/Users/.../.gradle
export GRADLE_USER_HOME="F:/workspaces/AeroFold/.gotmp/gradle-home"

# AVD 镜像落 F:，避免默认 C:/Users/.../.android/avd
export ANDROID_AVD_HOME="F:/workspaces/AeroFold/.gotmp/avd"

# 代理走 Clash 7897（AN-01 §2 通道分裂实测）
export http_proxy="http://127.0.0.1:7897"
export https_proxy="http://127.0.0.1:7897"
```

代理落位 = **`$GRADLE_USER_HOME/gradle.properties`**（K4 实证位置=用户缓存级；本机即
`.gotmp/gradle-home/gradle.properties` 四条 systemProp。**勿动项目级**
`gen/android/gradle.properties`——tauri 默认 jvmargs 已在，重复声明 `org.gradle.jvmargs`
会产生重复键）：

```properties
systemProp.http.proxyHost=127.0.0.1
systemProp.http.proxyPort=7897
systemProp.https.proxyHost=127.0.0.1
systemProp.https.proxyPort=7897
```

wrapper 分发下载的超时经 `JAVA_OPTS` 放宽（an01 实证生效位——daemon 的 jvmargs
不作用于 wrapper 下载）：

```bash
export JAVA_OPTS="-Dgradle.wrapper.networkTimeout=60000"
```

## Rust aarch64 编译闸（AN-06 核心门控）

cwd=`client/src-tauri`，执行前必须 source 上节 env 三件套。

```bash
cd /f/workspaces/AeroFold/client/src-tauri
cargo build --target aarch64-linux-android --lib
```

期望锚：exit 0、0 error（AN-06 §2 基线；AN-02 9b9056e 门控已在树）。

## Tauri Android 调试包构建

cwd=`client/src-tauri`，前置 env 三件套 + 磁盘/代理变量同上。

```bash
cd /f/workspaces/AeroFold/client/src-tauri
npm run tauri -- android build --debug --apk --target aarch64 --target x86_64
```

期望锚：
- 产物 `gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk` 存在。
- tauri CLI 解析到的 NDK 须为 28.1.13356709；若发现 27.1 残留混编，检查 `ANDROID_NDK_HOME` 与 `ndk.dir` 强制项（AN-08 T6 实测修订）。
- universal APK 同时含 `aarch64` 与 `x86_64` 两个 ABI 的 `.so`（AN-02 learnings 条 1）。

## 部署与启动

### 1. 目标设备确认

```bash
adb devices -l
```

期望锚：列出目标设备 serial 与状态 `device`。

### 2. 安装 APK

```bash
cd /f/workspaces/AeroFold/client/src-tauri
adb install -r gen/android/app/build/outputs/apk/universal/debug/app-universal-debug.apk
```

期望锚：`Success`。

### 3. 显式组件启动

monkey `LAUNCHER` 启动存在首启时序问题，可能导致 `pidof` 空判；显式组件启动更可靠（AN-01 §6 实测）。

```bash
adb shell am start -n com.aerofold.app/.MainActivity
```

期望锚：命令返回 `Starting` 且无异常；`adb shell pidof com.aerofold.app` 返回非空 pid。

> 显式组件启动优于 monkey `LAUNCHER`：首启时序更可控，避免 `pidof` 空判（AN-01 §6 实测）。发布包 sideload 后的无 reverse 冒烟步骤见 `.campaign/program/AN-09-manual-test-card.md` P4。

### 4. 日志快速验证

```bash
adb shell pidof com.aerofold.app
adb logcat -d | grep -i "AeroFold\|nativeloader\|chromium" | tail -20
```

期望锚：logcat 出现 `nativeloader: Load ... lib/x86_64/libaerofold_ui_lib.so ... ok` 或对应 aarch64 路径，以及 chromium webview 加载成功日志（AN-01 §6 模拟器档实证）。

## MSYS/Git Bash 调 adb 纪律

- 带 Android 设备路径（如 `/sdcard/...`）的 adb 命令前置 `MSYS_NO_PATHCONV=1`，否则路径被 Git Bash 改写成 `C:/Program Files/Git/sdcard/...`（AN-02 learnings 条 12）。
- 转换关闭时，`adb push` 的源参数用 Windows 形 `F:\...`，不要用 `/f/...`。

示例：

```bash
MSYS_NO_PATHCONV=1 adb push F:\workspaces\AeroFold\fixtures\sample.bin /sdcard/Download/
```

## 坑位登记（K1-K5，逐条抄自 `.campaign/evidence/android/an01-toolchain-spike.md` §8）

- **K1**（an01-toolchain-spike.md L82）：`cmd | tail` 管道会吃掉 exit code 并截断日志——后台长命令一律用 `> file 2>&1` 全量落盘，不要走管道。
- **K2**（an01-toolchain-spike.md L83）：AVD 默认落 C:，本机 C: 仅余 12G——`ANDROID_AVD_HOME` 必须指向 F: 盘。
- **K3**（an01-toolchain-spike.md L84）：`npm create tauri-app`（create-tauri-app 4.7.4 win32）在本机 spawn 失败（npm 通道正常，二进制自身问题）——hello 类工程须手写最小五件绕开。
- **K4**（an01-toolchain-spike.md L85）：gradle wrapper 大文件直连断流（HEAD 通不等于 bulk 通）——`GRADLE_USER_HOME/gradle.properties` 代理化 + `networkTimeout` 放宽。
- **K5**（an01-toolchain-spike.md L86）：sdkmanager 19.0 读 Android Studio 新版 SDK XML v4 会报 warning，非阻断，功能实测正常。

## 相关文档

- `.campaign/evidence/android/an01-toolchain-spike.md` §8 —— K1-K5 原始出处。
- `docs/learnings/2026-10-09-an02-tauri-android-facts.md` —— universal APK、NDK 钉版、`app_data_dir()` 语义、MSYS_NO_PATHCONV 等平台事实。
- `docs/plans/2026-10-10-an06-shell-android-plan.md` §5-T6 / 验证口径⑥ —— 本册任务来源与 env 三件套定义。
