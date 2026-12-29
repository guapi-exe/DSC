package top.mcschematic.dsc_mobile

import java.nio.ByteBuffer
import java.security.MessageDigest
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import kotlin.math.min

internal data class Finger(val id: Int, val x: Float, val y: Float)
internal data class DisplayArea(val width: Int, val height: Int, val rotation: Int) {
    // Invert MediaProjection's aspect-preserving fit inside the encoder surface.
    fun project(id: Int, x: Int, y: Int, w: Int, h: Int): Finger? {
        if (width < 2 || height < 2 || w < 2 || h < 2) return null
        val fit = min(w.toDouble() / width, h.toDouble() / height)
        val px = (x / 65535.0 * w - (w - fit * width) / 2) / fit
        val py = (y / 65535.0 * h - (h - fit * height) / 2) / fit
        if (px !in 0.0..width.toDouble() || py !in 0.0..height.toDouble()) return null
        return Finger(id, px.toFloat().coerceAtMost(width - 1f), py.toFloat().coerceAtMost(height - 1f))
    }
}

internal data class TouchReport(val time: Long, val frame: Long, val w: Int, val h: Int,
                              val quarter: Int, val fingers: List<IntArray>, val cancel: Boolean)

/** DSP-independent protocol decoder. Only the current session and socket challenge are valid. */
internal class TouchDecoder(key: String, session: String, nonce: String) {
    private val mac = Mac.getInstance("HmacSHA256").apply {
        init(SecretKeySpec(key.toByteArray(Charsets.US_ASCII), "HmacSHA256"))
    }
    private val prefix = ("DSC-Touch/1" + session + nonce).toByteArray(Charsets.US_ASCII)
    private var sequence = 0L
    private var offset = Long.MAX_VALUE
    private var previous = -1L

    fun read(bytes: ByteArray, now: Long): TouchReport? {
        require(bytes.size == 64)
        mac.update(prefix)
        mac.update(bytes, 0, 32)
        check(MessageDigest.isEqual(mac.doFinal(), bytes.copyOfRange(32, 64)))
        val data = ByteBuffer.wrap(bytes)
        fun u32() = data.int.toLong() and 0xffffffffL
        fun u16() = data.short.toInt() and 65535
        check(u32() == ++sequence)
        val at = u32()
        offset = min(offset, now - at)
        check(at >= previous && now - at - offset <= 250)
        previous = at
        val frame = u32()
        val count = data.get().toInt() and 255
        if (count == 254) return null
        val angle = data.get().toInt()
        val w = u16(); val h = u16()
        check(angle in 0..3 && (count in 0..2 || count == 255))
        val points = if (count == 255) emptyList() else List(count) { intArrayOf(u16(), u16(), u16()) }
        check(points.size != 2 || points[0][0] != points[1][0])
        if (points.isNotEmpty()) check(frame > 0 && w in 2..4096 && h in 2..4096)
        return TouchReport(now, frame, w, h, angle, points, count == 255)
    }
}
