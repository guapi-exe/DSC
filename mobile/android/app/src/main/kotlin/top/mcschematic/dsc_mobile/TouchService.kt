package top.mcschematic.dsc_mobile

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.accessibilityservice.GestureDescription.StrokeDescription
import android.content.Intent
import android.graphics.Path
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.accessibility.AccessibilityEvent
import java.util.ArrayDeque

/** No window or accessibility-event collection. Only an explicitly authorised
 * CastService session can attach a verified touch return stream. */
class TouchService : AccessibilityService() {
    companion object {
        internal var connected: TouchService? = null
            private set
    }
    private val main = Handler(Looper.getMainLooper())
    private var owner: TouchLink? = null
    private var detached: (() -> Unit)? = null
    private var guard: (() -> Boolean)? = null
    private data class Track(val finger: Finger, val stroke: StrokeDescription)
    private data class Target(val points: Map<Int, Finger>, val time: Long)
    private val targets = ArrayDeque<Target>()
    private var tracks = emptyMap<Int, Track>()
    private var inFlight = false
    private var blocked = false
    private var physicalDown = false
    private var ending = false
    private val release = Runnable { cancelContact() }

    override fun onServiceConnected() { connected = this }
    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit
    override fun onInterrupt() { cancelContact() }
    override fun onUnbind(intent: Intent?): Boolean { disconnect(); return super.onUnbind(intent) }
    override fun onDestroy() { disconnect(); super.onDestroy() }
    private fun disconnect() {
        if (connected === this) connected = null
        val stop = detached
        owner?.let { detach(it) }
        stop?.invoke()
    }
    internal fun attach(link: TouchLink, valid: () -> Boolean, onLost: () -> Unit) {
        check(owner == null && !inFlight && tracks.isEmpty())
        owner = link; guard = valid; detached = onLost; physicalDown = false; blocked = false; ending = false
    }
    internal fun detach(link: TouchLink) {
        if (link !== owner) return
        owner = null; guard = null; detached = null
        cancelContact()
    }
    // A resize can arrive on an idle heartbeat. Only suppress an actual held
    // finger until release. A board CANCEL already waits for all contacts up.
    internal fun interrupt(link: TouchLink, boardCancelled: Boolean = false) {
        if (owner !== link) return
        if (boardCancelled) physicalDown = false
        if (physicalDown || boardCancelled || tracks.isNotEmpty() || inFlight) cancelContact()
    }
    private fun cancelContact() {
        main.removeCallbacks(release)
        targets.clear(); blocked = physicalDown; ending = true
        pump()
    }
    internal fun receive(link: TouchLink, points: List<Finger>?, time: Long) {
        if (owner !== link) return
        physicalDown = points == null || points.isNotEmpty()
        if (points == null) { cancelContact(); return }
        if (blocked) { if (points.isEmpty()) blocked = false; return }
        val next = Target(points.associateBy { it.id }, time)
        // Preserve DOWN/UP, replace intermediate movement while Android draws.
        if (targets.isNotEmpty() && targets.last.points.keys == next.points.keys &&
            tracks.keys == next.points.keys) targets.removeLast()
        if (targets.size >= 8) { cancelContact(); return }
        targets.addLast(next)
        main.removeCallbacks(release)
        if (points.isNotEmpty()) main.postDelayed(release, 10000)
        pump()
    }
    private fun pump() {
        if (inFlight) return
        if (ending && tracks.isEmpty()) ending = false
        val target = if (ending) Target(emptyMap(), 0) else targets.pollFirst() ?: return
        if (!ending && (guard?.invoke() != true || SystemClock.elapsedRealtime() - target.time > 250)) {
            cancelContact(); return
        }
        if (target.points.isEmpty() && tracks.isEmpty()) { pump(); return }
        val next = mutableMapOf<Int, Track>()
        val builder = GestureDescription.Builder()
        try {
            for (id in tracks.keys + target.points.keys) {
                val old = tracks[id]
                val to = target.points[id]
                val from = old?.finger ?: requireNotNull(to)
                val path = Path().apply {
                    moveTo(from.x, from.y)
                    if (to != null && from != to) lineTo(to.x, to.y)
                }
                val stroke = old?.stroke?.continueStroke(path, 0, 8, to != null)
                    ?: StrokeDescription(path, 0, 8, true)
                builder.addStroke(stroke)
                if (to != null) next[id] = Track(to, stroke)
            }
            inFlight = true
            check(dispatchGesture(builder.build(), object : GestureResultCallback() {
                override fun onCompleted(gestureDescription: GestureDescription?) {
                    tracks = next; inFlight = false; pump()
                }
                override fun onCancelled(gestureDescription: GestureDescription?) {
                    tracks = emptyMap(); inFlight = false; targets.clear(); ending = false
                    blocked = physicalDown && owner != null
                }
            }, main))
        } catch (_: RuntimeException) {
            inFlight = false; tracks = emptyMap(); targets.clear(); ending = false
            detached?.invoke()
        }
    }
}
