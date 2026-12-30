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
    // A new size is still using the same network. Do not undo a cut on
    // rotation, a lower-tier request or a probe for a larger picture.
    fun initial(previous: Int?): Int = previous?.coerceIn(min, start) ?: start

    fun adjust(rate: Int, slow: Boolean, ceiling: Int = Int.MAX_VALUE) = if (slow)
        minOf((rate * 0.76).roundToInt(), ceiling).coerceAtLeast(min)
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
    return BitBudget((start * .18).roundToInt().coerceIn(1_200_000, 2_800_000), start,
        (start * 1.36).roundToInt().coerceAtMost(24_000_000))
}

internal enum class RateStep { HOLD, CUT, RAISE, LOWER_SIZE, TEST_SIZE, TEST_FPS }

/** Feedback time includes the local queue, TCP write, board decode and display.
 * Probe a sharper still portrait only on sustained low-delay video ACKs. Idle
 * heartbeats have no payload and cannot justify a higher bitrate or frame rate. */
internal class CastRate(start: Long, private val fps: Int, private val portraitDetail: Boolean = false) {
    // Use only bytes completed between two ACKs. A lone key frame,
    // sparse text updates and local queue overflow cannot measure a link.
    var cutCeiling: Int = Int.MAX_VALUE
        private set
    private var firstAck = 0L
    private var lastAck = 0L
    private var delivered = 0L
    private var intervals = 0
    private var since = start
    private var samples = 0
    private var slow = 0
    private var pressure = 0
    private var stalled = 0
    private var bad = 0
    private var clean = 0
    private var quiet = 0
    private var lightAcks = 0
    private var heavyAcks = 0
    private var raised = start
    private val slowMs = if (fps > 30) 96 else 150

    fun report(now: Long, elapsed: Long, overflow: Boolean, canGrow: Boolean, bytes: Int = 0, canRaiseFps: Boolean = false): RateStep {
        if (overflow) pressure++ else {
            if (bytes > 0) {
                // A full refresh on a static page can be 200 KiB, while
                // subsequent repeats take only a fraction of its airtime.
                if (bytes >= 96 * 1024) {
                    if (elapsed in 0..125) heavyAcks++
                } else if (elapsed in 0..75) lightAcks++
                if (lastAck == 0L || now - lastAck > 320L) {
                    firstAck = now
                    delivered = 0L
                    intervals = 0
                } else {
                    delivered += bytes
                    intervals++
                }
                lastAck = now
            }
            samples++
            if (elapsed >= slowMs) slow++
            if (elapsed >= slowMs * 2) stalled++
        }
        val span = now - since
        // A burst of slow feedback on a saturated link should back off
        // before a full window, but a single large key frame must not.
        val saturated = pressure >= 3 || (stalled >= 4 && stalled * 2 >= samples)
        if (span < (if (saturated) 450 else 900)) return RateStep.HOLD
        val congested = pressure > 0 || (slow >= 3 && slow * 3 >= samples)
        val healthy = span <= 1800 && samples * 1000L >= 12 * span && slow == 0
        // MediaProjection repeats an unchanged screen about twice a second.
        // Never infer spare bandwidth from sparse feedback. A string of timely
        // repeats only permits trying the next size at the existing bitrate.
        val reading = portraitDetail && !healthy && span <= 1600 && !congested &&
            samples >= 2 && lightAcks > 0 && lightAcks + heavyAcks == samples
        lightAcks = 0; heavyAcks = 0
        quiet = if (reading) quiet + 1 else 0
        val ackSpan = lastAck - firstAck
        cutCeiling = if (congested && intervals >= 5 && ackSpan >= 250L &&
            slow * 2 >= samples && delivered >= intervals * 6000L &&
            intervals * 1000L < fps * ackSpan * 9 / 10) {
            // Leave 16% for packet overhead and rate variation. Re-evaluate
            // on each window so a new network can recover full quality.
            (delivered * 6720L / ackSpan).coerceIn(1_200_000L, 24_000_000L).toInt()
        } else Int.MAX_VALUE
        firstAck = 0L; lastAck = 0L; delivered = 0L; intervals = 0
        since = now; samples = 0; slow = 0; pressure = 0; stalled = 0
        if (congested) {
            clean = 0; raised = now
            if (++bad >= 3) { bad = 0; return RateStep.LOWER_SIZE }
            return RateStep.CUT
        }
        bad = 0
        if (!healthy) {
            clean = 0
            if (quiet >= 6 && canGrow) { quiet = 0; return RateStep.TEST_SIZE }
            return RateStep.HOLD
        }
        if (++clean >= 14 && canGrow) { clean = 0; return RateStep.TEST_SIZE }
        if (clean >= 24 && canRaiseFps) { clean = 0; return RateStep.TEST_FPS }
        if (now - raised >= 2800) { raised = now; return RateStep.RAISE }
        return RateStep.HOLD
    }
}

/** Keep receiver rejections separate from recoverable network pressure. */
internal class CastLadder(private val plan: CastVideoPlan) {
    private var hardLimit = 2048
    private var linkLimit = 2048
    private var probeAfter = 0L
    private var lastProbe: Long? = null
    private var highFpsEdge = 0
    private var acceptedEdge = 2048
    val ceiling get() = minOf(hardLimit, linkLimit)
    val fpsLimit get() = if (highFpsEdge == 0) 60 else 30

    fun sourceChanged() {
        highFpsEdge = 0
        acceptedEdge = 2048
        lastProbe = null
    }

    fun configured(canvas: VideoCanvas, requested: Int, fullEdge: Int) {
        // The codec may have skipped an unsupported rung. Do not keep
        // destroying the surface to probe that same impossible geometry.
        acceptedEdge = minOf(acceptedEdge, fullEdge, if (canvas.edge < requested) canvas.edge else 2048)
    }

    fun canGrow(now: Long) = linkLimit < minOf(hardLimit, acceptedEdge) && now >= probeAfter
    fun canRaiseFps(canvas: VideoCanvas, now: Long) = highFpsEdge == canvas.edge &&
        !canGrow(now) && now >= probeAfter

    fun change(canvas: VideoCanvas, fps: Int, width: Int, height: Int, now: Long,
               step: RateStep, hard: Boolean = false, sizeOnly: Boolean = false): Boolean {
        val edge = canvas.edge
        val retry = lastProbe?.let { now - it < 15_000 } == true
        when (step) {
            RateStep.TEST_FPS -> {
                if (!canRaiseFps(canvas, now)) return false
                highFpsEdge = 0
                lastProbe = now
            }
            RateStep.TEST_SIZE -> {
                if (!canGrow(now)) return false
                val choices = plan.canvases(width, height, minOf(hardLimit, acceptedEdge))
                linkLimit = choices.lastOrNull { it.edge > edge }?.edge ?: return false
                lastProbe = now
            }
            RateStep.LOWER_SIZE -> {
                if (!hard && !sizeOnly && fps > 30 && plan.preserveDetail(canvas)) {
                    // For vertical text, halve the cadence once before dropping rows.
                    highFpsEdge = edge
                } else {
                    val choices = plan.canvases(width, height, hardLimit)
                    val target = choices.firstOrNull { it.edge < edge } ?: return false
                    if (hard) hardLimit = target.edge
                    linkLimit = target.edge
                }
            }
            else -> return false
        }
        probeAfter = now + (if (step == RateStep.LOWER_SIZE && retry) 30_000 else 8_000)
        return true
    }
}
