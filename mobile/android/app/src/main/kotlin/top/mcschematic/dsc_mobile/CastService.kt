package top.mcschematic.dsc_mobile

import android.app.*
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.*
import android.util.DisplayMetrics
import android.view.WindowManager
import java.io.ByteArrayOutputStream
import java.net.HttpURLConnection
import java.net.Proxy
import java.net.URL
import org.json.JSONObject
import kotlin.math.min

/** Video uses a temporary grant. Optional control keys stay in process memory. */
class CastService : Service() {
    companion object {
        @Volatile var streaming = false; private set
        @Volatile var activeHost: String? = null; private set
        @Volatile var controlling = false; private set
        @Volatile var touchReady = false; private set
        @Volatile var videoFps = 0; private set
        @Volatile var videoKbps = 0; private set
        @Volatile var videoGeometry: Map<String, Int>? = null; private set
    }
    private val main = Handler(Looper.getMainLooper())
    private var touch: TouchLink? = null
    @Volatile private var captureSize: Pair<Int,Int>? = null
    private var area: DisplayArea? = null
    private var holdUntil = 0L
    @Volatile private var alive = false
    @Volatile private var jpegAck = 0L
    private val thread = HandlerThread("DSC-capture")
    private lateinit var queue: Handler
    private var projection: MediaProjection? = null
    @Volatile private var avc: AvcCast? = null
    private var screen: VirtualDisplay? = null
    private var reader: ImageReader? = null
    private var bitmap: Bitmap? = null
    private var packed: java.nio.ByteBuffer? = null
    private var host = ""
    private var session = ""
    private var seq = 0
    private var last = 0L
    private var fresh: ByteArray? = null
    private var failures = 0
    private val callback = object : MediaProjection.Callback() {
        override fun onStop() { finishCast() }
        override fun onCapturedContentResize(width: Int, height: Int) {
            if (width > 0 && height > 0) onSourceSize(width, height)
        }
    }
    // Projection callbacks and all codec/display changes run on the capture queue.
    private val applySize = Runnable {
        val size = captureSize ?: return@Runnable
        if (!alive || screen == null) return@Runnable
        try {
            val video = avc
            if (video != null) video.resize(size.first, size.second) else resize(size.first, size.second)
        } catch (_: Exception) { finishCast() }
    }
    private fun onSourceSize(width: Int, height: Int) {
        if (width <= 0 || height <= 0 || captureSize == (width to height)) return
        captureSize = width to height
        if (alive && screen != null) {
            queue.removeCallbacks(applySize)
            queue.postDelayed(applySize, 100)
        }
    }
    override fun onConfigurationChanged(config: android.content.res.Configuration) {
        super.onConfigurationChanged(config)
        // Only Android 14+ reports the actual shared app or screen bounds.
        if (alive && Build.VERSION.SDK_INT < 34) {
            val current = phoneArea()
            queue.post { onSourceSize(current.width, current.height) }
        }
    }
    private fun canvasChanging() {
        touchReady = false
        main.post {
            if (!alive) return@post
            holdUntil = SystemClock.elapsedRealtime() + 350
            touch?.let { TouchService.connected?.interrupt(it) }
        }
    }
    override fun onCreate() {
        super.onCreate()
        thread.start()
        queue = Handler(thread.looper)
    }
    override fun onBind(intent: Intent?) = null
    private fun foreground() {
        val channel = "screen-share"
        val manager = getSystemService(NOTIFICATION_SERVICE) as NotificationManager
        val builder = if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(NotificationChannel(channel, "手机投屏", NotificationManager.IMPORTANCE_LOW))
            Notification.Builder(this, channel)
        } else Notification.Builder(this)
        val stop = PendingIntent.getService(this, 1, Intent(this, CastService::class.java).setAction("stop"), PendingIntent.FLAG_IMMUTABLE)
        val open = PendingIntent.getActivity(this, 2, Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE)
        val notification = builder.setSmallIcon(android.R.drawable.ic_menu_share).setContentTitle("正在投屏到 DSC")
            .setContentText(if (controlling) "触摸反控已开启 · 点此返回 DSC" else "轻点返回控制，或结束投屏").setContentIntent(open).setOngoing(true)
            .addAction(android.R.drawable.ic_media_pause, "结束投屏", stop).build()
        if (Build.VERSION.SDK_INT >= 29) startForeground(34, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        else startForeground(34, notification)
    }
    @Suppress("DEPRECATION")
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent == null || intent.action == "stop") { finishCast(); return START_NOT_STICKY }
        if (streaming) return START_NOT_STICKY
        try {
            val touchKey = intent.getStringExtra("touchKey")
            controlling = touchKey != null
            foreground()
            val consent = requireNotNull(intent.getParcelableExtra<Intent>("consent"))
            host = requireNotNull(intent.getStringExtra("host"))
            session = requireNotNull(intent.getStringExtra("session"))
            require(session.matches(Regex("[0-9a-f]{64}")) && host.matches(Regex("[0-9.]{7,15}")))
            val manager = getSystemService(MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
            val projection = requireNotNull(manager.getMediaProjection(Activity.RESULT_OK, consent))
            this.projection = projection
            projection.registerCallback(callback, queue)
            val size = DisplayMetrics()
            (getSystemService(WINDOW_SERVICE) as WindowManager).defaultDisplay.getRealMetrics(size)
            streaming = true; alive = true; activeHost = host
            if (touchKey != null) connectTouch(touchKey)
            val hevc = intent.getBooleanExtra("h265",false)
            val avcAllowed = intent.getBooleanExtra("h264",false)
            val plan = CastVideoPlan(intent.getIntExtra("videoMaxLongEdge", 0), intent.getIntExtra("videoMaxPixels", 0),
                CastMode.parse(intent.getStringExtra("videoMode")), intent.getIntExtra("videoFastPixels", 0).coerceIn(0, 2048 * 1024))
            queue.post {
                if (alive) try {
                    val source = captureSize ?: (size.widthPixels to size.heightPixels)
                    val video = if (hevc || avcAllowed) AvcCast(queue, plan, ::canvasChanging, ::finishCast) { hz, kbps, geometry ->
                        if (alive) { videoFps = hz; videoKbps = kbps; videoGeometry = geometry }
                    } else null
                    // Vendor codec enumeration itself can fail before prepare tries any encoder.
                    // A failed initial probe must still leave the consent available for JPEG.
                    val surface = try { video?.prepare(hevc, avcAllowed, source.first, source.second) }
                        catch (_: Exception) { null }
                    if (video != null && surface != null) {
                        avc = video
                        val canvas = requireNotNull(video.generation).canvas
                        val dpi = resources.displayMetrics.densityDpi
                        val display = requireNotNull(projection.createVirtualDisplay("DSC", canvas.width, canvas.height, dpi,
                            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, surface, null, queue))
                        screen = display
                        video.start(host, session, display, dpi)
                    } else {
                        video?.close()
                        resize(source.first, source.second)
                        queue.post(keepAlive)
                    }
                } catch (_: Exception) { finishCast() }
            }
        } catch (_: Exception) { finishCast() }
        return START_NOT_STICKY
    }
    private fun finishCast() {
        alive = false
        stopSelf()
    }
    @Suppress("DEPRECATION")
    private fun phoneArea(): DisplayArea {
        val display = (getSystemService(WINDOW_SERVICE) as WindowManager).defaultDisplay
        val size = android.graphics.Point()
        display.getRealSize(size)
        return DisplayArea(size.x, size.y, display.rotation)
    }
    private fun unlocked(): Boolean = alive &&
        !(getSystemService(KEYGUARD_SERVICE) as KeyguardManager).isKeyguardLocked &&
        (getSystemService(POWER_SERVICE) as PowerManager).isInteractive

    private fun connectTouch(key: String) {
        check(Build.VERSION.SDK_INT >= 26 && key.matches(Regex("[0-9a-f]{64}")))
        val service = requireNotNull(TouchService.connected)
        val link = TouchLink()
        touch = link
        area = phoneArea()
        service.attach(link, { unlocked() && area == phoneArea() }, ::finishCast)
        link.start(host, session, key, { report -> main.post {
            if (!alive || touch !== link) return@post
            if (!unlocked() || TouchService.connected !== service) { finishCast(); return@post }
            val now = SystemClock.elapsedRealtime()
            val current = phoneArea()
            if (area != current) {
                area = current; holdUntil = now + 350
                service.interrupt(link)
                if (Build.VERSION.SDK_INT < 34) queue.post { onSourceSize(current.width, current.height) }
            }
            val captured = captureSize
            val full = Build.VERSION.SDK_INT < 34 || captured == (current.width to current.height)
            val video = avc
            val generation = video?.generation
            val ack = if (video == null) jpegAck else generation?.acknowledged ?: 0L
            touchReady = full && now >= holdUntil && ack > 0
            if (!touchReady) service.interrupt(link)
            if (report == null) return@post
            if (report.cancel) { service.interrupt(link, boardCancelled = true); return@post }
            if (report.fingers.isEmpty()) { service.receive(link, emptyList(), now); return@post }
            val stale = now - report.time > 250 || if (video == null) report.frame !in (ack - 12)..(ack + 4)
                else generation == null || video.generation !== generation || !generation.accepts(report.frame, report.w, report.h)
            val points = report.fingers.mapNotNull { p -> current.project(p[0],p[1],p[2],report.w,report.h) }
            val invalid = !touchReady || stale || points.size != report.fingers.size
            service.receive(link, if (invalid) null else points, report.time)
        } }, ::finishCast)
    }
    private fun resize(width: Int, height: Int) {
        val scale = min(1.0, min(800.0 / width, 600.0 / height))
        val w = (width * scale).toInt().coerceAtLeast(2) and -2
        val h = (height * scale).toInt().coerceAtLeast(2) and -2
        if (reader?.width == w && reader?.height == h) return
        val dpi = resources.displayMetrics.densityDpi
        val old = reader
        val next = ImageReader.newInstance(w, h, PixelFormat.RGBA_8888, 2)
        reader = next
        fresh = null
        next.setOnImageAvailableListener({ input ->
            if (alive && input === reader) try {
                val frame = input.acquireLatestImage()?.use { image ->
                    if (SystemClock.elapsedRealtime() - last < 80) return@use null
                    val plane = image.planes[0]
                    val stride = plane.rowStride / 4
                    check(plane.pixelStride == 4 && stride >= w)
                    var b = bitmap
                    if (b == null || b.width != w || b.height != h) {
                        b?.recycle()
                        b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
                        bitmap = b
                    }
                    val src = plane.buffer
                    if (stride == w) {
                        b.copyPixelsFromBuffer(src)
                    } else {
                        // The last row need only include visible pixels, not stride padding.
                        val target = packed?.takeIf { it.capacity() == w * h * 4 }
                            ?: java.nio.ByteBuffer.allocateDirect(w * h * 4).also { packed = it }
                        target.clear()
                        val origin = src.position()
                        check(src.remaining() >= (h - 1) * plane.rowStride + w * 4)
                        for (y in 0 until h) {
                            val start = origin + y * plane.rowStride
                            src.limit(start + w * 4)
                            src.position(start)
                            target.put(src)
                        }
                        target.flip()
                        b.copyPixelsFromBuffer(target)
                    }
                    val bytes = ByteArrayOutputStream(49152)
                    for (q in intArrayOf(78, 55, 36)) {
                        bytes.reset()
                        if (b.compress(Bitmap.CompressFormat.JPEG, q, bytes) && bytes.size() <= 196608) break
                    }
                    if (bytes.size() in 32..196608) bytes.toByteArray() else null
                }
                if (frame != null) { fresh = frame; submit(frame) }
            } catch (_: Exception) { finishCast() }
        }, queue)
        try {
            val current = screen
            if (current == null) {
                screen = requireNotNull(projection!!.createVirtualDisplay("DSC", w, h, dpi,
                    DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, next.surface, null, queue))
            } else {
                current.resize(w, h, dpi)
                current.surface = next.surface
            }
        } finally { old?.close() }
    }
    private val keepAlive = object : Runnable {
        override fun run() {
            if (!alive) return
            if (SystemClock.elapsedRealtime() - last > 1400) fresh?.let { submit(it) }
            queue.postDelayed(this, 1000)
        }
    }
    private fun submit(frame: ByteArray) {
        last = SystemClock.elapsedRealtime()
        try {
            val ack = post("frame", frame)
            if (ack?.optInt("sequence") != seq) finishCast() else { failures = 0; jpegAck = seq.toLong() }
        } catch (_: Exception) { if (++failures >= 3) finishCast() }
    }
    private fun post(action: String, frame: ByteArray?): JSONObject? {
        val conn = URL("http://$host:17832/v1/cast/$action").openConnection(Proxy.NO_PROXY) as HttpURLConnection
        try {
            conn.instanceFollowRedirects = false
            conn.connectTimeout = 1400; conn.readTimeout = 1800
            conn.requestMethod = "POST"; conn.doOutput = true
            conn.setRequestProperty("Authorization", "DSC-Cast $session")
            conn.setRequestProperty("Content-Type", if (frame != null) "image/jpeg" else "application/json")
            if (frame != null) conn.setRequestProperty("X-DSC-Frame", (++seq).toString())
            val data = frame ?: "{}".toByteArray()
            conn.setFixedLengthStreamingMode(data.size)
            conn.outputStream.use { it.write(data) }
            if (conn.responseCode != 200 || conn.contentLength !in 1..4096) return null
            return JSONObject(conn.inputStream.bufferedReader().use { it.readText() })
        } finally { conn.disconnect() }
    }
    override fun onDestroy() {
        alive = false
        touch?.let { it.close(); TouchService.connected?.detach(it) }
        videoFps = 0; videoKbps = 0; videoGeometry = null
        touch = null; touchReady = false; controlling = false; activeHost = null; streaming = false
        projection?.unregisterCallback(callback)
        projection?.stop()
        queue.post {
            screen?.release(); avc?.close(); reader?.close(); bitmap?.recycle(); packed = null; fresh = null
            if (session.isNotEmpty()) runCatching { post("stop", null) }
            thread.quitSafely()
        }
        if (Build.VERSION.SDK_INT >= 24) stopForeground(STOP_FOREGROUND_REMOVE) else stopForeground(true)
        super.onDestroy()
    }
}
