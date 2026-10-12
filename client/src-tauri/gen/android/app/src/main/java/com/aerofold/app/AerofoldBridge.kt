package com.aerofold.app

import android.app.Activity
import android.content.Intent
import android.net.Uri
import androidx.core.content.FileProvider
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin
import java.io.File

// AN-06 T2（CTR-A3 探针定案 2026-10-12）：Rust↔Kotlin 桥 = tauri 移动插件形态（否 JNI
// 直连）。本类经反射装载：类路径 com/aerofold/app/AerofoldBridge（= plugin_identifier
// "com.aerofold.app" 点转斜杠 + 类名）+ (Activity) 构造——Rust 侧
// mobile_bridge.rs init() register_android_plugin 两参数须与本类包名/类名同改。
// 命令面（T2）：copyContentUri（GC-A7 picked 副本落地唯一写手）/ openDir（CTR-A6
// 文件管理器 intent，best-effort）；T3 起 FGS 起停/通知/WakeLock 追加（CTR-A3）。

@InvokeArg
class CopyContentUriArgs {
    lateinit var uri: String
    lateinit var dest: String
}

@InvokeArg
class OpenDirArgs {
    lateinit var path: String
}

@TauriPlugin
class AerofoldBridge(private val activity: Activity) : Plugin(activity) {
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
}
