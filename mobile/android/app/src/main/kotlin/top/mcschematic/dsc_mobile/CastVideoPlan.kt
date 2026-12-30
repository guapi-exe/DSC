package top.mcschematic.dsc_mobile

/** Bounds are negotiated at /cast/start. No long edge means the original fixed-size stream. */
internal data class CastVideoPlan(
    val maxLongEdge: Int, val maxPixels: Int,
    val mode: CastMode = CastMode.AUTO, val fastPixels: Int = 0
) {
    val adaptive get() = maxLongEdge > 0

    private val pixelLimit: Int get() {
        val cap = if (mode == CastMode.MOTION) fastPixels.takeIf { it > 0 }?.coerceAtMost(1_382_400) ?: 1280 * 960 else 2048 * 1536
        return if (maxPixels == 0) cap else minOf(maxPixels, cap)
    }

    fun preserveDetail(canvas: VideoCanvas) =
        adaptive && mode != CastMode.MOTION && canvas.height > canvas.width

    // Advertised size/rate support can reject a 16-aligned width even though a
    // 32/64-aligned surface fits the same portrait at the same scale. Try those
    // before losing source rows. Keep the bitrate ladder in long-edge units.
    fun encoderCanvases(width: Int, height: Int, ceiling: Int = 2048): List<VideoCanvas> {
        val tiers = canvases(width, height, ceiling)
        if (!adaptive || width >= height) return tiers
        val result = mutableListOf<VideoCanvas>()
        for (base in tiers) {
            result.add(base)
            for (alignment in intArrayOf(32, 64)) {
                val padded = (base.width + alignment - 1) and -alignment
                if (padded > result.last().width && padded <= minOf(1536, base.height) &&
                    padded * base.height <= pixelLimit) result.add(VideoCanvas(padded, base.height))
            }
        }
        return result
    }

    fun canvases(width: Int, height: Int, ceiling: Int = 2048): List<VideoCanvas> {
        if (!adaptive) return listOf(VideoCanvas(1280, 960))
        if (width < 1 || height < 1) return emptyList()
        val long = maxOf(width, height).toLong()
        val short = minOf(width, height).toLong()
        val pixels = pixelLimit
        // Round the short edge up so MediaProjection uses the entire long edge. Its
        // remaining padding (<16 px for normal aspect ratios) is excluded from touch.
        val modeLimit = if (mode == CastMode.MOTION && fastPixels == 0) 1280 else 2048
        val top = minOf(modeLimit, maxLongEdge, ceiling, long.coerceIn(640, 2048).toInt() + 15) and -16
        val result = mutableListOf<VideoCanvas>()
        var limit = top
        for (tier in intArrayOf(top, 1920, 1600, 1280, 960, 720, 640)) {
            var a = minOf(limit, tier)
            while (a >= 640) {
                val b = maxOf(256, ((a * short + long * 16 - 1) / (long * 16)).toInt() * 16)
                if (b <= 1536 && a * b <= pixels) {
                    val canvas = if (width >= height) VideoCanvas(a, b) else VideoCanvas(b, a)
                    if (canvas != result.lastOrNull()) result.add(canvas)
                    break
                }
                a -= 16
            }
            if (a < 640) break
            limit = a
        }
        return result
    }
}

internal data class VideoCanvas(val width: Int, val height: Int) {
    val edge get() = maxOf(width, height)
    val pixels get() = width * height
    // The 128 MiB receiver must keep three extra YUV surfaces for rotation.
    // Beyond 2048x1152, the smaller AVC reference pool can preserve the full
    // canvas in portrait. Tall phones stay on HEVC when it is available.
    val preferAvc get() = pixels > 2048 * 1152
}

/** One encoder generation on a continuous, ordered video socket. An ACK in flight
 * for the previous encoder can neither lower the new mode nor enable its touch. */
internal class VideoGeneration(val canvas: VideoCanvas) {
    @Volatile var first = 0L
        private set
    @Volatile var acknowledged = 0L
        private set
    fun started(sequence: Long) { if (first == 0L) first = sequence }
    fun owns(sequence: Long): Boolean = first > 0 && sequence >= first
    fun acknowledge(sequence: Long) { if (owns(sequence)) acknowledged = sequence }
    fun accepts(frame: Long, width: Int, height: Int): Boolean {
        val ack = acknowledged
        return ack > 0 && owns(frame) && frame in (ack - 12)..(ack + 4) &&
            width == canvas.width && height == canvas.height
    }
}
