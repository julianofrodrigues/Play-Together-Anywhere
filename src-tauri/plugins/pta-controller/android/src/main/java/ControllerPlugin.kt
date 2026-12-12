package app.tauri.ptacontroller

import android.Manifest
import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.hardware.input.InputManager
import android.hardware.usb.UsbManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.Window
import android.view.WindowManager
import android.webkit.WebView
import androidx.appcompat.app.AppCompatActivity
import androidx.core.app.ActivityCompat
import androidx.core.content.ContextCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class WatchArgs {
    lateinit var channel: Channel
}

@InvokeArg
class StartArgs {
    var title: String? = null
    var text: String? = null
}

@InvokeArg
class ToggleArgs {
    var on: Boolean = false
}

/**
 * Plugin nativo do controle (v0.5.2). Comandos usados pelo frontend (src/composables/useNativePad.ts):
 *
 * - `watch`: lista as manetes físicas e avisa a cada conexão/desconexão (InputManager), com nome,
 *   bateria (Android 12+) e conexão (USB ou Bluetooth).
 * - `start` / `stop`: sessão de controle. Liga a leitura nativa da manete, o Foreground Service com
 *   WakeLock parcial, a tela ligada e a exibição por cima da tela de bloqueio.
 * - `oled`: Modo Economia OLED (brilho mínimo, barras do sistema escondidas).
 * - `landscape`: trava o controle em paisagem.
 * - `immersive` (v0.5.3): tela cheia do Remote Play (sem barras, por baixo do notch, tela ligada).
 */
@TauriPlugin
class ControllerPlugin(private val activity: Activity) : Plugin(activity), InputManager.InputDeviceListener {
    private val main = Handler(Looper.getMainLooper())
    private val inputManager = activity.getSystemService(Context.INPUT_SERVICE) as InputManager
    private val input = PadInput()
    private var channel: Channel? = null
    private var sessionActive = false
    private var savedBrightness: Float? = null
    /** (v0.5.3) Remote Play em tela cheia (comando `immersive`). */
    private var immersiveOn = false
    private val batteryTick = object : Runnable {
        override fun run() {
            emit()
            main.postDelayed(this, BATTERY_REFRESH_MS)
        }
    }

    override fun load(webView: WebView) {
        inputManager.registerInputDeviceListener(this, main)
        activity.runOnUiThread { installWindowHook(activity.window) }
        refreshPrimary()
    }

    // ------------------------------------------------------------------ comandos

    @Command
    fun watch(invoke: Invoke) {
        val args = invoke.parseArgs(WatchArgs::class.java)
        channel = args.channel
        main.removeCallbacks(batteryTick)
        main.post(batteryTick)
        invoke.resolve(snapshot())
    }

    @Command
    fun start(invoke: Invoke) {
        val args = invoke.parseArgs(StartArgs::class.java)
        sessionActive = true
        if (!input.capturing) input.setCapturing(true)
        requestNotificationPermission()
        activity.runOnUiThread {
            activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
        val ret = snapshot()
        try {
            PadSessionService.start(activity, args.title ?: PadSessionService.DEFAULT_TITLE, args.text ?: "")
            ret.put("background", true)
        } catch (e: Exception) {
            // Android 12+ pode recusar com o app em segundo plano. A sessão segue (manete e toque
            // funcionam), só sem a garantia de continuar com a tela bloqueada.
            ret.put("background", false)
        }
        emit()
        invoke.resolve(ret)
    }

    @Command
    fun stop(invoke: Invoke) {
        stopSession()
        invoke.resolve()
    }

    /**
     * Mostra o app por cima da tela de bloqueio. Só a tela de controle liga isto (e desliga ao
     * fechar): o resto do app (identidade, convites, aprovações) nunca aparece sem desbloquear.
     */
    @Command
    fun lockscreen(invoke: Invoke) {
        val on = invoke.parseArgs(ToggleArgs::class.java).on
        activity.runOnUiThread { setShowWhenLocked(on) }
        invoke.resolve()
    }

    /**
     * Antes de sair da tela de controle (ou da sala) com o aparelho bloqueado, pede o desbloqueio
     * do sistema (PIN, digital, padrão). Resolve `{ unlocked: true }` se o aparelho estiver ou
     * ficar desbloqueado.
     */
    @Command
    fun unlock(invoke: Invoke) {
        val km = activity.getSystemService(Context.KEYGUARD_SERVICE) as KeyguardManager
        fun done(ok: Boolean) {
            val ret = JSObject()
            ret.put("unlocked", ok)
            invoke.resolve(ret)
        }
        if (!km.isKeyguardLocked) return done(true)
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return done(false)
        activity.runOnUiThread {
            km.requestDismissKeyguard(activity, object : KeyguardManager.KeyguardDismissCallback() {
                override fun onDismissSucceeded() = done(true)
                override fun onDismissCancelled() = done(false)
                override fun onDismissError() = done(false)
            })
        }
    }

    @Command
    fun oled(invoke: Invoke) {
        val on = invoke.parseArgs(ToggleArgs::class.java).on
        activity.runOnUiThread { applyOled(on) }
        invoke.resolve()
    }

    /**
     * (v0.5.3) Remote Play em tela cheia: esconde as barras do sistema (voltam com um deslize da
     * borda), desenha por baixo do notch em paisagem e mantém a tela ligada enquanto o jogo passa.
     */
    @Command
    fun immersive(invoke: Invoke) {
        val on = invoke.parseArgs(ToggleArgs::class.java).on
        activity.runOnUiThread { applyImmersive(on) }
        invoke.resolve()
    }

    @Command
    fun landscape(invoke: Invoke) {
        val on = invoke.parseArgs(ToggleArgs::class.java).on
        activity.runOnUiThread {
            activity.requestedOrientation =
                if (on) ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE else ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
        invoke.resolve()
    }

    // ------------------------------------------------------------------ ciclo de vida

    override fun onPause(activity: AppCompatActivity) {
        // Tela apagando ou app indo para segundo plano: nenhum botão fica "preso" no PC.
        input.releaseAll()
    }

    override fun onDestroy(activity: AppCompatActivity) {
        stopSession()
        inputManager.unregisterInputDeviceListener(this)
        main.removeCallbacks(batteryTick)
    }

    // ------------------------------------------------------------------ InputManager

    override fun onInputDeviceAdded(deviceId: Int) = changed()
    override fun onInputDeviceRemoved(deviceId: Int) = changed()
    override fun onInputDeviceChanged(deviceId: Int) = changed()

    private fun changed() {
        refreshPrimary()
        emit()
    }

    private fun gamepads(): List<InputDevice> =
        InputDevice.getDeviceIds().toList().mapNotNull { InputDevice.getDevice(it) }.filter { PadInput.isGamepad(it) }

    /** A primeira manete conectada é a principal; ao desconectar, a próxima assume. */
    private fun refreshPrimary() {
        val pads = gamepads()
        val current = input.primaryId
        val next = if (current != null && pads.any { it.id == current }) current else pads.firstOrNull()?.id
        input.setPrimary(next)
    }

    // ------------------------------------------------------------------ estado para a interface

    private fun snapshot(): JSObject {
        val usb = (activity.getSystemService(Context.USB_SERVICE) as? UsbManager)?.deviceList?.values.orEmpty()
        val list = JSArray()
        for (d in gamepads()) {
            val o = JSObject()
            o.put("id", d.id)
            o.put("name", d.name ?: "Manete")
            o.put("vendorId", d.vendorId)
            o.put("productId", d.productId)
            o.put("connection", if (usb.any { it.vendorId == d.vendorId && it.productId == d.productId }) "usb" else "bluetooth")
            battery(d)?.let { o.put("battery", it) }
            list.put(o)
        }
        val ret = JSObject()
        ret.put("pads", list)
        input.primaryId?.let { ret.put("primaryId", it) }
        ret.put("bridge", PadBridge.available)
        ret.put("capturing", input.capturing)
        return ret
    }

    /** Bateria da manete: só existe a partir do Android 12 (API 31) e se a manete informar. */
    private fun battery(d: InputDevice): JSObject? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return null
        val b = d.batteryState
        if (!b.isPresent) return null
        val level = b.capacity
        if (level.isNaN()) return null
        val o = JSObject()
        o.put("level", (level * 100).toInt())
        o.put("charging", b.status == android.hardware.BatteryState.STATUS_CHARGING)
        return o
    }

    private fun emit() {
        channel?.send(snapshot())
    }

    // ------------------------------------------------------------------ janela

    private fun installWindowHook(window: Window) {
        val base = window.callback
        if (base is PadWindowCallback) return
        window.callback = PadWindowCallback(base, input)
    }

    private fun stopSession() {
        sessionActive = false
        input.setCapturing(false)
        PadSessionService.stop(activity)
        activity.runOnUiThread {
            applyOled(false)
            applyImmersive(false)
            activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            setShowWhenLocked(false)
            activity.requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
    }

    /** Com a sessão ativa, o controle aparece por cima da tela de bloqueio ao acender a tela. */
    @Suppress("DEPRECATION")
    private fun setShowWhenLocked(on: Boolean) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
            activity.setShowWhenLocked(on)
        } else if (on) {
            activity.window.addFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED)
        } else {
            activity.window.clearFlags(WindowManager.LayoutParams.FLAG_SHOW_WHEN_LOCKED)
        }
    }

    private fun applyOled(on: Boolean) {
        val window = activity.window
        val lp = window.attributes
        val bars = WindowInsetsControllerCompat(window, window.decorView)
        if (on) {
            if (savedBrightness == null) savedBrightness = lp.screenBrightness
            lp.screenBrightness = OLED_BRIGHTNESS
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
        } else {
            savedBrightness?.let { lp.screenBrightness = it }
            savedBrightness = null
            if (!sessionActive && !immersiveOn) window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            // (v0.5.3) No Remote Play as barras continuam escondidas.
            if (!immersiveOn) bars.show(WindowInsetsCompat.Type.systemBars())
        }
        window.attributes = lp
    }

    /** (v0.5.3) Tela cheia do Remote Play. Veja o comando `immersive`. */
    private fun applyImmersive(on: Boolean) {
        immersiveOn = on
        val window = activity.window
        val bars = WindowInsetsControllerCompat(window, window.decorView)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            val lp = window.attributes
            lp.layoutInDisplayCutoutMode =
                if (on) WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
                else WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_DEFAULT
            window.attributes = lp
        }
        if (on) {
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
        } else {
            if (!sessionActive && savedBrightness == null) window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            if (savedBrightness == null) bars.show(WindowInsetsCompat.Type.systemBars())
        }
    }

    private fun requestNotificationPermission() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val permission = Manifest.permission.POST_NOTIFICATIONS
        if (ContextCompat.checkSelfPermission(activity, permission) != PackageManager.PERMISSION_GRANTED) {
            // Sem a permissão o serviço roda igual; só a notificação não aparece na gaveta.
            ActivityCompat.requestPermissions(activity, arrayOf(permission), NOTIFICATION_REQUEST)
        }
    }

    companion object {
        private const val BATTERY_REFRESH_MS = 30_000L
        private const val NOTIFICATION_REQUEST = 47812
        /** 0 desligaria o painel em alguns aparelhos; 1% mantém a tela "acesa" e preta. */
        private const val OLED_BRIGHTNESS = 0.01f
    }
}

/**
 * Intercepta teclas e eixos da manete antes da WebView, sem mudar a MainActivity gerada pelo Tauri
 * (src-tauri/gen/android pode ser recriado). Todo o resto segue para a janela original.
 */
class PadWindowCallback(private val base: Window.Callback, private val input: PadInput) : Window.Callback by base {
    override fun dispatchKeyEvent(event: KeyEvent): Boolean = input.onKey(event) || base.dispatchKeyEvent(event)

    override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean =
        input.onMotion(event) || base.dispatchGenericMotionEvent(event)
}
