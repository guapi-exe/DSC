package top.mcschematic.dsc_mobile

import kotlin.math.abs
import kotlin.math.min

// Host-side test: kotlinc CastVideoPlan.kt CastRate.kt TouchProtocol.kt CastVideoPlanTest.kt -include-runtime -d plan.jar
// java -jar plan.jar
fun main() {
    checkPortraitDetail()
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

private fun checkPortraitDetail() {
    val plan = CastVideoPlan(2048, 3145728, CastMode.AUTO, 2097152)
    val phone = plan.encoderCanvases(1080, 2296)
    check(phone.take(3) == listOf(VideoCanvas(976,2048), VideoCanvas(992,2048), VideoCanvas(1024,2048)))
    val wide = phone.first { it.width % 64 == 0 }
    val display = DisplayArea(1080,2296,0)
    check(wide.edge == 2048 && display.project(1,0,32768,wide.width,wide.height)==null)
    val mid = checkNotNull(display.project(1,32768,32768,wide.width,wide.height))
    check(abs(mid.x - 540) < 1 && abs(mid.y - 1148) < 1)
    check(plan.encoderCanvases(2400,1080) == plan.canvases(2400,1080))
    check(CastVideoPlan(0,0).encoderCanvases(1080,2400) == listOf(VideoCanvas(1280,960)))
    for (budget in listOf(1280*960, 1920*1080, 2048*1536)) {
        for (mode in CastMode.values()) {
            val test = plan.copy(maxPixels = budget,mode = mode)
            val options = test.encoderCanvases(1080,2296)
            check(options.all { it.pixels <= budget && it.width <= 1536 && it.height <= 2048 })
            if (mode==CastMode.MOTION) check(options.all { it.pixels <= 1382400 })
        }
    }
    val a = phone.first()
    val ladder = CastLadder(plan)
    fun stepAt(ms: Long, step: RateStep, active: VideoCanvas = a, fps: Int = 30) =
        ladder.change(active, fps, 1080,2296,ms,step)
    check(stepAt(3200, RateStep.LOWER_SIZE, fps = 60))
    check(ladder.ceiling == 2048 && ladder.fpsLimit == 30)
    check(stepAt(7000, RateStep.LOWER_SIZE) && ladder.ceiling == 1920)
    check(!ladder.canGrow(14999) && ladder.canGrow(15000))
    val lower = plan.canvases(1080,2296,1920).first()
    check(stepAt(15000,RateStep.TEST_SIZE,lower) && ladder.ceiling==2048)
    check(!ladder.canRaiseFps(a,20000) && ladder.canRaiseFps(a,24000))
    check(stepAt(25000,RateStep.TEST_FPS) && ladder.fpsLimit == 60)
    check(stepAt(28500,RateStep.LOWER_SIZE,fps=60) && ladder.fpsLimit == 30)
    check(!ladder.canRaiseFps(a,58000) && ladder.canRaiseFps(a,59000))
    ladder.sourceChanged()
    check(ladder.fpsLimit == 60)
    check(ladder.change(a,60,1080,2296,60000,RateStep.LOWER_SIZE,hard=true))
    check(ladder.ceiling == 1920 && !ladder.canGrow(120000))
    val failed = CastLadder(plan)
    check(failed.change(a,60,1080,2296,5000,RateStep.LOWER_SIZE,sizeOnly=true))
    check(failed.canGrow(14000))
    failed.configured(plan.canvases(1080,2296,1600).first(),1920,2048)
    check(!failed.canGrow(14000))
    fun still(delay: Long, payload: Int, vertical: Boolean): List<RateStep> {
        val rate=CastRate(0,30,vertical)
        return (1..20).map { rate.report(it*500L,delay,false,it>=16,payload) }
    }
    check(still(35,1100,true).withIndex().filter { it.value != RateStep.HOLD }.map { it.index to it.value } == listOf(15 to RateStep.TEST_SIZE))
    check(still(35,0,true).all { it==RateStep.HOLD })
    check(still(120,1100,true).all { it==RateStep.HOLD })
    check(still(35,1100,false).all { it==RateStep.HOLD })
    check(still(105,200_000,true).all { it==RateStep.HOLD })
    // Two 12 s reading intervals over Wi-Fi: full refreshes are much larger
    // than repeat frames, but TCP is always drained by the next repeat.
    val wifi = CastRate(0,30,true)
    val delays = listOf(109,17,64,40,72,15,63,17,99,15,63,14,65,18,111,16,68,20,59,17,70,15,84,18)
    val probes = delays.mapIndexed { i,ms ->
        val now = i * 500L + ms
        wifi.report(now,ms.toLong(),false,now >= 8000,if (i%2==0) 215000 else 11000)
    }
    check(probes.count { it == RateStep.TEST_SIZE } == 1 && RateStep.LOWER_SIZE !in probes)
}
