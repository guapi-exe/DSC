"""Real loopback TLS/codec tests. No capture, audio hardware or device required."""
from concurrent.futures import ThreadPoolExecutor
import datetime
import hashlib
from pathlib import Path
import socket
import ssl
import struct
import tempfile
from threading import Event
import unittest
from unittest.mock import patch

from sender import portable as p
from sender.system_audio import Loopback, BLOCK, HEADER


def temporary_identity(root):
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import ec
    now = datetime.datetime.now(datetime.timezone.utc)
    key = ec.generate_private_key(ec.SECP256R1())
    name = x509.Name([x509.NameAttribute(x509.oid.NameOID.COMMON_NAME, 't113-side-screen')])
    cert = (x509.CertificateBuilder().subject_name(name).issuer_name(name).public_key(key.public_key())
            .serial_number(x509.random_serial_number()).not_valid_before(now - datetime.timedelta(minutes=1))
            .not_valid_after(now + datetime.timedelta(minutes=10))
            .add_extension(x509.SubjectAlternativeName([x509.DNSName('t113-side-screen')]), False)
            .sign(key, hashes.SHA256()))
    for file in ('ca.pem', 'host.crt'):
        (root / file).write_bytes(cert.public_bytes(serialization.Encoding.PEM))
    (root/'host.key').write_bytes(key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8,
                                                  serialization.NoEncryption()))
    (root/'server.sha256').write_text(hashlib.sha256(cert.public_bytes(serialization.Encoding.DER)).hexdigest())


class StreamTests(unittest.TestCase):
    def test_compatible_audio_channel_and_rotation(self):
        import av
        import numpy as np
        with tempfile.TemporaryDirectory() as d, ThreadPoolExecutor(1) as executor:
            root = Path(d)
            temporary_identity(root)
            for enable, support, wire in ((False, True, 11), (True, False, 11), (True, True, 14)):
                with self.subTest(enable=enable, support=support), socket.socket() as server:
                    server.bind(('127.0.0.1', 0))
                    server.listen(1)
                    server.settimeout(5)
                    idle_audio = Event()
                    def receive():
                        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
                        ctx.load_cert_chain(root/'host.crt', root/'host.key')
                        ctx.load_verify_locations(root/'ca.pem')
                        ctx.verify_mode = ssl.CERT_REQUIRED
                        ctx.set_alpn_protocols((['t113-screen/14'] if support else [])+['t113-screen/11'])
                        with server.accept()[0] as peer, ctx.wrap_socket(peer, server_side=True) as s:
                            s.settimeout(4)
                            self.assertEqual(s.selected_alpn_protocol(), f't113-screen/{wire}')
                            s.sendall(f'T113SCREEN/{wire} 2048 1536 usb 1 60 180 16\n'.encode())
                            decoder = av.CodecContext.create('h264','r')
                            sounds, frames = 0, 0
                            while frames < 3:
                                header = p.exact(s, 16)
                                if header[:4] == b'PCM1':
                                    self.assertEqual(header, HEADER)
                                    self.assertEqual(p.exact(s, BLOCK), bytes(BLOCK))
                                    sounds += 1
                                    if frames == 1 and sounds == 2:
                                        idle_audio.set()
                                    continue
                                magic, seq, n, tick, kind = struct.unpack('>4sIIHH', header)
                                self.assertEqual((magic, seq, tick, kind), (b'TDS1', frames+1, 16667, 18))
                                frame, = decoder.decode(av.Packet(p.exact(s,n)))
                                image = frame.reformat(format='rgb24', src_colorspace='ITU709').to_ndarray()
                                self.assertEqual(image.shape, (960,1280,3))
                                self.assertLess(image[0,0].max(), 10)
                                self.assertGreater(image[750,1100,0], 200)
                                self.assertGreater(image[200,100,2], 200)
                                s.sendall(struct.pack('>4sIIIHH', b'VH01', seq, seq, 3, 180, 0))
                                frames += 1
                            return sounds
                    future = executor.submit(receive)
                    sample = np.zeros((90,160,4), dtype=np.uint8)
                    sample[:45,:80,2] = 255
                    sample[45:,80:,0] = 255
                    encoder = p.Encoder(1,60,False,False,False)
                    usb = type('Route', (), {'endpoint': server.getsockname})()
                    with p.connect(root, {'transport':'usb'}, usb, enable, False) as sock:
                        sound = sock.system_audio = Loopback(enable, sock)
                        self.assertEqual(sound.enabled, wire==14)
                        with p.FrameTransfer(sock, p.exact, None, depth=2) as tx:
                            for idx in (1,2,3):
                                if idx == 2:
                                    sound.feed(bytes(BLOCK-17))
                                    sound.feed(bytes(BLOCK+17))
                                    # No frames or pending ACKs can wake the writer during this pause.
                                    if wire == 14:
                                        self.assertTrue(idle_audio.wait(2), 'audio stalled on a static desktop')
                                payload = encoder.encode((sample.tobytes(),160,90), True, idx==1)
                                ack = tx.submit(True, idx, payload, interval_us=16667, preflipped=True)
                                self.assertEqual(ack.result(5)[2], idx)
                                self.assertEqual(ack.timings['degrees'],180)
                        self.assertEqual(future.result(5), 2 if wire==14 else 0)

    def test_bgr_and_bgra_match_panel_video_matrix(self):
        import numpy as np
        # Non-primary colours expose a 601/709 mismatch even when black,
        # white and saturated colour bars clip to almost identical RGB.
        width, height = p.SIZES[3]
        palette = np.array([[212, 44, 52], [56, 188, 87], [63, 98, 207], [230, 189, 66]])
        for channels, flipped, scale in ((3, False, 1), (4, True, 2)):
            with self.subTest(channels=channels, flipped=flipped):
                source = np.full((height//scale, width//scale, channels), 255, np.uint8)
                source[:, :, :3] = np.repeat(palette[:, ::-1], width//(4*scale), axis=0)
                sample = source.tobytes(), width//scale, height//scale
                frame = p.frame_for_panel(sample, (width, height), flipped)
                rgb = frame.reformat(format='rgb24', src_colorspace='ITU709').to_ndarray()
                actual = rgb[height//2, width//8::width//4]
                expected = palette[::-1] if flipped else palette
                np.testing.assert_allclose(actual, expected, atol=6, rtol=0)

    def test_portal_colour_planes_survive_flip_and_profile_change(self):
        import numpy as np
        for width, height in p.SIZES:
            with self.subTest(size=(width,height)):
                y = np.full((height,width), 48, dtype=np.uint8)
                y[0,0] = 200
                uv = np.full((height//2,width//2), 75, dtype=np.uint8)
                uv[0,0] = 110
                data = y.tobytes() + uv.tobytes() + np.full_like(uv,175).tobytes()
                sample = data, width, height
                frame = p.frame_for_panel(sample, (width,height), False)
                self.assertEqual(frame.to_ndarray().tobytes(), data)
                rev = p.frame_for_panel(sample, (width,height), True).to_ndarray().ravel()
                self.assertEqual([rev[0],rev[width*height-1],rev[width*height],rev[width*height*5//4-1],rev[-1]], [48,200,75,110,175])
                small = p.frame_for_panel(sample, p.SIZES[2], False)
                self.assertEqual((small.width, small.height), p.SIZES[2])

    def test_playback_resume_cannot_emit_stale_partial_block(self):
        channel = type('Socket', (), {'selected_alpn_protocol':lambda self:'t113-screen/14',
                                     'sendall':lambda self, data: packets.append(data)})()
        packets=[]
        with patch('sender.system_audio.time.monotonic',return_value=0) as now:
            sound=Loopback(True, channel)
            sound.feed(bytes(BLOCK+33))
            sound.flush(channel)
            now.return_value=2
            self.assertEqual(sound.status(),'starting')
            sound.feed(b'X'*BLOCK)
            sound.flush(channel)
            self.assertEqual(sound.status(),'sending')
            self.assertEqual(packets, [HEADER+bytes(BLOCK), HEADER+b'X'*BLOCK])
            sound.feed(bytes(BLOCK))
            sound.close()
            sound.feed(bytes(BLOCK))
            sound.flush(channel)
            self.assertEqual(len(packets),2)

    def test_old_audio_never_delivered(self):
        mock = type('S', (), {'selected_alpn_protocol':lambda self:'t113-screen/15'})()
        sound = Loopback(True, mock)
        with patch('sender.system_audio.time.monotonic',return_value=0):
            sound.feed(bytes(5*BLOCK))
        sound.flush(mock)
        self.assertEqual((sound.dropped, sound.sent),(5,0))
        self.assertEqual(p.protocol_version(mock),13)
