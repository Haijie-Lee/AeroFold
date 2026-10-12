package com.aerofold.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat

// AN-06 T3（CTR-A4/C24 裁定）：前台服务=started service+START_STICKY+**活动期**
// PARTIAL_WAKE_LOCK。杀进程恢复=send_sessions 落盘续传（既有），FGS 重启后空壳等
// 下一会话（CTR-A4 逐字）。本服务只钉 FGS 关联+WakeLock 生命周期：通知体由
// AerofoldBridge.notifyUpdate 同 ID 覆写更新，取消按钮走 ACTION_FGS_CANCEL →
// MainActivity onNewIntent → 插件 trigger → JS → 壳命令 send_cancel/answer_cancel
// （F11 禁直调 core）。**停不归本服务**——停=双计数归零由壳 FGS 管理器查询下令。
//
// T3 审查 M-1 修（「活动期」限定逐字回归）：WakeLock 不在 onCreate 无条件持有——
// 持锁只在活信号路径（fgsStart live 标 / notifyUpdate 非空会话刷新）；STICKY 空壳
// 重启（onStartCommand null intent）不持锁；有界 acquire 30min 且活信号滑动刷新
// （Rust 侧失联=锁终将超时归还，防无界持有）。初始通知「待命」非「传输中」（空壳
// 不撒谎，GC-A5）。
class AerofoldFgsService : Service() {
    companion object {
        const val NOTIF_ID = 17334
        const val CHANNEL_ID = "aerofold-transfer"
        private const val WAKELOCK_TIMEOUT_MS = 30 * 60 * 1000L

        @Volatile
        private var wakeLock: PowerManager.WakeLock? = null

        /** 活信号持锁（幂等+滑动超时刷新）：fgsStart live 标与 notifyUpdate 非空会话调。 */
        fun ensureWakeLock(context: Context) {
            val pm = context.getSystemService(Context.POWER_SERVICE) as PowerManager
            val wl = wakeLock
                ?: pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "aerofold:transfer").also {
                    it.setReferenceCounted(false)
                    wakeLock = it
                }
            wl.acquire(WAKELOCK_TIMEOUT_MS)
        }

        fun releaseWakeLock() {
            wakeLock?.let { if (it.isHeld) it.release() }
            wakeLock = null
        }
    }

    override fun onCreate() {
        super.onCreate()
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            CHANNEL_ID, "传输", NotificationManager.IMPORTANCE_LOW
        )
        channel.setShowBadge(false)
        nm.createNotificationChannel(channel)
        val notification: Notification = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.stat_sys_upload)
            .setContentTitle("AeroFold")
            .setContentText("待命") // M-1 修：空壳不谎报「传输中」（GC-A5）
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()
        startForeground(NOTIF_ID, notification)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // 活信号（fgsStart 带 live 标）才持锁；STICKY 空壳重启（intent=null）不持锁
        if (intent?.getBooleanExtra("live", false) == true) {
            ensureWakeLock(this)
        }
        // CTR-A4：START_STICKY（被杀重启空壳等下一会话）；通知更新不经本服务
        // （Bridge notifyUpdate 同 ID 直写），取消按钮亦不在此收口
        return START_STICKY
    }

    override fun onDestroy() {
        releaseWakeLock()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
