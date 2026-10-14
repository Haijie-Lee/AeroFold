package com.aerofold.app

import android.Manifest
import android.app.Activity
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Build
import android.webkit.WebView
import androidx.core.app.NotificationCompat
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.PluginManager
import java.io.File
import org.json.JSONArray

// AN-06 T2（CTR-A3 探针定案 2026-10-12）：Rust↔Kotlin 桥 = tauri 移动插件形态（否 JNI
// 直连）。本类经反射装载：类路径 com/aerofold/app/AerofoldBridge（= plugin_identifier
// "com.aerofold.app" 点转斜杠 + 类名）+ (Activity) 构造——Rust 侧
// mobile_bridge.rs init() register_android_plugin 两参数须与本类包名/类名同改。
// 命令面（T2+T3）：copyContentUri/openDir（T2）；fgsStart/fgsStop/notifyUpdate/
// requestNotifPermission（T3，CTR-A3 命令面清单：FGS 起停+通知更新/取消+WakeLock——
// WakeLock 由 AerofoldFgsService 生命周期持有）。

@InvokeArg
class CopyContentUriArgs {
    lateinit var uri: String
    lateinit var dest: String
}

@InvokeArg
class OpenDirArgs {
    lateinit var path: String
}

@InvokeArg
class FgsNotifyArgs {
    lateinit var title: String
    lateinit var body: String
    var session_ids: ArrayList<String>? = null
    // AN-11 T4：进度百分比（0..100 有效；-1=无进度面——进度值恒由 Rust 侧发全量键，
    // 免缺键时 Kotlin 默认值歧义）。有效即 NotificationCompat.setProgress(100, v, false)
    // ——通知卡进度条与 contentText 同帧推进（F-AN09-6 根因修复的 Kotlin 半边）
    var progress: Int = -1
}

@TauriPlugin
class AerofoldBridge(private val activity: Activity) : Plugin(activity) {
    companion object {
        // 通知取消按钮 → MainActivity（singleTask onNewIntent）→ PluginManager →
        // 本类 onNewIntent → trigger → JS → 壳命令（F11：清档+计数语义在壳命令面）
        const val ACTION_FGS_CANCEL = "com.aerofold.app.action.FGS_CANCEL"
    }

    // AN-08 T6（C9）冷臂暂存位：@Volatile 必带——load() 主线程写、@Command IPC 线程读，
    // 跨线程可见性靠它；null=无 pending（take_pending_share 空数组语义源）。
    @Volatile
    private var pendingShare: List<String>? = null

    // GC-A7（CTR-A2）：SAF URI → dest 流拷贝。resolve()=成功（size 由 Rust 侧拷贝后
    // fs 实测回填——「size 权威」钉 Rust，禁双源）；reject(msg, code) 显式失败（code
    // 面 COPY_FAILED，Rust invoke_err 原样透传 CmdError.code——F10 行内只显 code）。
    // 半成品 dest（异常中断）由 Rust 侧启动孤儿清扫兜底，此处不回滚。
    @Command
    fun copyContentUri(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(CopyContentUriArgs::class.java)
            val uri = Uri.parse(args.uri)
            val dest = File(args.dest)
            dest.parentFile?.mkdirs()
            val input = activity.contentResolver.openInputStream(uri)
            if (input == null) {
                invoke.reject("cannot open source stream", "COPY_FAILED")
                return
            }
            input.use { src ->
                dest.outputStream().use { dst -> src.copyTo(dst) }
            }
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "copy failed", "COPY_FAILED")
        }
    }

    // CTR-A6（T2）：文件管理器 intent best-effort——FileProvider URI + ACTION_VIEW
    // （目录 MIME）。无 handler/无文件管理器→reject OPEN_DIR_FAILED（GC-A5 禁假成功，
    // Rust 壳把 code 透给 UI）。file_paths.xml root-path 臂覆盖 app 数据根（received/
    // 不在 files/ 下——CTR-A6 recv 根排布）。
    @Command
    fun openDir(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(OpenDirArgs::class.java)
            val dir = File(args.path)
            if (!dir.isDirectory) {
                invoke.reject("not a directory", "RECV_DIR_NOT_DIR")
                return
            }
            val uri: Uri =
                FileProvider.getUriForFile(activity, activity.packageName + ".fileprovider", dir)
            val intent = Intent(Intent.ACTION_VIEW)
            intent.setDataAndType(uri, "vnd.android.document/directory")
            intent.addFlags(
                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK
            )
            activity.startActivity(intent)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "no handler", "OPEN_DIR_FAILED")
        }
    }

    // ---- T3（CTR-A4/A5）：FGS 起停 + 持久通知 + 运行时权限 ----

    // FGS 起（CTR-A4）：started service——onCreate 内 startForeground；live 标=
    // 活信号（M-1 修：WakeLock 只在活信号路径持——服务 onStartCommand 据此持锁，
    // STICKY 空壳重启不持锁）。重复起=幂等（服务已跑时 startService 仅重投递）。
    @Command
    fun fgsStart(invoke: Invoke) {
        try {
            val intent = Intent(activity, AerofoldFgsService::class.java)
            intent.putExtra("live", true)
            activity.startForegroundService(intent)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "fgs start failed", "FGS_START_FAILED")
        }
    }

    // FGS 停（CTR-A4）：停令只来自壳 FGS 管理器（双计数归零）——通知按钮不在此收口。
    // T3 审查 L-1 修：stopService 后补 nm.cancel——兜死「stop 后落地」的晚到 notify
    // 孤儿（setOngoing 不可划掉）与一切残留通知。
    @Command
    fun fgsStop(invoke: Invoke) {
        try {
            activity.stopService(Intent(activity, AerofoldFgsService::class.java))
            val nm = activity.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            nm.cancel(AerofoldFgsService.NOTIF_ID)
            AerofoldFgsService.releaseWakeLock()
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "fgs stop failed", "FGS_STOP_FAILED")
        }
    }

    // 持久通知更新（CTR-A4）：同 ID 覆写（FGS 关联不断）。取消按钮=ACTION_FGS_CANCEL
    // → MainActivity onNewIntent → 本类 onNewIntent → trigger("fgs-cancel")（事件桥
    // 双向；webview 不在=吞失败纪律）。POST_NOTIFICATIONS 未授时 notify 静默无效=
    // CTR-A5 降级态（无通知 FGS），非错误。
    @Command
    fun notifyUpdate(invoke: Invoke) {
        try {
            val args = invoke.parseArgs(FgsNotifyArgs::class.java)
            val nm = activity.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
            val cancelIntent = Intent(activity, MainActivity::class.java).apply {
                action = ACTION_FGS_CANCEL
                args.session_ids?.let { putStringArrayListExtra("session_ids", it) }
                addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP)
            }
            val cancelPending = PendingIntent.getActivity(
                activity, 0, cancelIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            val notification = NotificationCompat.Builder(activity, AerofoldFgsService.CHANNEL_ID)
                .setSmallIcon(android.R.drawable.stat_sys_upload)
                .setContentTitle(args.title)
                .setContentText(args.body)
                // AN-11 T4（F-AN09-6）：progress∈0..100 才挂进度条——setProgress 在
                // 通知覆盖更新时可随 contentText 同帧推进（原版从不调 setProgress）
                .let { b ->
                    if (args.progress in 0..100) b.setProgress(100, args.progress, false) else b
                }
                .setOngoing(true)
                .setOnlyAlertOnce(true)
                .addAction(0, "取消", cancelPending)
                .build()
            nm.notify(AerofoldFgsService.NOTIF_ID, notification)
            // M-1 修：非空会话=活信号，滑动刷新 WakeLock 有界持锁（30min 超时兜底）
            if (!args.session_ids.isNullOrEmpty()) {
                AerofoldFgsService.ensureWakeLock(activity)
            }
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "notify failed", "NOTIFY_FAILED")
        }
    }

    // POST_NOTIFICATIONS 运行时请求（CTR-A5）：首传前由壳触发，**不阻断传输**——
    // 结果仅决定通知面降级。API<33 通知免权限=恒 granted；API≥33 经 PluginManager
    // 既有 launcher（请求结果回调 resolve）。
    @Command
    fun requestNotifPermission(invoke: Invoke) {
        if (Build.VERSION.SDK_INT < 33) {
            val res = JSObject()
            res.put("granted", true)
            invoke.resolve(res)
            return
        }
        if (activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED
        ) {
            val res = JSObject()
            res.put("granted", true)
            invoke.resolve(res)
            return
        }
        PluginManager.requestPermissions(
            arrayOf(Manifest.permission.POST_NOTIFICATIONS)
        ) { permissions ->
            val res = JSObject()
            res.put(
                "granted",
                permissions[Manifest.permission.POST_NOTIFICATIONS] == true
            )
            invoke.resolve(res)
        }
    }

    // AN-11 T1：计量探测代理（checkup.rs network_cost_hint android 臂消费）——
    // ConnectivityManager.isActiveNetworkMetered 二值确定（映射 true→(true,true)/
    // false→(false,true) 在 Rust 侧 cost_hint_from_raw 收口，本位只回布尔）；
    // ACCESS_NETWORK_STATE 缺失即 SecurityException → reject（Rust 侧降级恒确认）。
    @Command
    fun networkMetered(invoke: Invoke) {
        try {
            val cm = activity.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            val res = JSObject()
            res.put("metered", cm.isActiveNetworkMetered)
            invoke.resolve(res)
        } catch (e: Exception) {
            invoke.reject(e.message ?: "network metered query failed", "NETWORK_METERED_FAILED")
        }
    }

    // AN-11 T3：计量切换回调桥（registerDefaultNetworkCallback——minSdk 24 达标）。
    // 能力面变化即回读 isActiveNetworkMetered 比对上次观测（@Volatile 跨线程：
    // 回调在框架线程、@Command 在 IPC 线程），变化才 trigger("network-metered-changed")
    // ——JS 侧只消费 unmetered→metered 臂，Kotlin 恒报双向往返不筛方向（筛在 JS）。
    // registerDefaultNetworkCallback 挂 onCapabilitiesChanged（覆盖 VPN/WiFi↔蜂窝全
    // 切换形态；onAvailable 首个网络就绪也会带能力帧，同一回读路径）。审查 R3 修：
    // 回读单源=isActiveNetworkMetered（与 T1/T2 探测同源——NOT_METERED 能力反读在
    // 省电模式/策略覆盖场景可与 isActiveNetworkMetered 分叉；回调闭包捕获 cm 直读）。
    // 未监听时 trigger 无消费者 = 吞失败纪律（fgs-cancel 判例同款）；watch 幂等
    // （已注册直接 resolve，重复注册 NetworkCallback 会 crash——每 callback 实例
    // 一次 unregister/register 是合法的，但重复注册同实例抛异常，故闸住）。
    @Volatile
    private var lastMetered: Boolean? = null

    @Volatile
    private var netWatchRegistered = false

    @Command
    fun watchNetworkMetered(invoke: Invoke) {
        try {
            if (netWatchRegistered) {
                invoke.resolve()
                return
            }
            val cm = activity.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            lastMetered = cm.isActiveNetworkMetered
            cm.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(
                    network: android.net.Network,
                    networkCapabilities: android.net.NetworkCapabilities
                ) {
                    // 只借能力帧当变更信号，值仍取 isActiveNetworkMetered 单源（R3）
                    reportMeteredChange(cm.isActiveNetworkMetered)
                }
            })
            netWatchRegistered = true
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject(e.message ?: "network watch failed", "NETWORK_WATCH_FAILED")
        }
    }

    // 回调线程 → 事件桥：值变化才 trigger（高频 onCapabilitiesChanged 降噪）；
    // lastMetered 读改写竞态最坏多 trigger 一次同值帧，JS 侧幂等无害。
    private fun reportMeteredChange(metered: Boolean) {
        val prev = lastMetered
        lastMetered = metered
        if (prev == metered) return
        val payload = JSObject()
        payload.put("metered", metered)
        trigger("network-metered-changed", payload)
    }

    // 通知取消按钮回流（事件桥双向 Kotlin→JS）：trigger 到 registerListener 注册的
    // 通道（webview 亡=无监听者即吞，EventBridge 吞失败纪律）。session_ids=控制面
    // 载荷（非遥测面——G4 管日志/指标/git；本通道进程内直连不落盘），JS 收后逐 id
    // 走壳命令 send_cancel/answer_cancel（幂等，陈旧 id 无害）。
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (intent.action == ACTION_FGS_CANCEL) {
            val payload = JSObject()
            val ids = intent.getStringArrayListExtra("session_ids") ?: arrayListOf()
            payload.put("session_ids", JSONArray(ids))
            trigger("fgs-cancel", payload)
        }
        // AN-08 T6（C9）热臂：活 activity 收新分享 intent → trigger("share-intent")。
        // 空列表零触发（负路径「无 extra」静默语义）；冷启动 share 走 load() 暂存臂，
        // 不经此处（singleTask 冷启只走 onCreate，无 onNewIntent——D-C 补记）。
        val uris = extractShareUris(intent)
        if (uris.isNotEmpty()) {
            val payload = JSObject()
            payload.put("uris", JSONArray(uris))
            trigger("share-intent", payload)
        }
    }

    // AN-08 T6（C9/D-C）冷臂：插件 load() 读初始 intent（webview 未起时 trigger 必丢
    // ——pull 设计：暂存 → JS 就绪后 take_pending_share 拉取，杀队列竞争）。
    // load() 在主线程、@Command 在 IPC 调用线程，pendingShare 跨线程可见性靠 @Volatile。
    override fun load(webView: WebView) {
        val uris = extractShareUris(activity.intent)
        // null=无 pending（非分享冷启/负路径无 extra 均落 null）
        if (uris.isNotEmpty()) pendingShare = uris
    }

    // 分享 intent 统一提取（SEND/SEND_MULTIPLE 臂内分支合一——SEND_MULTIPLE 多文件
    // 真机锚裁剪至 AN-09 测试卡，码径同源故单 SEND 覆盖）：非分享 action 恒空列表。
    // 声明型推断（val uri: Uri? = ...）非 reified 扩展——不赌 core-ktx 传递在位。
    @Suppress("DEPRECATION") // plan 明确许用 deprecated getParcelableExtra（API33+ 标记
    // 弃用但全 API 面保留；IntentCompat 形需 androidx.core≥1.10 编译期实证，不赌）
    private fun extractShareUris(intent: Intent?): List<String> {
        if (intent == null) return emptyList()
        val action = intent.action
        if (action != Intent.ACTION_SEND && action != Intent.ACTION_SEND_MULTIPLE) {
            return emptyList()
        }
        val uris = ArrayList<Uri>()
        if (action == Intent.ACTION_SEND_MULTIPLE) {
            // 禁 getStringArrayListExtra：EXTRA_STREAM 是 Parcelable ArrayList<Uri>，
            // String 强转的 ClassCastException 会被吞成静默空列表
            val list: ArrayList<Uri>? = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM)
            if (list != null) uris.addAll(list)
        } else {
            val uri: Uri? = intent.getParcelableExtra(Intent.EXTRA_STREAM)
            if (uri != null) uris.add(uri)
        }
        return uris.map { it.toString() }
    }

    // AN-08 T6（C9）冷臂拉取件：**恒 resolve 不 reject**（无 pending=空数组——JS 侧
    // 判空收敛）；拉后即清（pendingShare 置 null，重复拉取得空数组=二次拉取断言锚）。
    // 方法名钉死 snake_case：PluginHandle 按 method.name 反射分派（Rust 侧
    // run_mobile_plugin("take_pending_share") 逐字对名）。
    @Command
    fun take_pending_share(invoke: Invoke) {
        val res = JSObject()
        // 局部 val 先钉 List<String>：elvis+空列表内联进 JSONArray 重载构造器时类型
        // 变量 T 推断不收敛（本机 280:51 编译实证）
        val uris: List<String> = pendingShare ?: emptyList()
        res.put("uris", JSONArray(uris))
        pendingShare = null
        invoke.resolve(res)
    }
}
