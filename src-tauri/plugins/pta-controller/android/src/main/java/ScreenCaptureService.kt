package app.tauri.ptacontroller

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.util.DisplayMetrics
import android.util.Log
import android.view.Display
import android.view.Surface
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import kotlin.math.max

/**
 * (v0.5.5) Captura a tela e o som interno do Android e entrega ao Rust, que manda pelo WebRTC.
 *
 * - **Tela:** `MediaProjection` -> `VirtualDisplay` -> `MediaCodec` H.264 (hardware, entrada por
 *   `Surface`, CBR, sem B-frames, latência baixa). Cada quadro sai em Annex B por [ScreenBridge].
 * - **Som:** `AudioPlaybackCapture` (Android 10+, só o que o sistema toca; apps que proíbem a
 *   captura ficam mudos) -> `AudioRecord` PCM 48 kHz estéreo, em pedaços de 20 ms.
 * - **Foreground Service** do tipo `mediaProjection`: obrigatório no Android 10+ para capturar
 *   com o app em segundo plano (o jogo fica na frente). A notificação mostra que a tela está
 *   sendo transmitida e tem o botão **Parar**.
 *
 * Ciclo de vida: o frontend pede o consentimento (`ControllerPlugin.capture`), e este serviço
 * só começa a mandar quadros quando o Rust já tem uma transmissão esperando (o `control()` do Rust
 * diz `active`). Se a transmissão acabar, o Rust passa a dizer `inactive` e o serviço para sozinho.
 *
 * Rotação: o `VirtualDisplay` é criado **uma vez** (o Android 14 não deixa criar um segundo com o
 * mesmo `MediaProjection`). Ao girar a tela, o tamanho do display é trocado (`resize`) e um
 * codificador novo assume a superfície; o primeiro quadro dele é um quadro-chave com SPS/PPS novos,
 * e o decodificador de quem assiste se ajusta.
 */
class ScreenCaptureService : Service() {
    /** Resultado de iniciar a captura, entregue ao comando `capture`. */
    /** (v0.6.0) `excluded`: quantos apps tiveram o som tirado da transmissão (`excludeUid`). */
data class Started(val width: Int, val height: Int, val audio: Boolean, val excluded: Int = 0)

    private val main = Handler(Looper.getMainLooper())
    private var projection: MediaProjection? = null
    private var display: VirtualDisplay? = null
    private var encoder: Encoder? = null
    private var audioThread: Thread? = null
    private var audioRecord: AudioRecord? = null

    @Volatile private var stopping = false
    private var seenActive = false
    private var startedAt = 0L
    private var lastBitrate = 0
    private var dpi = 320
    /** Maior aresta permitida, escolhida ao começar (0 = tamanho da tela). */
    private var captureLimit = 0
    /** Orientação atual da captura (deitado = largura maior que altura). */
    private var lastLandscape = false

    private val displayListener = object : DisplayManager.DisplayListener {
        override fun onDisplayAdded(displayId: Int) {}
        override fun onDisplayRemoved(displayId: Int) {}
        override fun onDisplayChanged(displayId: Int) = onRotation()
    }

    private val controlTick = object : Runnable {
        override fun run() {
            if (stopping) return
            val c = ScreenBridge.control()
            if (c.active) seenActive = true
            // Antes de a transmissão existir (o consentimento vem primeiro), o Rust ainda diz "inativo":
            // espera até `IDLE_GRACE_MS`. Depois de ter transmitido, "inativo" é o fim.
            if (!c.active && (seenActive || System.currentTimeMillis() - startedAt > IDLE_GRACE_MS)) {
                stopSelf()
                return
            }
            if (c.active) applyControl(c)
            main.postDelayed(this, CONTROL_MS)
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }
        // Uma captura anterior ainda viva (transmissão que acabou sem o serviço perceber, ou um
        // pedido que nunca chegou a transmitir): encerra e começa de novo com o consentimento novo.
        // Antes o pedido novo era ignorado e o app ficava esperando para sempre ("Preparando…").
        if (projection != null) {
            Log.i(TAG, "captura anterior ainda ativa: recomeçando")
            teardown()
        }
        stopping = false
        seenActive = false
        startForegroundCompat()
        val data: Intent? = if (Build.VERSION.SDK_INT >= 33) {
            intent?.getParcelableExtra(EXTRA_DATA, Intent::class.java)
        } else {
            @Suppress("DEPRECATION")
            intent?.getParcelableExtra<Intent>(EXTRA_DATA)
        }
        val code = intent?.getIntExtra(EXTRA_CODE, 0) ?: 0
        if (data == null) return fail("A permissão de captura de tela não chegou.")
        return try {
            val exclude = safePackages(intent!!.getStringArrayExtra(EXTRA_EXCLUDE))
            val started = begin(code, data, intent.getBooleanExtra(EXTRA_AUDIO, false), intent.getIntExtra(EXTRA_MAX_WIDTH, 0), exclude)
            running = true
            startedAt = System.currentTimeMillis()
            main.post(controlTick)
            callback?.invoke(Result.success(started))
            callback = null
            START_NOT_STICKY
        } catch (e: Exception) {
            Log.e(TAG, "falha ao iniciar a captura", e)
            fail(e.message ?: "Não foi possível iniciar a captura de tela.")
        }
    }

    private fun fail(message: String): Int {
        callback?.invoke(Result.failure(IllegalStateException(message)))
        callback = null
        stopSelf()
        return START_NOT_STICKY
    }

    // ------------------------------------------------------------------ captura

    private fun begin(code: Int, data: Intent, withAudio: Boolean, maxWidth: Int, exclude: Array<String>): Started {
        val mpm = getSystemService(Context.MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
        // Android 14: o consentimento só vale para um MediaProjection, e a ordem é obrigatória:
        // serviço em primeiro plano -> getMediaProjection -> registerCallback -> createVirtualDisplay.
        val mp = mpm.getMediaProjection(code, data) ?: throw IllegalStateException("O sistema recusou a captura de tela.")
        projection = mp
        mp.registerCallback(object : MediaProjection.Callback() {
            override fun onStop() {
                // O usuário (ou o sistema) encerrou a captura pela barra de status. Só vale para a
                // captura atual (num recomeço, a anterior também chama `onStop`).
                if (!stopping && projection === mp) {
                    ScreenBridge.failed("A captura de tela foi encerrada pelo sistema.")
                    main.post { stopSelf() }
                }
            }
        }, main)

        val (screenW, screenH, density) = screenSize()
        dpi = density
        val control = ScreenBridge.control()
        val limit = if (maxWidth > 0) maxWidth else control.maxWidth
        captureLimit = limit
        lastLandscape = screenW > screenH
        val (w, h) = fit(screenW, screenH, limit)
        val enc = Encoder(w, h, if (control.bitrate > 0) control.bitrate else DEFAULT_BITRATE)
        encoder = enc
        lastBitrate = enc.bitrate
        display = mp.createVirtualDisplay(
            "pta-capture", w, h, dpi, DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, enc.surface, null, main,
        )
        (getSystemService(Context.DISPLAY_SERVICE) as DisplayManager).registerDisplayListener(displayListener, main)
        ScreenBridge.info(w, h)
        acquireWifiLocks()
        excludedCount = 0
        val audio = withAudio && startAudio(mp, exclude)
        return Started(w, h, audio, if (audio) excludedCount else 0)
    }

    /** (v0.6.0) Quantos apps da lista estavam instalados e tiveram o som tirado. */
    private var excludedCount = 0

    // ------------------------------------------------------------------ Wi-Fi

    private var highPerfLock: WifiManager.WifiLock? = null
    private var lowLatencyLock: WifiManager.WifiLock? = null

    /**
     * (v0.5.6) Wi-Fi sem economia de energia enquanto a tela é transmitida. Sem isto, com o jogo na
     * frente (o app em segundo plano), o rádio do tablet "cochila" entre os beacons do roteador:
     * os pacotes do mouse do PC chegam em rajadas (atraso alto) e a conexão pode cair por falta de
     * resposta. O modo controle (`PadSessionService`) já fazia o mesmo. Os dois travas juntas: a de
     * baixa latência (Android 10+) só vale com o app na frente, e a de alto desempenho cobre o resto.
     */
    @Suppress("DEPRECATION")
    private fun acquireWifiLocks() {
        val wm = applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
        runCatching {
            if (highPerfLock == null) {
                highPerfLock = wm.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "pta:capture").apply { setReferenceCounted(false) }
            }
            if (highPerfLock?.isHeld == false) highPerfLock?.acquire()
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                if (lowLatencyLock == null) {
                    lowLatencyLock = wm.createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, "pta:capture-ll").apply { setReferenceCounted(false) }
                }
                if (lowLatencyLock?.isHeld == false) lowLatencyLock?.acquire()
            }
        }.onFailure { Log.w(TAG, "trava de Wi-Fi indisponível", it) }
    }

    private fun releaseWifiLocks() {
        highPerfLock?.let { if (it.isHeld) runCatching { it.release() } }
        lowLatencyLock?.let { if (it.isHeld) runCatching { it.release() } }
        highPerfLock = null
        lowLatencyLock = null
    }

    /**
     * Tamanho real da tela (com as barras do sistema), pelo `DisplayManager`: o mesmo cálculo do
     * executor de toques (`TouchInjectorService`), para o clique do mouse cair no mesmo ponto.
     */
    private fun screenSize(): Triple<Int, Int, Int> {
        val dm = getSystemService(Context.DISPLAY_SERVICE) as DisplayManager
        val m = DisplayMetrics()
        @Suppress("DEPRECATION") dm.getDisplay(Display.DEFAULT_DISPLAY).getRealMetrics(m)
        return Triple(max(16, m.widthPixels), max(16, m.heightPixels), m.densityDpi)
    }

    /**
     * Tamanho da imagem: a maior aresta fica em `limit` pixels no máximo (0 = sem limite) e as duas
     * ficam múltiplas de 16 (alguns codificadores de hardware recusam outros tamanhos). A pequena
     * diferença de proporção estica a imagem por igual, então as coordenadas normalizadas do
     * mouse do PC continuam exatas.
     */
    private fun fit(w: Int, h: Int, limit: Int): Pair<Int, Int> {
        val scale = if (limit > 0 && max(w, h) > limit) limit.toFloat() / max(w, h) else 1f
        fun align(v: Float) = max(16, (v / 16f).toInt() * 16)
        return align(w * scale) to align(h * scale)
    }

    /**
     * O aparelho girou: troca o tamanho do display e o codificador, sem recriar o VirtualDisplay.
     *
     * Só reage a uma troca real de orientação (em pé x deitado). O `onDisplayChanged` do Android
     * chega por muitos outros motivos (taxa de atualização, brilho, modo de energia), várias
     * vezes por segundo em alguns aparelhos. Antes cada um recriava o codificador (e o
     * arredondamento para 16 px encolhia a imagem um pouco a cada vez): imagem piscando.
     */
    private fun onRotation() {
        val vd = display ?: return
        if (stopping) return
        val (sw, sh, density) = screenSize()
        val landscape = sw > sh
        if (landscape == lastLandscape) return
        lastLandscape = landscape
        val old = encoder ?: return
        val (w, h) = fit(sw, sh, captureLimit)
        if (w == old.width && h == old.height) return
        try {
            val enc = Encoder(w, h, lastBitrate.coerceAtLeast(MIN_BITRATE))
            vd.resize(w, h, density)
            vd.surface = enc.surface
            encoder = enc
            old.release()
            ScreenBridge.info(w, h)
        } catch (e: Exception) {
            Log.e(TAG, "falha ao girar a captura", e)
        }
    }

    /** Aplica o que o Rust pediu: taxa de vídeo e quadro-chave. */
    private fun applyControl(c: ScreenBridge.Control) {
        val enc = encoder ?: return
        if (c.bitrate > 0 && kotlin.math.abs(c.bitrate - lastBitrate) * 20 > lastBitrate) {
            lastBitrate = c.bitrate
            enc.setBitrate(c.bitrate)
        }
        if (c.forceKey) enc.requestKeyFrame()
    }

    // ------------------------------------------------------------------ áudio

    /** Som interno (Android 10+). Devolve `false` se não deu (sem permissão ou versão antiga). */
    private fun startAudio(mp: MediaProjection, exclude: Array<String>): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return false
        return try {
            val builder = AudioPlaybackCaptureConfiguration.Builder(mp)
                .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
                .addMatchingUsage(AudioAttributes.USAGE_GAME)
                .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
            // (v0.6.0) Apps de conversa (Discord e outros) fora do som da transmissão. As chamadas de
            // voz deles já usam USAGE_VOICE_COMMUNICATION, que o Android nunca entrega à captura;
            // isto tira também o resto do som deles (sons de entrada, soundboard, vídeos).
            for (pkg in exclude) {
                val uid = runCatching { packageManager.getApplicationInfo(pkg, 0).uid }.getOrNull() ?: continue
                builder.excludeUid(uid)
                excludedCount++
            }
            val cfg = builder.build()
            val format = AudioFormat.Builder()
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setSampleRate(SAMPLE_RATE)
                .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
                .build()
            val minBuf = AudioRecord.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_IN_STEREO, AudioFormat.ENCODING_PCM_16BIT)
            val rec = AudioRecord.Builder()
                .setAudioPlaybackCaptureConfig(cfg)
                .setAudioFormat(format)
                .setBufferSizeInBytes(max(minBuf, AUDIO_CHUNK * 4))
                .build()
            if (rec.state != AudioRecord.STATE_INITIALIZED) {
                rec.release()
                return false
            }
            rec.startRecording()
            audioRecord = rec
            audioThread = Thread({
                val buf = ByteArray(AUDIO_CHUNK)
                while (!stopping) {
                    val n = rec.read(buf, 0, buf.size)
                    if (n > 0) ScreenBridge.audio(if (n == buf.size) buf.copyOf() else buf.copyOf(n)) else if (n < 0) break
                }
            }, "pta-audio-capture").also { it.start() }
            true
        } catch (e: Exception) {
            // Sem permissão de microfone/gravação ou aparelho sem suporte: a imagem segue sem som.
            Log.w(TAG, "som interno indisponível", e)
            false
        }
    }

    // ------------------------------------------------------------------ fim

    override fun onDestroy() {
        teardown()
        callback?.invoke(Result.failure(IllegalStateException("A captura foi cancelada.")))
        callback = null
        super.onDestroy()
    }

    /** Solta a captura, o som e o codificador (o serviço continua vivo). */
    private fun teardown() {
        stopping = true
        running = false
        main.removeCallbacks(controlTick)
        try {
            (getSystemService(Context.DISPLAY_SERVICE) as DisplayManager).unregisterDisplayListener(displayListener)
        } catch (_: Exception) {
        }
        runCatching { audioRecord?.stop() }
        runCatching { audioRecord?.release() }
        audioThread?.let { runCatching { it.join(300) } }
        runCatching { display?.release() }
        encoder?.release()
        runCatching { projection?.stop() }
        releaseWifiLocks()
        projection = null
        display = null
        encoder = null
        audioRecord = null
        audioThread = null
        // O `callback` NÃO é chamado aqui: num recomeço ele já é o do pedido novo.
    }

    // ------------------------------------------------------------------ notificação

    private fun startForegroundCompat() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            nm.createNotificationChannel(
                NotificationChannel(CHANNEL_ID, "Transmissão de tela", NotificationManager.IMPORTANCE_LOW).apply {
                    setShowBadge(false)
                    lockscreenVisibility = Notification.VISIBILITY_SECRET
                },
            )
        }
        val stop = android.app.PendingIntent.getService(
            this, 0, Intent(this, ScreenCaptureService::class.java).setAction(ACTION_STOP),
            android.app.PendingIntent.FLAG_IMMUTABLE or android.app.PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val n = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.presence_video_online)
            .setContentTitle("Transmitindo a tela")
            .setContentText("Play Together Anywhere está enviando a tela e o som deste celular.")
            .setOngoing(true)
            .setVisibility(NotificationCompat.VISIBILITY_SECRET)
            .setCategory(NotificationCompat.CATEGORY_SERVICE)
            .addAction(0, "Parar", stop)
            .build()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(NOTIFICATION_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        } else {
            startForeground(NOTIFICATION_ID, n)
        }
    }

    // ------------------------------------------------------------------ codificador

    /**
     * Um codificador H.264 por hardware com entrada por `Surface`. Uma thread tira os quadros
     * prontos e os entrega a [ScreenBridge]. O SPS/PPS (`BUFFER_FLAG_CODEC_CONFIG`) é guardado e
     * posto na frente de todo quadro-chave que não o traga.
     */
    private class Encoder(val width: Int, val height: Int, bitrate: Int) {
        private val codec: MediaCodec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        val surface: Surface
        var bitrate: Int = bitrate.coerceIn(MIN_BITRATE, MAX_BITRATE)
            private set
        @Volatile private var released = false
        private var config: ByteArray? = null
        private val thread: Thread

        init {
            val f = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
                setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                setInteger(MediaFormat.KEY_BIT_RATE, this@Encoder.bitrate)
                setInteger(MediaFormat.KEY_FRAME_RATE, FPS)
                // Quadro-chave periódico a cada 4 s, como o Desktop (`GOP_SECONDS`); os pedidos de quem
                // assiste geram quadros-chave na hora (`requestKeyFrame`).
                setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 4)
                setInteger(MediaFormat.KEY_BITRATE_MODE, MediaCodecInfo.EncoderCapabilities.BITRATE_MODE_CBR)
                // Baseline: sem B-frames, o decodificador de quem assiste não espera quadros futuros.
                setInteger(MediaFormat.KEY_PROFILE, MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline)
                setInteger(MediaFormat.KEY_PRIORITY, 0) // tempo real
                // Tela parada não gera quadros: repete o último, para o receptor não achar que travou.
                setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 100_000L)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) setInteger(MediaFormat.KEY_LATENCY, 1) // 1 quadro = sem espera (0 é inválido em alguns aparelhos)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
            }
            codec.configure(f, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            surface = codec.createInputSurface()
            codec.start()
            thread = Thread(::drain, "pta-encoder-out").also { it.start() }
        }

        private fun drain() {
            val info = MediaCodec.BufferInfo()
            try {
                while (!released) {
                    val i = codec.dequeueOutputBuffer(info, 10_000)
                    if (i < 0) continue
                    val buf = codec.getOutputBuffer(i)
                    if (buf != null && info.size > 0) {
                        val bytes = ByteArray(info.size)
                        buf.position(info.offset)
                        buf.get(bytes)
                        deliver(bytes, info)
                    }
                    codec.releaseOutputBuffer(i, false)
                }
            } catch (e: Exception) {
                if (!released) Log.e(TAG, "codificador parou", e)
            }
        }

        private fun deliver(bytes: ByteArray, info: MediaCodec.BufferInfo) {
            if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                config = bytes
                return
            }
            val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
            val cfg = config
            val out = if (key && cfg != null && !startsWithSps(bytes)) cfg + bytes else bytes
            ScreenBridge.video(out, info.presentationTimeUs, key)
        }

        fun setBitrate(bps: Int) {
            bitrate = bps.coerceIn(MIN_BITRATE, MAX_BITRATE)
            runCatching { codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, bitrate) }) }
        }

        fun requestKeyFrame() {
            runCatching { codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }) }
        }

        fun release() {
            released = true
            runCatching { thread.join(200) }
            runCatching { codec.stop() }
            runCatching { codec.release() }
            runCatching { surface.release() }
        }
    }

    companion object {
        private const val TAG = "PtaScreen"
        const val EXTRA_CODE = "code"
        const val EXTRA_DATA = "data"
        const val EXTRA_AUDIO = "audio"
        const val EXTRA_MAX_WIDTH = "maxWidth"
        const val EXTRA_EXCLUDE = "excludePackages"
        /** (v0.6.0) No máximo tantos apps excluídos do som (a lista vem da interface). */
        private const val MAX_EXCLUDE = 16
        private val PACKAGE_RE = Regex("^[A-Za-z][A-Za-z0-9_]*(\\.[A-Za-z][A-Za-z0-9_]*)+$")

        /** (v0.6.0) Só nomes de pacote válidos, sem repetição, no máximo `MAX_EXCLUDE`. */
        fun safePackages(list: Array<String>?): Array<String> =
            (list ?: emptyArray()).filter { it.length <= 128 && PACKAGE_RE.matches(it) }.distinct().take(MAX_EXCLUDE).toTypedArray()
        const val ACTION_STOP = "app.tauri.ptacontroller.STOP_CAPTURE"
        private const val CHANNEL_ID = "pta_capture"
        private const val NOTIFICATION_ID = 47813
        private const val CONTROL_MS = 250L
        /** Quanto esperar a transmissão existir no Rust (o consentimento do usuário vem antes). */
        private const val IDLE_GRACE_MS = 60_000L
        private const val FPS = 60
        private const val SAMPLE_RATE = 48_000
        /** 20 ms de PCM s16le estéreo a 48 kHz. */
        private const val AUDIO_CHUNK = 48_000 / 50 * 2 * 2
        private const val DEFAULT_BITRATE = 8_000_000
        private const val MIN_BITRATE = 1_000_000
        private const val MAX_BITRATE = 50_000_000

        @Volatile var running = false
            private set

        /** Entregue ao comando `capture` quando a captura começa (ou falha). */
        @Volatile var callback: ((Result<Started>) -> Unit)? = null

        fun start(ctx: Context, code: Int, data: Intent, audio: Boolean, maxWidth: Int, exclude: Array<String>, cb: (Result<Started>) -> Unit) {
            callback = cb
            val i = Intent(ctx, ScreenCaptureService::class.java)
                .putExtra(EXTRA_CODE, code)
                .putExtra(EXTRA_DATA, data)
                .putExtra(EXTRA_AUDIO, audio)
                .putExtra(EXTRA_MAX_WIDTH, maxWidth)
                .putExtra(EXTRA_EXCLUDE, exclude)
            ContextCompat.startForegroundService(ctx, i)
        }

        fun stop(ctx: Context) {
            ctx.stopService(Intent(ctx, ScreenCaptureService::class.java))
        }

        /** Há um NAL SPS (tipo 7) logo no começo do quadro? (Alguns codificadores já o põem em cada quadro-chave.) */
        fun startsWithSps(b: ByteArray): Boolean {
            val i = when {
                b.size > 4 && b[0].toInt() == 0 && b[1].toInt() == 0 && b[2].toInt() == 0 && b[3].toInt() == 1 -> 4
                b.size > 3 && b[0].toInt() == 0 && b[1].toInt() == 0 && b[2].toInt() == 1 -> 3
                else -> return false
            }
            return (b[i].toInt() and 0x1F) == 7
        }
    }
}
