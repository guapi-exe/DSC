package top.mcschematic.dsc_mobile

import android.os.SystemClock
import java.io.DataInputStream
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.Socket
import java.security.SecureRandom
import kotlin.concurrent.thread

internal class TouchLink {
    private val socket = Socket(Proxy.NO_PROXY)
    @Volatile private var closed = false
    fun start(host: String, session: String, key: String, onFrame: (TouchReport?) -> Unit, stop: () -> Unit) {
        thread(name = "DSC-touch", isDaemon = true) {
            try {
                val nonce = ByteArray(16).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }
                val decoder = TouchDecoder(key, session, nonce)
                socket.tcpNoDelay = true
                socket.soTimeout = 1900
                socket.connect(InetSocketAddress(host, 17832), 1500)
                val body = "{\"nonce\":\"$nonce\"}"
                val head = "POST /v1/cast/touch HTTP/1.1\r\nHost: $host\r\nAuthorization: DSC-Cast $session\r\n" +
                    "Connection: Upgrade\r\nUpgrade: DSC-Touch/1\r\nContent-Type: application/json\r\nContent-Length: ${body.length}\r\n\r\n"
                socket.getOutputStream().write((head + body).toByteArray(Charsets.US_ASCII))
                val input = DataInputStream(socket.getInputStream().buffered())
                val reply = StringBuilder()
                while (reply.length < 1024 && !reply.endsWith("\r\n\r\n")) reply.append(input.readUnsignedByte().toChar())
                check(reply.startsWith("HTTP/1.1 101 ") && reply.contains("\r\nUpgrade: DSC-Touch/1\r\n") && reply.endsWith("\r\n\r\n"))
                val buffer = ByteArray(64)
                while (!closed) {
                    input.readFully(buffer)
                    onFrame(decoder.read(buffer, SystemClock.elapsedRealtime()))
                }
            } catch (_: Exception) {
                if (!closed) stop()
            } finally { close() }
        }
    }
    fun close() {
        closed = true
        runCatching { socket.close() }
    }
}
