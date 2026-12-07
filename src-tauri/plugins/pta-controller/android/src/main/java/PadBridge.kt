package app.tauri.ptacontroller

import android.util.Log

/**
 * Ponte JNI para o Rust (`Java_app_tauri_ptacontroller_PadBridge_nativeInput` em
 * src-tauri/plugins/pta-controller/src/lib.rs). A biblioteca nativa do app já foi carregada pelo
 * Tauri antes de qualquer plugin; se mesmo assim o símbolo faltar, a ponte se desliga e o app
 * volta a usar a Gamepad API da WebView (fallback).
 */
object PadBridge {
    private const val TAG = "PtaController"

    @Volatile
    var available = true
        private set

    @JvmStatic
    external fun nativeInput(
        connected: Boolean,
        buttons: Int,
        lt: Float,
        rt: Float,
        lx: Float,
        ly: Float,
        rx: Float,
        ry: Float,
    )

    fun send(connected: Boolean, s: PadInput.State) {
        if (!available) return
        try {
            nativeInput(connected, s.buttons(), s.lt(), s.rt(), s.lx, s.ly, s.rx, s.ry)
        } catch (e: UnsatisfiedLinkError) {
            available = false
            Log.e(TAG, "ponte nativa indisponível; usando a Gamepad API da WebView", e)
        }
    }
}
