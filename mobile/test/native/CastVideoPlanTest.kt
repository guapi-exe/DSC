package top.mcschematic.dsc_mobile

import kotlin.math.abs
import kotlin.math.min

// Host-side test: kotlinc CastVideoPlan.kt CastRate.kt TouchProtocol.kt CastVideoPlanTest.kt -include-runtime -d plan.jar
// java -jar plan.jar
fun main() {
    checkRateControl()
    checkCongestedLink()
    checkPayloadFeedback()
    val full = CastVideoPlan(2048, 3145728)
    val old = CastVideoPlan(0, 0)
    check(old.canvases(1080, 2400) == listOf(VideoCanvas(1280, 960)))
    check(full.canvases(2048, 1536).first() == VideoCanvas(2048, 1536))
    check(full.canvases(1536, 2048).first() == VideoCanvas(1536, 2048))
    check(full.canvases(1080, 2400).first() == VideoCanvas(928, 2048))
    check(full.canvases(2400, 1080).first() == VideoCanvas(2048, 928))
    check(full.canvases(1080, 1920).first() == VideoCanvas(1088, 1920))
    check(full.canvases(2208, 2208).first() == VideoCanvas(1536, 1536))
    for ((w, h) in listOf(2048 to 1536, 2560 to 1600, 1536 to 2048)) {
        check(full.canvases(w, h).first().preferAvc)
    }
    for ((w, h) in listOf(1080 to 2400, 2400 to 1080, 1080 to 1920, 2560 to 1440)) {
        check(!full.canvases(w, h).first().preferAvc)
    }
    check(full.canvases(0, 1000).isEmpty())
    check(CastVideoPlan(2048, 640 * 256 - 1).canvases(2048, 1536).isEmpty())
    check(CastVideoPlan(2048, 0).canvases(2048, 1536).first() == VideoCanvas(2048, 1536))
    val tiers = full.canvases(1080, 2400)
    check(tiers.map { it.edge } == listOf(2048, 1920, 1600, 1280, 960, 720, 640))
    for (canvas in tiers) check(full.canvases(1080, 2400, canvas.edge).first() == canvas)
    var plans = 0
    for (w in listOf(320, 640, 1080, 1440, 1536, 2048, 2436, 3000, 3840)) {
        for (h in listOf(640, 1080, 1440, 1920, 2048, 2160, 2400, 2640, 3168)) {
            for (budget in listOf(1280 * 960, 1920 * 1080, 2048 * 1536)) {
                val modes = CastVideoPlan(2048, budget).canvases(w, h)
                check(modes.isNotEmpty())
                check(modes.zipWithNext().all { it.first.edge > it.second.edge })
                for (m in modes) {
                    check(m.width % 16 == 0 && m.height % 16 == 0)
                    check(m.edge in 640..2048 && min(m.width, m.height) in 256..1536 && m.pixels <= budget)
                    check((m.width - m.height).toLong() * (w - h) >= 0)
                    val scale = min(m.width.toDouble() / w, m.height.toDouble() / h)
                    if (min(m.width, m.height) > 256) {
                        check(abs(m.width - scale * w) < 16 && abs(m.height - scale * h) < 16)
                    }
                }
                plans++
            }
        }
    }
    val phone = DisplayArea(1080, 2400, 0)
    val center = checkNotNull(phone.project(1, 32768, 32768, 928, 2048))
    check(abs(center.x - 540) < 1 && abs(center.y - 1200) < 1)
    check(phone.project(1, 0, 32768, 928, 2048) == null)
    check(phone.project(1, 65535, 32768, 928, 2048) == null)
    val current = VideoGeneration(VideoCanvas(928, 2048))
    check(!current.owns(56))
    current.started(57)
    current.started(58)
    current.acknowledge(56)
    check(current.acknowledged == 0L && !current.accepts(57, 928, 2048))
    current.acknowledge(58)
    check(current.accepts(57, 928, 2048) && !current.accepts(56, 928, 2048))
    check(!current.accepts(58, 2048, 928) && !current.accepts(65, 928, 2048))
    checkTouchWire(current)
    println("Passed $plans phone/budget cases, 2K rotation, downgrade tiers, legacy, signed touch and stale ACK checks")
}

// Fixed, synthetic DSC-Touch/1 packets, signed outside this test with the receiver's
// big-endian field layout. No pairing material or Android device is required.
private fun checkTouchWire(current: VideoGeneration) {
    fun packet(hex: String) = hex.chunked(2).map { it.toInt(16).toByte() }.toByteArray()
    fun stream() = TouchDecoder("a".repeat(64), "b".repeat(64), "c".repeat(32))
    val ping = packet("000000010000000000000000fe00000000000000000000000000000000000000ce77e9ab0452231cca1e92fa0515be60d70948c295929fbf6b8c7af395ee99fb")
    val down = packet("00000002000000110000003a020103a008000007800080000009c030400000003f34f6e4e39876d1f4e6d8cbf1d751969bcead890a2bc1c165aa8e0f18189936")
    val cancel = packet("000000030000001d0000003cff00000000000000000000000000000000000000b841f014cb85fd153fdc47a217b3a4a635823a27e81ec36c541fecdc805d61d6")
    val rotated = packet("00000004000000b40000003e0100080003a0000180008000000000000000000090641ddcbb12b6f57d1006fde3912369b6bc410048994636a36f7be3305124a4")
    val decoder = stream()
    check(decoder.read(ping, 10_000) == null)
    val pair = checkNotNull(decoder.read(down, 10_017))
    check(pair.quarter == 1 && current.accepts(pair.frame, pair.w, pair.h))
    check(pair.fingers.map { it[0] } == listOf(7, 9))
    val phone = DisplayArea(1080, 2400, 0)
    val points = pair.fingers.map { checkNotNull(phone.project(it[0], it[1], it[2], pair.w, pair.h)) }
    check(abs(points[0].x - 540) < 1 && abs(points[0].y - 1200) < 1)
    check(points[1].x > points[0].x && abs(points[1].y - 600) < 1)
    check(checkNotNull(decoder.read(cancel, 10_029)).cancel)
    val next = checkNotNull(decoder.read(rotated, 10_180))
    check(!current.accepts(next.frame, next.w, next.h))
    val horizontal = VideoGeneration(VideoCanvas(2048, 928))
    horizontal.started(61); horizontal.acknowledge(62)
    check(horizontal.accepts(next.frame, next.w, next.h) && !horizontal.accepts(pair.frame, pair.w, pair.h))
    val delayed = stream()
    delayed.read(ping, 10_000)
    check(runCatching { delayed.read(down, 10_268) }.isFailure)
    val replay = stream()
    replay.read(ping, 10_000)
    check(runCatching { replay.read(ping, 10_010) }.isFailure)
    val changed = down.clone().also { it[15] = 0 }
    val checked = stream()
    checked.read(ping, 10_000)
    check(runCatching { checked.read(changed, 10_017) }.isFailure)
}

// Roughly 18 delivered frames/s on a nominal 60 fps stream. Three bad
// windows should cut quickly; changing size must not restore a saturated rate.
private fun checkPayloadFeedback() {
    val budget=CastVideoPlan(2048,3145728,CastMode.AUTO,2097152)
        .budget(VideoCanvas(928,2048),60,true)
    val weak=CastRate(0,60)
    // 36 kB every 50 ms is 5.76 Mbps on the wire. Even a large first
    // IDR must not bias the estimator. One cut should clear this queue.
    for (i in 1..9) {
        val step=weak.report(i*50L,230,false,false,if(i==1) 290000 else 36000)
        check(step==if(i==9) RateStep.CUT else RateStep.HOLD)
    }
    val capped=budget.adjust(budget.start,true,weak.cutCeiling)
    check(capped in 4_800_000..4_900_000)
    for (i in 1..54) weak.report(450L+i*17,34,false,false,25000)
    check(weak.cutCeiling==Int.MAX_VALUE && budget.adjust(capped,false)>capped)
    val quiet=CastRate(0,60)
    for (i in 1..9) quiet.report(i*50L,240,false,false,600)
    check(quiet.cutCeiling==Int.MAX_VALUE)
    val burst=CastRate(0,60)
    for (i in 1..27) burst.report(i*17L,215,false,false,30000)
    check(burst.cutCeiling==Int.MAX_VALUE)
}

private fun checkCongestedLink() {
    val plan = CastVideoPlan(2048, 3145728, CastMode.AUTO, 2097152)
    val sizes = plan.canvases(1080, 2400)
    val first = plan.budget(sizes[0], 60, true)
    val next = plan.budget(sizes[1], 60, true)
    val control = CastRate(0L, 60)
    var rate = first.initial(null)
    val actions = mutableListOf<RateStep>()
    for (n in 1..24) {
        val step = control.report(n * 57L, if (n % 4 == 0) 71L else 247L, false, false)
        if (step != RateStep.HOLD) {
            actions.add(step)
            rate = first.adjust(rate, true)
        }
    }
    check(actions == listOf(RateStep.CUT, RateStep.CUT, RateStep.LOWER_SIZE))
    check(rate in next.min until next.start && next.initial(rate) == rate)
    check(next.initial(first.max) == next.start && next.initial(1) == next.min)
    check(first.initial(rate) == rate && first.adjust(rate, false) > rate)
    val jitter = CastRate(0L, 60)
    for (i in 1..60) check(jitter.report(17L * i, if (i == 1) 400L else 34L, false, false) == RateStep.HOLD)
    val backlog = CastRate(0L, 60)
    for (i in 1..2) check(backlog.report(i * 150L, 0, true, false) == RateStep.HOLD)
    check(backlog.report(450L, 0, true, false) == RateStep.CUT)
}

private fun checkRateControl() {
    val smart = CastVideoPlan(2048, 3145728, CastMode.AUTO, 2097152)
    val legacy = smart.copy(fastPixels = 0)
    val tall = smart.canvases(1080, 2400).first()
    val large = smart.canvases(1536, 2048).first()
    check(smart.rates(tall).first() == 60)
    check(legacy.rates(tall).first() == 30 && smart.rates(large).first() == 30)
    check(smart.copy(mode = CastMode.DETAIL).rates(tall).first() == 30)
    check(smart.copy(mode = CastMode.MOTION).canvases(1536,2048).first().pixels <= 1382400)
    check(legacy.copy(mode = CastMode.MOTION).canvases(1080,2400).first().edge <= 1280)
    val budget = smart.budget(tall,60,true)
    check(budget.min < budget.start && budget.start < budget.max && budget.max <= 24000000)
    check(budget.adjust(budget.min,true)==budget.min && budget.adjust(budget.max,false)==budget.max)
    val rate = CastRate(0,60)
    var now = 0L
    fun window(delay: Long, count: Int=30, grow: Boolean=true): RateStep {
        val from = now
        var decision = RateStep.HOLD
        for (i in 1..count) {
            now = from + 900L*i/count
            decision = rate.report(now,delay,false,grow)
        }
        return decision
    }
    check(window(130) == RateStep.CUT)
    window(30)
    check(window(120) == RateStep.CUT && window(130) == RateStep.CUT)
    check(window(150) == RateStep.LOWER_SIZE)
    repeat(20) { check(window(12,2)==RateStep.HOLD) }
    repeat(13) { check(window(23)!=RateStep.TEST_SIZE) }
    check(window(30) == RateStep.TEST_SIZE)
    repeat(30) { check(window(20,30,false)!=RateStep.TEST_SIZE) }
}
