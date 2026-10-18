# Tauri 桌面 CDP 驱动通道废案 / Win32 GUI 驱动四坑 / 瞬态 UI 取证窗特性 / G4 取证管线密钥卫生

> 来源：2026-10-18-lan-path-observability（caliber ML，T5 真机验证剧本）。三条均有实证出处
> （progress.md Ruling-11/11修正/13，task-5-report.md HB-3/HB-6，task-5-review.md Important-2）。
> §四来源：2026-10-18-nat-traversal-two-way（T6 G4 事故 fix loop Ruling-10 + 终审 M-1；
> Ruling-12 收尾批回写，2026-10-19）。

## 何时需要

- 想给已装 Tauri 桌面应用开 CDP/远程调试口（自动化驱动、invoke 注入）时；
- 写 Win32/UIA 脚本驱动桌面应用（原生文件对话框、焦点、截图）时；
- 给瞬态 UI 元素（徽标/进度/吐司）设计真机取证与验收口径时；
- 设计含密钥 UI 的应用之取证/截图管线与 key-scan 清单（G4 密钥卫生三纪律）时。

## 一、WebView2 env 变量启动口会被 wry 显式参数整体废掉（平台级）

`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=N` 环境变量包装启动
**不生效**：wry 0.57.0（Cargo.lock 钉版）`src/webview2/mod.rs:300/333` 恒显式
`set_additional_browser_arguments`（其默认表 `--noerrdialogs` 等在浏览器进程命令行可见），
WebView2 loader 在应用**显式传参时不消费该 env**——两法复核（bash env 前缀 + 批处理内置
set）命令行均无目标参数，桌面 CDP/invoke 驱动全灭。

- 纪律：**「env 包装改浏览器参数」类方案先核对 WebView 框架是否显式传参**（wry 系恒显式，
  env 形废案）；真要开调试口需源码级改 wry 参数或换 WebView2 版本策略，属仓库改动，
  与「零仓库改动驱动」目标冲突——此时直接走 GUI 驱动通道更省。判例与版本相关（wry 升版
  需复核），详见 Ruling-11 修正行。

## 二、Win32 GUI 驱动四坑（复用工位判例）

T5 桌面侧以 UIA+Win32 消息驱动替代 CDP，四坑实录（af-drive.ps1/af-pick*.ps1 演化史）：

1. **原生对话框挂 Tauri Window 的 UIA CHILD 层**——`RootElement.Children` 扫不到，
   曾致「对话框不存在」假象；须 EnumWindows 找 `#32770[打开]` 再 EnumChildWindows 全后代。
2. **PrintWindow 对 owned 窗口全盲**——主窗截图不含其拥有的对话框，多轮「对话框已关」
   误判根因；判对话框在否要对对话框句柄单独取。
3. **SendKeys 快速键入吞字符**——长路径键入后半截丢失致无效路径；原生文件名框用
   `WM_SETTEXT` 更稳（ComboBoxEx32 内层 Edit 无 ValuePattern，GetWindowText 跨进程
   caption 缓存还会读空=假象，WM_SETTEXT/读回以消息为准）。
4. **前台锁策略**——裸 SetForegroundWindow 被静默拒绝；AttachThreadInput 联合前台线程
   置前才成。另：PS5.1 把无 BOM 的 UTF-8 中文注释脚本按 ANSI 误读可致类型加载断裂。

## 三、瞬态 UI 元素的取证窗特性 → 证据口径必须收窄到「实际拍到的」

K9 徽标只在 transferring 态渲染、失败同秒结束——真机失败轮**结构性拍不到徽标**；
接收链在 path-established 前失败时手机侧连信息行都不出现（拍到的是密钥屏，且归档命名
易误导）。审查席据实把「K9 全字段实证」降级为「K10 diag 六键实证+桌面信息行截图判读」。

- 纪律：①声称「UI 元素真机实证」前先核**渲染条件×失败时序**是否有取证窗；②取证命名与
  实际内容必须逐张判读核对（命名≠内容，误导性命名会一路传进结论）；③断言收窄到证据实
  支撑的口径不丢交付价值（本例核心交付=K10 diag 六键，UI 面部分成立即如实写部分）。
  与 2026-10-17 ki-fixbatch learnings §三「报告准确性同模式」同族：弱执行者的「全字段
  实证」=未验证声称。

## 四、G4 取证管线密钥卫生：截「无钥屏」是管线，遮盖/删除只是兜底

T6 终审 Critical（G4 红线）：11 张证据截图含明文临时密钥（6 张发送端输入框完整 8 位钥+
5 张接收端密钥卡活钥倒计时），而收口报告「含钥截图已删/清理全」声明失实——fix loop 才补
全量 sweep+像素级遮盖+密钥轮换（Ruling-10 五项）。同批终审 M-1 再证 scratch 同面：T1 的
t1-key-screen 等 3 张截图把过期临时钥明文留在 .gotmp，首轮 key-scan 只扫证据目录未含
scratch。两起同根：取证管线没有「钥不入画面」的默认构图，卫生靠事后补救补不出来。

- 纪律：①**取证管线默认截「无钥屏」**——发送端输入框、接收端密钥卡等含钥 UI 不入截图
  构图（时机错开/画面裁剪），遮盖与删除只是兜底不是管线；②**key-scan 范围必须含
  scratch（.gotmp）与证据全域**（含扫描件自身——T6 fix R2 自反判例：全域终扫抓获扫描
  件内引述残留后归零）；③**计数/清单自证必须带排除口径与逐件清单**——「N 件零命中」
  不写排除口径=不可自复现（收尾批 sweep 判例：95 张截图面逐件×处置×判定+排除面 1045
  张口径落单，清单随 scratch 生命周期，方法可复用）。
