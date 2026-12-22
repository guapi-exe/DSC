package top.mcschematic.dsc_mobile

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
internal class AvcCast(private val handler: Handler, private val fail: () -> Unit) {
    private var codec: MediaCodec? = null
    private var surface: Surface? = null
    private val socket = Socket(Proxy.NO_PROXY)
    private val frames = ArrayBlockingQueue<ByteArray>(2)
    private val window = Semaphore(4)
    @Volatile private var closed = false
    @Volatile private var sent = 0
    private var needKey = true
    private var config = ByteArray(0)
    private var bitrate = 5500000
    private var adjusted = 0L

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
    private fun adapt(slow: Boolean) {
        val now = SystemClock.elapsedRealtime()
        if (now - adjusted < (if (slow) 850 else 4500)) return
        val next = if (slow) (bitrate * 3 / 4).coerceAtLeast(1800000) else (bitrate + 350000).coerceAtMost(6500000)
        if (next != bitrate) runCatching {
            codec?.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, next) })
            bitrate = next
        }
        adjusted = now
    }
    private fun recover() {
        if (closed) return
        needKey = true
        frames.clear()
        adapt(true)
        runCatching { codec?.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }) }
    }
    private val callback = object : MediaCodec.Callback() {
        override fun onError(c: MediaCodec, e: MediaCodec.CodecException) { if (!closed && c === codec) fail() }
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
                if (frame.size > 524288 || !frames.offer(frame)) { recover(); return }
                needKey = false
                adapt(false)
            } catch (_: Exception) { fail() }
            finally { runCatching { c.releaseOutputBuffer(index, false) } }
        }
    }
    private var hevc = false
    fun prepare(allowHevc: Boolean, allowAvc: Boolean): Surface? {
        // Android 12L+ guarantees aspect-preserving fit on a fixed 4:3 surface.
        if (android.os.Build.VERSION.SDK_INT < 32) return null
        val candidates = MediaCodecList(MediaCodecList.REGULAR_CODECS).codecInfos.filter {
            it.isEncoder && it.isHardwareAccelerated
        }
        val formats = listOfNotNull(
            MediaFormat.MIMETYPE_VIDEO_HEVC.takeIf { allowHevc },
            MediaFormat.MIMETYPE_VIDEO_AVC.takeIf { allowAvc }
        )
        for (mime in formats) for (fps in listOf(60, 30)) for (part in candidates) {
            if (mime !in part.supportedTypes) continue
            hevc = mime == MediaFormat.MIMETYPE_VIDEO_HEVC
            try {
                val caps = part.getCapabilitiesForType(mime)
                if (!caps.videoCapabilities.areSizeAndRateSupported(1280, 960, fps.toDouble())) continue
                val fmt = MediaFormat.createVideoFormat(mime, 1280, 960).apply {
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
                return surface
            } catch (_: Exception) { releaseEncoder() }
        }
        return null
    }
    private fun worker(name: String, block: () -> Unit) {
        thread(name = name, isDaemon = true) {
            try { block() } catch (_: Exception) { if (!closed) handler.post { if (!closed) fail() } }
        }
    }
    fun start(host: String, key: String) = worker("DSC-video") {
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
        worker("DSC-feedback") {
            var ack = 0
            while (!closed) {
                ack++
                check(input.readInt() == ack && ack <= sent)
                when (input.readInt()) {
                    1 -> Unit
                    2 -> handler.post { recover() }
                    else -> error("Invalid video acknowledgement")
                }
                window.release()
            }
        }
        while (!closed) {
            check(window.tryAcquire(3, TimeUnit.SECONDS))
            val frame = frames.poll(1200, TimeUnit.MILLISECONDS) ?: if (sent > 0) ByteArray(0) else {
                window.release(); continue
            }
            sent++
            output.writeInt(sent); output.writeInt(frame.size); output.write(frame); output.flush()
        }
    }
    private fun releaseEncoder() {
        val h = codec; codec = null
        runCatching { h?.stop() }; runCatching { h?.release() }
        surface?.release(); surface = null
    }
    fun close() {
        closed = true; frames.clear(); window.release()
        runCatching { socket.close() }
        releaseEncoder()
    }
}
