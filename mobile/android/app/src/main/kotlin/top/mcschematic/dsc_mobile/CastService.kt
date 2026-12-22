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

/** Only the temporary display grant reaches this service. No audio capture. */
class CastService : Service() {
    companion object { @Volatile var streaming = false; private set }
    private val thread = HandlerThread("DSC-capture")
    private lateinit var queue: Handler
    private var projection: MediaProjection? = null
    private var avc: AvcCast? = null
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
        override fun onStop() { stopSelf() }
        override fun onCapturedContentResize(width: Int, height: Int) {
            if (streaming && avc == null && screen != null && width > 0 && height > 0) try { resize(width, height) } catch (_: Exception) { stopSelf() }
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
            .setContentText("轻点返回控制，或结束投屏").setContentIntent(open).setOngoing(true)
            .addAction(android.R.drawable.ic_media_pause, "结束投屏", stop).build()
        if (Build.VERSION.SDK_INT >= 29) startForeground(34, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION)
        else startForeground(34, notification)
    }
    @Suppress("DEPRECATION")
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent == null || intent.action == "stop") { stopSelf(); return START_NOT_STICKY }
        if (streaming) return START_NOT_STICKY
        try {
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
            streaming = true
            val hevc = intent.getBooleanExtra("h265",false)
            val avcAllowed = intent.getBooleanExtra("h264",false)
            queue.post {
                if (streaming) try {
                    val video = if (hevc || avcAllowed) AvcCast(queue) { stopSelf() } else null
                    val surface = video?.prepare(hevc, avcAllowed)
                    if (video != null && surface != null) {
                        avc = video
                        screen = requireNotNull(projection.createVirtualDisplay("DSC",1280,960,resources.displayMetrics.densityDpi,
                            DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,surface,null,queue))
                        video.start(host,session)
                    } else {
                        video?.close()
                        resize(size.widthPixels,size.heightPixels)
                        queue.post(keepAlive)
                    }
                } catch (_: Exception) { stopSelf() }
            }
        } catch (_: Exception) { stopSelf() }
        return START_NOT_STICKY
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
            if (streaming && input === reader) try {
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
            } catch (_: Exception) { stopSelf() }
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
            if (!streaming) return
            if (SystemClock.elapsedRealtime() - last > 1400) fresh?.let { submit(it) }
            queue.postDelayed(this, 1000)
        }
    }
    private fun submit(frame: ByteArray) {
        last = SystemClock.elapsedRealtime()
        try {
            val ack = post("frame", frame)
            if (ack?.optInt("sequence") != seq) stopSelf() else failures = 0
        } catch (_: Exception) { if (++failures >= 3) stopSelf() }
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
        streaming = false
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
