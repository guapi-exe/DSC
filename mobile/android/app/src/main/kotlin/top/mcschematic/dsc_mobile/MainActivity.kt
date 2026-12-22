package top.mcschematic.dsc_mobile

import android.content.Intent
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

class MainActivity : FlutterActivity() {
    private var request: MethodChannel.Result? = null
    private var capture: Intent? = null
    @Deprecated("FlutterActivity dispatches activity results")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        if (requestCode != 7042) return
        val answer = request ?: return
        val start = capture
        request = null; capture = null
        if (resultCode != RESULT_OK || data == null || start == null) { answer.success(false); return }
        try {
            start.putExtra("consent", data)
            if (Build.VERSION.SDK_INT >= 26) startForegroundService(start) else startService(start)
            answer.success(true)
        } catch (_: Exception) { answer.error("capture", "系统未能启动投屏", null) }
    }
    private val alias = "dsc.screen.v1"
    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply {
            init(KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
        }.generateKey()
    }
    override fun configureFlutterEngine(engine: FlutterEngine) {
        super.configureFlutterEngine(engine)
        MethodChannel(engine.dartExecutor.binaryMessenger, "dsc/cast").setMethodCallHandler { call, reply ->
            when (call.method) {
                "start" -> {
                    if (request != null || CastService.streaming) { reply.error("busy", "请先结束上一次投屏", null); return@setMethodCallHandler }
                    request = reply
                    capture = Intent(this, CastService::class.java)
                        .putExtra("host", call.argument<String>("host"))
                        .putExtra("session", call.argument<String>("session"))
                        .putExtra("h264", call.argument<Boolean>("h264") == true)
                        .putExtra("h265", call.argument<Boolean>("h265") == true)
                    try {
                        val pm = getSystemService(MEDIA_PROJECTION_SERVICE) as MediaProjectionManager
                        startActivityForResult(pm.createScreenCaptureIntent(), 7042)
                    } catch (_: Exception) {
                        request = null; capture = null
                        reply.error("capture", "无法请求屏幕录制授权", null)
                    }
                }
                "stop" -> { stopService(Intent(this, CastService::class.java)); reply.success(null) }
                else -> reply.notImplemented()
            }
        }
        val prefs = getSharedPreferences("linked", MODE_PRIVATE)
        MethodChannel(engine.dartExecutor.binaryMessenger, "dsc/credentials").setMethodCallHandler { call, reply ->
            try {
                when (call.method) {
                    "updateRead" -> reply.success(prefs.getString("firmware", null))
                    "updateWrite" -> {
                        check(prefs.edit().putString("firmware", call.arguments as String).commit())
                        reply.success(null)
                    }
                    "read" -> reply.success(prefs.getString(alias, null)?.let {
                        val blob = Base64.decode(it, Base64.NO_WRAP)
                        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, blob, 0, 12))
                        String(cipher.doFinal(blob, 12, blob.size - 12), Charsets.UTF_8)
                    })
                    "save" -> {
                        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                        cipher.init(Cipher.ENCRYPT_MODE, key())
                        val raw = (call.arguments as String).toByteArray(Charsets.UTF_8)
                        val blob = cipher.iv + cipher.doFinal(raw)
                        check(prefs.edit().putString(alias, Base64.encodeToString(blob, Base64.NO_WRAP)).commit())
                        reply.success(null)
                    }
                    "clear" -> {
                        check(prefs.edit().remove(alias).commit())
                        reply.success(null)
                    }
                    else -> reply.notImplemented()
                }
            } catch (_: Exception) {
                reply.error("vault", "无法访问已保存的设备", null)
            }
        }
    }
}
