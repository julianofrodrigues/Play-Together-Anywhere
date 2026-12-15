package app.tauri.ptacontroller

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.content.Context
import android.graphics.Path
import android.hardware.display.DisplayManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.util.DisplayMetrics
import android.util.Log
import android.view.Display
import android.view.accessibility.AccessibilityEvent
import kotlin.math.hypot
import kotlin.math.max

/**
 * (v0.5.5) Executor de toques: o mouse do PC (jogos touch e tela cheia do celular) e os controles do
 * Hub (botões e analógicos dos outros jogadores) tocam esta tela por aqui.
 *
 * É um **serviço de Acessibilidade** porque o Android não oferece outro caminho sem root para
 * tocar a tela de outros apps. O serviço **só executa gestos** (`canPerformGestures`): não lê o
 * conteúdo da tela, não recebe eventos e não observa o que o usuário faz
 * (`res/xml/pta_touch_service.xml`). Ele só existe depois que o próprio usuário o liga em
 * Configurações > Acessibilidade, e o app só manda toques validados pelo Rust (`stream/touch.rs`,
 * `pad_touch.rs`), que exigem a permissão "controle pelo mouse" do dono do celular.
 *
 * Como funciona: o Android não tem "dedo apertado, mova, solte" em tempo real, só gestos prontos.
 * - **Clique** (o dedo sobe logo, sem sair do lugar): um gesto de toque simples. É o caso mais
 *   comum e o mais confiável em todos os fabricantes.
 * - **Clique rápido com movimento**: um deslize do ponto de descida ao de subida.
 * - **Segurar ou arrastar** (passou de [HOLD_MS] ou de [SLOP_PX]): traços que continuam
 *   (`willContinue` + `continueStroke`, Android 8+). Cada gesto curto estende o anterior, e o
 *   próximo só sai quando o anterior termina (enviar antes cancelaria o gesto).
 */
class TouchInjectorService : AccessibilityService() {
    private val main = Handler(Looper.getMainLooper())
    private var engine: TouchEngine? = null

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
        engine = TouchEngine(this, main)
        Log.i(TAG, "serviço de toques ligado")
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) {
        // Sem eventos: o serviço não observa nada.
    }

    override fun onInterrupt() {
        engine?.reset()
    }

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        if (instance === this) instance = null
        engine?.reset()
        return super.onUnbind(intent)
    }

    /** Eventos de toque validados: id, ação (0 toca, 1 move, 2 solta, 3 cancela), x e y de 0 a 1. */
    data class Ev(val id: Int, val action: Int, val x: Float, val y: Float)

    fun inject(events: List<Ev>) {
        main.post { engine?.submit(events) }
    }

    companion object {
        private const val TAG = "PtaTouch"
        @Volatile var instance: TouchInjectorService? = null
            private set

        /** O usuário ligou o serviço de Acessibilidade do app? */
        val enabled: Boolean get() = instance != null

        /**
         * Diagnóstico do que o Android fez de verdade com os gestos (`dispatchGesture`): enviados,
         * concluídos, cancelados pelo sistema e recusados. Só contadores, nada do que foi tocado.
         */
        object Stats {
            @Volatile var sent = 0L
            @Volatile var completed = 0L
            @Volatile var cancelled = 0L
            @Volatile var refused = 0L
            @Volatile var lastIssue: String? = null
        }
    }

    /** Roda sempre na thread principal. */
    internal class TouchEngine(private val service: AccessibilityService, private val main: Handler) {
        private class Finger(val downX: Float, val downY: Float, val downAt: Long) {
            /** Posição já desenhada (o próximo traço começa aqui). */
            var x = downX
            var y = downY
            /** Última posição pedida. */
            var tx = downX
            var ty = downY
            /** O dedo já está na tela como traço contínuo (segurar/arrastar). */
            var started = false
            var stroke: GestureDescription.StrokeDescription? = null
            var ending = false
        }

        private val fingers = LinkedHashMap<Int, Finger>()
        /** Toques e deslizes prontos (cliques), enviados no próximo gesto. */
        private val oneShots = ArrayList<GestureDescription.StrokeDescription>()
        private var busy = false
        private val maxStrokes = GestureDescription.getMaxStrokeCount()
        private val holdTick = Runnable { promote() }

        fun submit(events: List<Ev>) {
            val (w, h) = screen()
            val now = SystemClock.uptimeMillis()
            for (e in events) {
                val px = e.x.coerceIn(0f, 1f) * (w - 1)
                val py = e.y.coerceIn(0f, 1f) * (h - 1)
                val f = fingers[e.id]
                when (e.action) {
                    ACTION_DOWN -> if (f == null && fingers.size < maxStrokes) {
                        fingers[e.id] = Finger(px, py, now)
                        main.postDelayed(holdTick, HOLD_MS)
                    }
                    ACTION_MOVE -> if (f != null && !f.ending) {
                        f.tx = px
                        f.ty = py
                        if (!f.started && hypot(px - f.downX, py - f.downY) > SLOP_PX) f.started = true
                    }
                    ACTION_UP, ACTION_CANCEL -> if (f != null) {
                        if (e.action == ACTION_UP) {
                            f.tx = px
                            f.ty = py
                        }
                        if (!f.started) {
                            // Clique: um gesto próprio, simples e confiável.
                            fingers.remove(e.id)
                            if (e.action == ACTION_UP) oneShot(f, now)
                        } else {
                            f.ending = true
                        }
                    }
                }
            }
            if (!busy) flush()
        }

        fun reset() {
            fingers.clear()
            oneShots.clear()
            busy = false
            main.removeCallbacks(holdTick)
        }

        /** Dedo segurado por [HOLD_MS]: passa a ser um traço contínuo (toque longo, arrastar). */
        private fun promote() {
            val now = SystemClock.uptimeMillis()
            var any = false
            for (f in fingers.values) {
                if (!f.started && now - f.downAt >= HOLD_MS) {
                    f.started = true
                    any = true
                }
            }
            if (fingers.values.any { !it.started }) main.postDelayed(holdTick, HOLD_MS / 2)
            if (any && !busy) flush()
        }

        private fun oneShot(f: Finger, now: Long) {
            val moved = hypot(f.tx - f.downX, f.ty - f.downY) > SLOP_PX
            val path = Path().apply {
                moveTo(f.downX, f.downY)
                // Sempre com `lineTo`: um caminho só com `moveTo` conta como vazio ("Path is empty").
                lineTo(f.tx, f.ty)
            }
            val duration = if (moved) (now - f.downAt).coerceIn(SWIPE_MIN_MS, SWIPE_MAX_MS) else TAP_MS
            try {
                oneShots.add(GestureDescription.StrokeDescription(path, 0, duration))
            } catch (e: IllegalArgumentException) {
                Log.w(TAG, "toque inválido", e)
            }
        }

        /** Envia **um** gesto com os cliques prontos e todos os dedos contínuos. */
        private fun flush() {
            val builder = GestureDescription.Builder()
            var strokes = 0
            val ended = ArrayList<Int>()
            for ((id, f) in fingers) {
                if (!f.started || strokes >= maxStrokes) continue
                val path = Path().apply {
                    moveTo(f.x, f.y)
                    lineTo(f.tx, f.ty)
                }
                val keepDown = !f.ending
                // (v0.5.6) Duração do trecho: curta com o dedo andando (a tela acompanha o mouse quase
                // na hora) e um pouco maior com o dedo parado (mantém o toque sem gastar a thread).
                // Antes era "tempo desde o último envio", que inclui a duração do trecho anterior:
                // cada trecho ficava maior que o outro até o limite de 80 ms, e o arrastar atrasava.
                val moving = f.tx != f.x || f.ty != f.y
                val duration = if (moving || f.ending) MIN_STROKE_MS else HOLD_STROKE_MS
                val prev = f.stroke
                val stroke = try {
                    when {
                        prev == null -> GestureDescription.StrokeDescription(path, 0, MIN_STROKE_MS, keepDown)
                        Build.VERSION.SDK_INT >= Build.VERSION_CODES.O -> prev.continueStroke(path, 0, duration, keepDown)
                        // Android 7: sem continuação; cada gesto é um toque novo.
                        else -> GestureDescription.StrokeDescription(path, 0, duration)
                    }
                } catch (e: IllegalArgumentException) {
                    Log.w(TAG, "traço inválido para o dedo $id", e)
                    null
                }
                if (f.ending) ended.add(id)
                if (stroke == null) continue
                f.stroke = if (keepDown) stroke else null
                f.x = f.tx
                f.y = f.ty
                builder.addStroke(stroke)
                strokes++
            }
            for (id in ended) fingers.remove(id)
            while (oneShots.isNotEmpty() && strokes < maxStrokes) {
                builder.addStroke(oneShots.removeAt(0))
                strokes++
            }
            if (strokes == 0) return
            busy = true
            Stats.sent++
            val ok = service.dispatchGesture(
                builder.build(),
                object : AccessibilityService.GestureResultCallback() {
                    override fun onCompleted(gestureDescription: GestureDescription?) {
                        Stats.completed++
                        done()
                    }
                    override fun onCancelled(gestureDescription: GestureDescription?) {
                        Stats.cancelled++
                        Stats.lastIssue = "o Android cancelou o gesto"
                        Log.w(TAG, "gesto cancelado pelo sistema")
                        // Traços contínuos quebraram: o dedo recomeça do ponto atual no próximo gesto.
                        for (f in fingers.values) f.stroke = null
                        done()
                    }
                },
                main,
            )
            if (!ok) {
                Stats.refused++
                Stats.lastIssue = "o Android recusou o gesto (serviço sem permissão de gestos?)"
                Log.w(TAG, "o sistema recusou o gesto (serviço sem permissão de gestos?)")
                // Nada voltará a chamar `done()`: sem isto, um dedo que já estava terminando ficava
                // preso em `fingers` e todo "tocar" seguinte com o mesmo id era ignorado.
                fingers.entries.removeAll { it.value.ending }
                for (f in fingers.values) f.stroke = null
                busy = false
            }
        }

        private fun done() {
            busy = false
            if (oneShots.isNotEmpty() || fingers.values.any { it.started }) flush()
        }

        /**
         * Tamanho real da tela (com as barras do sistema), na orientação atual: o mesmo espaço que
         * a captura transmite. Pelo `DisplayManager`, que funciona em qualquer contexto.
         */
        private fun screen(): Pair<Int, Int> {
            val dm = service.getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
            val m = DisplayMetrics()
            @Suppress("DEPRECATION") dm.getDisplay(Display.DEFAULT_DISPLAY).getRealMetrics(m)
            return max(2, m.widthPixels) to max(2, m.heightPixels)
        }

        private companion object {
            const val ACTION_DOWN = 0
            const val ACTION_MOVE = 1
            const val ACTION_UP = 2
            const val ACTION_CANCEL = 3
            /** Segurar mais que isto vira toque longo / arrastar. */
            const val HOLD_MS = 180L
            /** Andar mais que isto (pixels da tela) vira arrastar. */
            const val SLOP_PX = 24f
            const val TAP_MS = 50L
            const val SWIPE_MIN_MS = 60L
            const val SWIPE_MAX_MS = 400L
            /** Trecho com o dedo andando (um quadro de 60 Hz). */
            const val MIN_STROKE_MS = 16L
            /** Trecho com o dedo parado na tela (segurando). */
            const val HOLD_STROKE_MS = 48L
        }
    }
}
