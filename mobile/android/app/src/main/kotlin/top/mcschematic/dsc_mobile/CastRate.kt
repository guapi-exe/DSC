package top.mcschematic.dsc_mobile

import kotlin.math.roundToInt

/** Ordered video socket; only the capture handler mutates this controller. */
internal enum class CastMode { AUTO, DETAIL, MOTION;
    companion object {
        fun parse(value: String?) = when (value) {
            "detail" -> DETAIL
            "motion" -> MOTION
            else -> AUTO
        }
    }
}

internal data class BitBudget(val min: Int, val start: Int, val max: Int) {
    fun adjust(rate: Int, slow: Boolean) = if (slow) (rate * 0.76).roundToInt().coerceAtLeast(min)
        else (rate.toLong() + maxOf(350_000, rate / 12)).coerceAtMost(max.toLong()).toInt()
}

internal fun CastVideoPlan.rates(canvas: VideoCanvas): IntArray {
    if (!adaptive) return intArrayOf(60, 30)
    // Older receivers never agreed to 60 Hz at large sizes. The new limit
    // is a pixel budget, so tall phones need not be capped by long edge alone.
    val fast = canvas.edge <= 1280 || canvas.pixels <= fastPixels
    return if (fast && mode != CastMode.DETAIL) intArrayOf(60, 30, 24) else intArrayOf(30, 24)
}

internal fun CastVideoPlan.budget(canvas: VideoCanvas, fps: Int, hevc: Boolean): BitBudget {
    if (!adaptive) return BitBudget(1_800_000, 5_500_000, 6_500_000)
    val samples = canvas.pixels.toDouble() / 2_073_600
    val estimate = samples * (if (hevc) 10_500_000 else 13_000_000) *
        (if (fps > 30) 1.55 else 1.0) * (if (mode == CastMode.DETAIL) 1.12 else 1.0)
    val start = estimate.roundToInt().coerceIn(2_500_000, 19_000_000)
    return BitBudget((start * .37).roundToInt().coerceAtLeast(1_200_000), start,
        (start * 1.36).roundToInt().coerceAtMost(24_000_000))
}

internal enum class RateStep { HOLD, CUT, RAISE, LOWER_SIZE, TEST_SIZE }

/** Feedback time includes the local queue, TCP write, board decode and display.
 * Isolated spikes should not resize a display. A quiet screen sends repeats and
 * heartbeats; they are not evidence that a bigger moving picture will fit. */
internal class CastRate(start: Long, private val fps: Int) {
    private var since = start
    private var samples = 0
    private var slow = 0
    private var pressure = 0
    private var bad = 0
    private var clean = 0
    private var raised = start
    private val slowMs = if (fps > 30) 96 else 150

    fun report(now: Long, elapsed: Long, overflow: Boolean, canGrow: Boolean): RateStep {
        if (overflow) pressure++ else {
            samples++
            if (elapsed >= slowMs) slow++
        }
        val span = now - since
        if (span < 900) return RateStep.HOLD
        val congested = pressure > 0 || (slow >= 3 && slow * 3 >= samples)
        val healthy = span <= 1800 && samples * 1000L >= 12 * span && slow == 0
        since = now; samples = 0; slow = 0; pressure = 0
        if (congested) {
            clean = 0; raised = now
            if (++bad >= 3) { bad = 0; return RateStep.LOWER_SIZE }
            return RateStep.CUT
        }
        bad = 0
        if (!healthy) { clean = 0; return RateStep.HOLD }
        if (++clean >= 14 && canGrow) { clean = 0; return RateStep.TEST_SIZE }
        if (now - raised >= 2800) { raised = now; return RateStep.RAISE }
        return RateStep.HOLD
    }
}
