package app.tauri.ptacontroller

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.util.Log
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

/**
 * Foreground Service da sessão de controle (v0.5.2).
 *
 * Enquanto o celular está numa sala como controle, este serviço:
 * - mostra a notificação persistente "Controle Ativo - Play Together Anywhere";
 * - segura um WakeLock **parcial** (CPU acordada, tela pode apagar) e um WifiLock, para a conexão
 *   com o PC (WebSocket na LAN ou WebRTC DataChannel pela Internet) e o heartbeat da sessão não
 *   pararem com a tela bloqueada;
 * - mantém o processo em primeiro plano para o Android não encerrá-lo.
 *
 * A conexão e o envio ficam no Rust (src-tauri/src/friend.rs), que não depende da WebView.
 * O serviço termina ao sair da sala (`stop`) ou quando o app é removido da lista de recentes.
 */
class PadSessionService : Service() {
    private var wakeLock: PowerManager.WakeLock? = null
    private var wifiLock: WifiManager.WifiLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val title = intent?.getStringExtra(EXTRA_TITLE) ?: DEFAULT_TITLE
        val text = intent?.getStringExtra(EXTRA_TEXT) ?: ""
        ensureChannel()
        val notification = buildNotification(title, text)
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
            } else {
                startForeground(NOTIFICATION_ID, notification)
            }
        } catch (e: Exception) {
            // Ex.: Android 12+ recusando iniciar com o app em segundo plano. A sessão continua,
            // só sem a garantia de rodar com a tela bloqueada.
            Log.e(TAG, "não foi possível iniciar o serviço em primeiro plano", e)
            stopSelf()
            return START_NOT_STICKY
        }
        acquireLocks()
        return START_NOT_STICKY
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        // App fechado pela lista de recentes: a sessão acabou junto.
        stopSelf()
    }

    override fun onDestroy() {
        releaseLocks()
        super.onDestroy()
    }

    private fun ensureChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val nm = getSystemService(NotificationManager::class.java)
        if (nm.getNotificationChannel(CHANNEL_ID) == null) {
            val channel = NotificationChannel(CHANNEL_ID, "Controle ativo", NotificationManager.IMPORTANCE_LOW)
            channel.description = "Aparece enquanto o celular está conectado como controle numa sala."
            channel.setShowBadge(false)
            nm.createNotificationChannel(channel)
        }
    }

    private fun buildNotification(title: String, text: String): Notification {
        val launch = packageManager.getLaunchIntentForPackage(packageName)?.apply {
            flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
        }
        val content = launch?.let {
            PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        }
        // Na tela de bloqueio aparece só o título: o Nick#ID do dono da sala fica escondido.
        val publicVersion = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(applicationInfo.icon)
            .setContentTitle(DEFAULT_TITLE)
            .build()
        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(applicationInfo.icon)
            .setContentTitle(title)
            .setContentText(text)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .setPublicVersion(publicVersion)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .setContentIntent(content)
            .build()
    }

    @Suppress("DEPRECATION")
    private fun acquireLocks() {
        if (wakeLock == null) {
            val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
            wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "pta:controller").apply {
                setReferenceCounted(false)
            }
        }
        // Renovado a cada atualização da sessão; o limite evita bateria drenada se algo falhar.
        wakeLock?.acquire(WAKE_LOCK_TIMEOUT_MS)
        if (wifiLock == null) {
            val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager
            wifiLock = wm.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "pta:controller").apply {
                setReferenceCounted(false)
            }
        }
        if (wifiLock?.isHeld == false) wifiLock?.acquire()
    }

    private fun releaseLocks() {
        wakeLock?.let { if (it.isHeld) it.release() }
        wifiLock?.let { if (it.isHeld) it.release() }
        wakeLock = null
        wifiLock = null
    }

    companion object {
        private const val TAG = "PtaController"
        private const val CHANNEL_ID = "pta-controller"
        private const val NOTIFICATION_ID = 47811
        private const val EXTRA_TITLE = "title"
        private const val EXTRA_TEXT = "text"
        private const val WAKE_LOCK_TIMEOUT_MS = 6 * 60 * 60 * 1000L
        const val DEFAULT_TITLE = "Controle Ativo - Play Together Anywhere"

        fun start(context: Context, title: String, text: String) {
            val intent = Intent(context, PadSessionService::class.java)
                .putExtra(EXTRA_TITLE, title)
                .putExtra(EXTRA_TEXT, text)
            ContextCompat.startForegroundService(context, intent)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, PadSessionService::class.java))
        }
    }
}
