package app.tauri.ptacontroller

import android.util.Log

/**
 * (v0.5.5) Ponte JNI da captura de tela para o Rust (`src-tauri/plugins/pta-controller/src/lib.rs`,
 * módulo `jni_media`, e `src-tauri/src/stream/ingest.rs`).
 *
 * Contrato (o mesmo documentado em `ingest.rs`):
 * - [video]: um access unit H.264 em Annex B por chamada; todo quadro-chave leva SPS e PPS na frente.
 * - [audio]: PCM s16le, estéreo, 48 kHz, em pedaços de qualquer tamanho.
 * - [control]: o que o Rust pede ao codificador (consultado a cada ~250 ms).
 *
 * Se a biblioteca nativa não tiver os símbolos (build sem a captura), a ponte se desliga em vez
 * de derrubar o app, como a `PadBridge`.
 */
object ScreenBridge {
    private const val TAG = "PtaScreen"

    @Volatile
    var available = true
        private set

    /** Estado pedido pelo Rust. `active == false` = parar a captura. */
    data class Control(val active: Boolean, val forceKey: Boolean, val bitrate: Int, val maxWidth: Int)

    @JvmStatic external fun nativeVideo(data: ByteArray, ptsUs: Long, key: Boolean)
    @JvmStatic external fun nativeAudio(data: ByteArray)
    @JvmStatic external fun nativeInfo(width: Int, height: Int)
    @JvmStatic external fun nativeFailed(reason: String)
    @JvmStatic external fun nativeControl(): Long

    private inline fun guarded(block: () -> Unit) {
        if (!available) return
        try {
            block()
        } catch (e: UnsatisfiedLinkError) {
            available = false
            Log.e(TAG, "ponte de captura indisponível", e)
        }
    }

    fun video(data: ByteArray, ptsUs: Long, key: Boolean) = guarded { nativeVideo(data, ptsUs, key) }
    fun audio(data: ByteArray) = guarded { nativeAudio(data) }
    fun info(width: Int, height: Int) = guarded { nativeInfo(width, height) }
    fun failed(reason: String) = guarded { nativeFailed(reason) }

    /** Mesmo empacotamento de `ingest::pack_control` (bit 0 ativa, bit 1 quadro-chave, kbit/s, largura). */
    fun control(): Control {
        var packed = 0L
        guarded { packed = nativeControl() }
        return Control(
            active = packed and 1L != 0L,
            forceKey = packed and 2L != 0L,
            bitrate = (((packed shr 2) and ((1L shl 26) - 1)) * 1000L).toInt(),
            maxWidth = ((packed shr 28) and 0xFFFFL).toInt(),
        )
    }
}
