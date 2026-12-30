package top.mcschematic.dsc_mobile

import android.hardware.display.VirtualDisplay
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaCodecList
import android.media.MediaFormat
import android.os.Bundle
import android.os.Handler
import android.os.SystemClock
import android.view.Surface
import java.io.DataInputStream
import java.io.DataOutputStream
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.Socket
import java.nio.ByteBuffer
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** Surface -> hardware HEVC or AVC -> one bounded stream. All codec calls run on the
 * projection handler. Network waits cannot block capture or Android's UI. */
internal class AvcCast(
    private val handler: Handler,
    private val plan: CastVideoPlan,
    private val changing: () -> Unit,
    private val fail: () -> Unit,
    private val stats: (Int, Int, Map<String, Int>) -> Unit
) {
    private data class Packet(val generation: VideoGeneration, val bytes: ByteArray,
                              val key: Boolean, val queuedAt: Long = SystemClock.elapsedRealtime())
    @Volatile var generation: VideoGeneration? = null; private set
    private var captureWidth = 0
    private var captureHeight = 0
    private val ladder = CastLadder(plan)
    private var lastRecovery = -1000L
    private var rate = CastRate(0L, 30)
    private var configuredFps = 0
    private var pendingSwitch: VideoGeneration? = null
    private var display: VirtualDisplay? = null
    private var density = 0
    private var bounds = BitBudget(1_800_000, 5_500_000, 6_500_000)
    private var oversizedKeys = 0
    private var codec: MediaCodec? = null
    private var surface: Surface? = null
    private val socket = Socket(Proxy.NO_PROXY)
    private val frames = ArrayBlockingQueue<Packet>(2)
    private val window = Semaphore(4)
    @Volatile private var closed = false
    @Volatile private var sent = 0
    private var needKey = true
    private var config = ByteArray(0)
    private var bitrate = 5500000
    private var adjusted = 0L
    @Volatile private var keySent = 0

    private fun ByteBuffer.bytes(): ByteArray = ByteArray(remaining()).also { get(it) }
    private fun annex(data: ByteArray): ByteArray {
        if (data.size >= 4 && data[0].toInt() == 0 && data[1].toInt() == 0 &&
            (data[2].toInt() == 1 || (data[2].toInt() == 0 && data[3].toInt() == 1))) return data
        val view = ByteBuffer.wrap(data)
        while (view.hasRemaining()) {
            val n = view.int
            require(n in 1..view.remaining())
            view.putInt(view.position() - 4, 1)
            view.position(view.position() + n)
        }
        return data
    }
    private fun publishStats() {
        val canvas = generation?.canvas ?: return
        stats(configuredFps, bitrate / 1000, mapOf(
            "encodedWidth" to canvas.width, "encodedHeight" to canvas.height,
            "captureWidth" to captureWidth, "captureHeight" to captureHeight))
    }
    private fun adapt(slow: Boolean) {
        val now = SystemClock.elapsedRealtime()
        if (now - adjusted < (if (slow) 425 else 2500)) return
        val next = bounds.adjust(bitrate, slow, rate.cutCeiling)
        if (next != bitrate) runCatching {
            codec?.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, next) })
            bitrate = next
            publishStats()
        }
        adjusted = now
    }
    private fun report(active: VideoGeneration, elapsed: Long, overflow: Boolean, bytes: Int = 0) {
        if (closed || generation !== active || pendingSwitch != null) return
        val now = SystemClock.elapsedRealtime()
        val step = rate.report(now, elapsed, overflow, ladder.canGrow(now), bytes,
            canRaiseFps = ladder.canRaiseFps(active.canvas, now))
        when (step) {
            RateStep.HOLD -> Unit
            RateStep.CUT -> adapt(true)
            RateStep.RAISE -> adapt(false)
            RateStep.LOWER_SIZE -> {
                adapt(true)
                if (plan.adaptive) switchTier(active, step)
            }
            RateStep.TEST_SIZE, RateStep.TEST_FPS -> switchTier(active, step)
        }
    }
    private fun recover() {
        if (closed) return
        val now = SystemClock.elapsedRealtime()
        // One broken dependency chain needs one new key, not a new IDR for
        // each of its in-flight packets. Do not clear an already queued IDR.
        if (needKey && now - lastRecovery < 150) return
        needKey = true
        lastRecovery = now
        frames.clear()
        runCatching { codec?.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }) }
    }
    private val callback = object : MediaCodec.Callback() {
        override fun onError(c: MediaCodec, e: MediaCodec.CodecException) {
            if (!closed && c === codec) requestLower(generation)
        }
        override fun onInputBufferAvailable(c: MediaCodec, index: Int) = Unit
        override fun onOutputFormatChanged(c: MediaCodec, format: MediaFormat) {
            if (closed || c !== codec) return
            try {
                config = listOf("csd-0", "csd-1").mapNotNull { format.getByteBuffer(it)?.duplicate()?.bytes()?.let(::annex) }
                    .fold(ByteArray(0)) { a,b -> a + b }
            } catch (_: Exception) { fail() }
        }
        override fun onOutputBufferAvailable(c: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
            if (closed || c !== codec) return
            try {
                if (info.size == 0) return
                val isConfig = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
                val key = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                if (!isConfig && !key && needKey) return
                val b = requireNotNull(c.getOutputBuffer(index)).duplicate()
                b.limit(info.offset + info.size); b.position(info.offset)
                val data = annex(b.bytes())
                if (isConfig) { config = data; return }
                val frame = if (key) config + data else data
                val active = generation ?: return
                if (frame.size > 524288) {
                    adapt(true)
                    if (key && plan.adaptive && ++oversizedKeys >= 3) requestLower(active, hard = false) else recover()
                    return
                }
                val packet = Packet(active, frame, key)
                if (!frames.offer(packet)) {
                    report(active, 0, true)
                    if (!key) { recover(); return }
                    // A fresh key frame supersedes the whole pending GOP.
                    frames.clear()
                    if (!frames.offer(packet)) { recover(); return }
                }
                if (key) oversizedKeys = 0
                needKey = false
            } catch (_: Exception) { fail() }
            finally { runCatching { c.releaseOutputBuffer(index, false) } }
        }
    }
    private var hevc = false
    private val candidates by lazy {
        MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter {
            it.isEncoder && it.isHardwareAccelerated
        }
    }
    fun prepare(allowHevc: Boolean, allowAvc: Boolean, width: Int, height: Int,
                previousRate: Int? = null): Surface? {
        // Android 12L+ fits the entire source into a Surface without distortion.
        if (android.os.Build.VERSION.SDK_INT < 32) return null
        captureWidth = width
        captureHeight = height
        val formats = listOfNotNull(
            MediaFormat.MIMETYPE_VIDEO_HEVC.takeIf { allowHevc },
            MediaFormat.MIMETYPE_VIDEO_AVC.takeIf { allowAvc }
        )
        // Prefer a full-size AVC picture to a lower-resolution HEVC picture. After
        // HTTP Upgrade the codec stays fixed; only its SPS and picture size change.
        val options = plan.encoderCanvases(width, height, ladder.ceiling)
        for (canvas in options) {
            val fpsOptions = plan.rates(canvas)
            val codecs = if (canvas.preferAvc) formats.asReversed() else formats
            for (fps in fpsOptions) for (mime in codecs) for (part in candidates) {
                if (fps > ladder.fpsLimit || mime !in part.supportedTypes) continue
                try {
                    val caps = part.getCapabilitiesForType(mime).videoCapabilities ?: continue
                    if (canvas.width % caps.widthAlignment != 0 || canvas.height % caps.heightAlignment != 0) continue
                    if (!caps.areSizeAndRateSupported(canvas.width, canvas.height, fps.toDouble())) continue
                    hevc = mime == MediaFormat.MIMETYPE_VIDEO_HEVC
                    val target = plan.budget(canvas, fps, hevc)
                    bounds = BitBudget(caps.bitrateRange.clamp(target.min), caps.bitrateRange.clamp(target.start),
                        caps.bitrateRange.clamp(target.max))
                    bitrate = bounds.initial(previousRate)
                    val fmt = MediaFormat.createVideoFormat(mime, canvas.width, canvas.height).apply {
                        setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
                        setInteger(MediaFormat.KEY_PROFILE, if (hevc) MediaCodecInfo.CodecProfileLevel.HEVCProfileMain
                            else MediaCodecInfo.CodecProfileLevel.AVCProfileBaseline)
                        setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
                        setInteger(MediaFormat.KEY_BIT_RATE, bitrate)
                        setInteger(MediaFormat.KEY_FRAME_RATE, fps)
                        setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, fps.toFloat())
                        setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
                        setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 500000L)
                        setInteger(MediaFormat.KEY_PRIORITY, 0)
                    }
                    val h = MediaCodec.createByCodecName(part.name)
                    codec = h
                    h.setCallback(callback, handler)
                    h.configure(fmt, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
                    surface = h.createInputSurface()
                    h.start()
                    generation = VideoGeneration(canvas)
                    adjusted = SystemClock.elapsedRealtime()
                    configuredFps = fps
                    publishStats()
                    ladder.configured(canvas, options.first().edge, plan.canvases(width, height).first().edge)
                    rate = CastRate(adjusted, fps, plan.preserveDetail(canvas))
                    return surface
                } catch (_: Exception) { releaseEncoder() }
            }
        }
        return null
    }

    fun resize(width: Int, height: Int) {
        if (closed || !plan.adaptive || (width == captureWidth && height == captureHeight)) return
        // Insets or per-window changes can report a new source with an identical
        // aligned canvas. Keep the running encoder and its frame sequence then.
        val active = generation?.canvas
        if ((width < height) != (captureWidth < captureHeight)) ladder.sourceChanged()
        if (active != null && plan.canvases(width, height, ladder.ceiling).firstOrNull() ==
            plan.canvases(captureWidth, captureHeight, ladder.ceiling).firstOrNull()) {
            captureWidth = width; captureHeight = height
            publishStats()
            return
        }
        replaceEncoder(width, height)
    }
    private fun requestLower(active: VideoGeneration?, hard: Boolean = true) {
        handler.post {
            if (closed || generation !== active) return@post
            if (!plan.adaptive || active == null) { fail(); return@post }
            switchTier(active, RateStep.LOWER_SIZE, hard = hard, sizeOnly = true)
        }
    }
    private fun switchTier(active: VideoGeneration, step: RateStep, hard: Boolean = false,
                           sizeOnly: Boolean = false) {
        if (generation !== active || closed || pendingSwitch === active) return
        if (!ladder.change(active.canvas, configuredFps, captureWidth, captureHeight,
                SystemClock.elapsedRealtime(), step, hard, sizeOnly)) {
            if (hard || sizeOnly) fail()
            return
        }
        pendingSwitch = active
        // Never stop or replace a codec from inside its own output callback.
        handler.post {
            if (pendingSwitch !== active) return@post
            pendingSwitch = null
            if (!closed && generation === active) replaceEncoder(captureWidth, captureHeight)
        }
    }
    private fun replaceEncoder(width: Int, height: Int) {
        val current = display ?: return
        try {
            // Reuse the single consent-bound VirtualDisplay. Detach before releasing
            // the codec so one hardware encoder is sufficient even while rotating.
            pendingSwitch = null
            generation = null
            changing()
            frames.clear()
            current.surface = null
            releaseEncoder()
            config = ByteArray(0); needKey = true; oversizedKeys = 0
            val next = requireNotNull(prepare(hevc, !hevc, width, height, previousRate = bitrate))
            val canvas = requireNotNull(generation).canvas
            current.resize(canvas.width, canvas.height, density)
            current.surface = next
        } catch (_: Exception) { fail() }
    }
    private fun worker(name: String, block: () -> Unit) {
        thread(name = name, isDaemon = true) {
            try { block() } catch (_: Exception) { if (!closed) handler.post { if (!closed) fail() } }
        }
    }
    fun start(host: String, key: String, screen: VirtualDisplay, dpi: Int) {
        display = screen
        density = dpi
        stream(host, key)
    }
    private fun stream(host: String, key: String) = worker("DSC-video") {
        socket.tcpNoDelay = true
        socket.soTimeout = 4000
        socket.connect(InetSocketAddress(host, 17832), 1800)
        val input = DataInputStream(socket.getInputStream().buffered())
        val output = DataOutputStream(socket.getOutputStream().buffered(65536))
        val endpoint = if (hevc) "hevc" else "avc"
        val upgrade = if (hevc) "DSC-HEVC/1" else "DSC-AVC/1"
        output.writeBytes("POST /v1/cast/$endpoint HTTP/1.1\r\nHost: $host\r\nAuthorization: DSC-Cast $key\r\n" +
            "Connection: Upgrade\r\nUpgrade: $upgrade\r\nContent-Length: 0\r\n\r\n")
        output.flush()
        val response = StringBuilder()
        while (response.length < 1024 && !response.endsWith("\r\n\r\n")) response.append(input.readUnsignedByte().toChar())
        check(response.startsWith("HTTP/1.1 101 ") && response.contains("\r\nUpgrade: $upgrade\r\n") && response.endsWith("\r\n\r\n"))
        // The semaphore prevents a slot being reused before the corresponding
        // feedback has read it. Publishing sent makes the timestamp visible.
        val queued = LongArray(4)
        val sizes = IntArray(queued.size)
        worker("DSC-feedback") {
            var ack = 0
            while (!closed) {
                ack++
                check(input.readInt() == ack && ack <= sent)
                val seq = ack
                val stamp = queued[seq and 3]
                val active = generation?.takeIf { it.owns(seq.toLong()) }
                when (input.readInt()) {
                    1 -> if (active != null) {
                        active.acknowledge(seq.toLong())
                        if (stamp > 0) {
                            val elapsed = SystemClock.elapsedRealtime() - stamp
                            val bytes = sizes[seq and 3]
                            handler.post { report(active, elapsed, false, bytes) }
                        }
                    }
                    2 -> if (active != null) handler.post {
                        if (!closed && generation === active && keySent <= seq) recover()
                    }
                    3 -> if (active != null) requestLower(active)
                    else -> error("Invalid video acknowledgement")
                }
                window.release()
            }
        }
        while (!closed) {
            check(window.tryAcquire(3, TimeUnit.SECONDS))
            val packet = frames.poll(1200, TimeUnit.MILLISECONDS)
            val active = generation
            if (active == null || (packet != null && packet.generation !== active) ||
                (packet == null && active.acknowledged == 0L)) {
                window.release(); continue
            }
            val frame = packet?.bytes ?: ByteArray(0)
            val seq = sent + 1
            queued[seq and 3] = packet?.queuedAt ?: 0L
            sizes[seq and 3] = frame.size
            if (packet?.key == true) keySent = seq
            active.started(seq.toLong())
            sent = seq
            output.writeInt(sent); output.writeInt(frame.size); output.write(frame); output.flush()
        }
    }
    private fun releaseEncoder() {
        val h = codec; codec = null
        runCatching { h?.stop() }; runCatching { h?.release() }
        surface?.release(); surface = null
    }
    fun close() {
        closed = true; generation = null; display = null; frames.clear(); window.release()
        runCatching { socket.close() }
        releaseEncoder()
    }
}
