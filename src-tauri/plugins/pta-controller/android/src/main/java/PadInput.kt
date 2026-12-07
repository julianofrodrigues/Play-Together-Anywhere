package app.tauri.ptacontroller

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import kotlin.math.max

/**
 * Leitura da manete física pelo Android (KeyEvent / MotionEvent), sem a WebView.
 *
 * - Só lê enquanto `capturing` está ligado (sessão de controle aberta). Fora dela, os eventos
 *   seguem para a WebView normalmente.
 * - Enquanto lê, consome os eventos da manete: o botão B, por exemplo, não vira "Voltar".
 * - Usa só a manete principal (a primeira conectada). As outras são ignoradas.
 * - Botões vão na hora; analógicos e gatilhos são agrupados em no máximo um envio a cada 16 ms
 *   (~60 por segundo, igual à página do controle), sempre com o estado mais recente.
 *
 * Os bits seguem a máscara do XInput de src-tauri/src/protocol.rs.
 */
class PadInput {
    class State {
        var keys = 0
        var hatX = 0f
        var hatY = 0f
        var ltAxis = 0f
        var rtAxis = 0f
        var ltKey = false
        var rtKey = false
        var lx = 0f
        var ly = 0f
        var rx = 0f
        var ry = 0f

        fun buttons(): Int {
            var b = keys
            if (hatY < -0.5f) b = b or DPAD_UP
            if (hatY > 0.5f) b = b or DPAD_DOWN
            if (hatX < -0.5f) b = b or DPAD_LEFT
            if (hatX > 0.5f) b = b or DPAD_RIGHT
            return b
        }

        fun lt(): Float = if (ltKey) 1f else ltAxis
        fun rt(): Float = if (rtKey) 1f else rtAxis

        fun reset() {
            keys = 0; hatX = 0f; hatY = 0f; ltAxis = 0f; rtAxis = 0f
            ltKey = false; rtKey = false; lx = 0f; ly = 0f; rx = 0f; ry = 0f
        }
    }

    /** Sessão de controle aberta: só então a manete é lida aqui e tem prioridade sobre o toque. */
    @Volatile
    var capturing = false
        private set

    /** Id (InputDevice) da manete principal, ou null sem manete. */
    @Volatile
    var primaryId: Int? = null

    private val state = State()
    private val main = Handler(Looper.getMainLooper())
    private var lastSentButtons = -1
    private var lastSentAt = 0L
    private var scheduled = false
    private val flush = Runnable {
        scheduled = false
        sendNow()
    }

    fun onKey(event: KeyEvent): Boolean {
        if (!capturing) return false
        val device = event.device ?: return false
        if (!isGamepad(device)) return false
        if (device.id != primaryId) return true
        val down = event.action == KeyEvent.ACTION_DOWN
        if (event.action != KeyEvent.ACTION_DOWN && event.action != KeyEvent.ACTION_UP) return true
        when (event.keyCode) {
            KeyEvent.KEYCODE_BUTTON_L2 -> state.ltKey = down
            KeyEvent.KEYCODE_BUTTON_R2 -> state.rtKey = down
            else -> {
                val bit = keyBit(event.keyCode)
                if (bit != 0) state.keys = if (down) state.keys or bit else state.keys and bit.inv()
            }
        }
        update()
        return true
    }

    fun onMotion(event: MotionEvent): Boolean {
        if (!capturing) return false
        if (event.source and InputDevice.SOURCE_JOYSTICK != InputDevice.SOURCE_JOYSTICK) return false
        if (event.action != MotionEvent.ACTION_MOVE) return false
        val device = event.device ?: return false
        if (!isGamepad(device)) return false
        if (device.id != primaryId) return true
        state.lx = event.getAxisValue(MotionEvent.AXIS_X)
        state.ly = event.getAxisValue(MotionEvent.AXIS_Y)
        // Direito: Z/RZ na maioria das manetes (Xbox, DualShock no Android 10+); senão RX/RY.
        if (device.getMotionRange(MotionEvent.AXIS_Z) != null) {
            state.rx = event.getAxisValue(MotionEvent.AXIS_Z)
            state.ry = event.getAxisValue(MotionEvent.AXIS_RZ)
        } else {
            state.rx = event.getAxisValue(MotionEvent.AXIS_RX)
            state.ry = event.getAxisValue(MotionEvent.AXIS_RY)
        }
        state.ltAxis = max(event.getAxisValue(MotionEvent.AXIS_LTRIGGER), event.getAxisValue(MotionEvent.AXIS_BRAKE))
        state.rtAxis = max(event.getAxisValue(MotionEvent.AXIS_RTRIGGER), event.getAxisValue(MotionEvent.AXIS_GAS))
        state.hatX = event.getAxisValue(MotionEvent.AXIS_HAT_X)
        state.hatY = event.getAxisValue(MotionEvent.AXIS_HAT_Y)
        update()
        return true
    }

    /** Liga ou desliga a leitura. Ao desligar, o Rust devolve a prioridade ao toque (pacote neutro). */
    fun setCapturing(on: Boolean) {
        capturing = on && PadBridge.available
        state.reset()
        lastSentButtons = -1
        PadBridge.send(capturing && primaryId != null, state)
    }

    /** App em segundo plano ou tela apagando: solta tudo (o Android não manda o "soltar" depois). */
    fun releaseAll() {
        state.reset()
        if (capturing && primaryId != null) sendNow()
    }

    /** Manete principal trocou (ou sumiu). Sem manete, o Rust volta ao toque sem mudar o slot. */
    fun setPrimary(id: Int?) {
        if (id == primaryId) return
        primaryId = id
        state.reset()
        lastSentButtons = -1
        if (capturing) PadBridge.send(id != null, state)
    }

    private fun update() {
        val buttons = state.buttons()
        val now = SystemClock.uptimeMillis()
        if (buttons != lastSentButtons || now - lastSentAt >= MIN_INTERVAL_MS) {
            main.removeCallbacks(flush)
            scheduled = false
            sendNow()
        } else if (!scheduled) {
            scheduled = true
            main.postDelayed(flush, MIN_INTERVAL_MS - (now - lastSentAt))
        }
    }

    private fun sendNow() {
        lastSentButtons = state.buttons()
        lastSentAt = SystemClock.uptimeMillis()
        if (capturing) PadBridge.send(primaryId != null, state)
    }

    companion object {
        const val DPAD_UP = 0x0001
        const val DPAD_DOWN = 0x0002
        const val DPAD_LEFT = 0x0004
        const val DPAD_RIGHT = 0x0008
        const val START = 0x0010
        const val SELECT = 0x0020
        const val LS = 0x0040
        const val RS = 0x0080
        const val LB = 0x0100
        const val RB = 0x0200
        const val HOME = 0x0400
        const val A = 0x1000
        const val B = 0x2000
        const val X = 0x4000
        const val Y = 0x8000
        private const val MIN_INTERVAL_MS = 16L

        fun keyBit(code: Int): Int = when (code) {
            KeyEvent.KEYCODE_BUTTON_A -> A
            KeyEvent.KEYCODE_BUTTON_B -> B
            KeyEvent.KEYCODE_BUTTON_X -> X
            KeyEvent.KEYCODE_BUTTON_Y -> Y
            KeyEvent.KEYCODE_BUTTON_L1 -> LB
            KeyEvent.KEYCODE_BUTTON_R1 -> RB
            KeyEvent.KEYCODE_BUTTON_THUMBL -> LS
            KeyEvent.KEYCODE_BUTTON_THUMBR -> RS
            KeyEvent.KEYCODE_BUTTON_START -> START
            KeyEvent.KEYCODE_BUTTON_SELECT, KeyEvent.KEYCODE_BACK -> SELECT
            KeyEvent.KEYCODE_BUTTON_MODE -> HOME
            KeyEvent.KEYCODE_DPAD_UP -> DPAD_UP
            KeyEvent.KEYCODE_DPAD_DOWN -> DPAD_DOWN
            KeyEvent.KEYCODE_DPAD_LEFT -> DPAD_LEFT
            KeyEvent.KEYCODE_DPAD_RIGHT -> DPAD_RIGHT
            else -> 0
        }

        /** Manete ou joystick físico (não conta teclado, toque nem dispositivos virtuais). */
        fun isGamepad(device: InputDevice): Boolean {
            if (device.isVirtual) return false
            val s = device.sources
            return s and InputDevice.SOURCE_GAMEPAD == InputDevice.SOURCE_GAMEPAD ||
                s and InputDevice.SOURCE_JOYSTICK == InputDevice.SOURCE_JOYSTICK
        }
    }
}
