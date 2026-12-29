"""Portable motion / still handoff with generated pixels and a loopback receiver."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import socket
import ssl
import struct
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import av
import numpy as np

from sender import portable as p
from sender import portable_text as text
from sender.portable_input import Keyboard
from test_portable import temporary_identity


W, H = p.SIZES[3]


def pixels():
    data = np.zeros((H, W, 3), np.uint8)
    data[31:920:5, 21:721:3] = (11, 90, 255)
    data[55:860:7, 22:721:3] = (230, 30, 17)
    data[-1, -1] = (28, 153, 15)
    return data


@unittest.skipIf(text.block is None, 'Install the pinned python-lz4 wheel for full-colour tests')
class TextTests(unittest.TestCase):
    def test_exact_bgr_and_bgra_rows_survive_strip_splitting(self):
        expected = pixels()
        expected[65:85] = np.random.default_rng(22).integers(0, 256, (20, W, 3), np.uint8)
        bgra = np.empty((H, W, 4), np.uint8)
        bgra[:, :, :3], bgra[:, :, 3] = expected, 77
        for source in (expected, bgra):
            for wireless in (False, True):
                maximum = (24 if wireless else 48)*1024
                stages = text.bands((source.tobytes(), W, H), wireless)
                self.assertTrue(stages)
                decoded = bytearray()
                total = 16
                for item in stages:
                    x, y, width, height, length = struct.unpack_from('>HHHHI', item)
                    total += 16+len(item)
                    self.assertEqual((x, width, y*W*3, length+12), (0, W, len(decoded), len(item)))
                    self.assertTrue(0 < height <= 96 and len(item)+16 <= maximum)
                    decoded.extend(text.block.decompress(item[12:], uncompressed_size=W*height*3))
                self.assertLessEqual(total, maximum*32)
                self.assertEqual(decoded, expected.tobytes())

    def test_letterbox_never_rebuild_from_subsampled_pixels_or_overrun_budget(self):
        source = np.full((90, 160, 4), 250, np.uint8)
        sample = source.tobytes(), 160, 90
        image = text.panel_pixels(sample)
        frame = p.frame_for_panel(sample, (W, H), False)
        video = frame.reformat(format='bgr24', src_colorspace='ITU709').to_ndarray()
        for data in (image, video):
            self.assertEqual(data.shape, (H, W, 3))
            self.assertLess(data[:190].max(), 5)
            self.assertGreater(data[192:1344].min(), 235)
            self.assertLess(data[1346:].max(), 5)
        noisy = np.random.default_rng(113).integers(0, 256, (H, W, 3), np.uint8)
        for wireless in (False, True):
            self.assertIsNone(text.bands((noisy.tobytes(), W, H), wireless))
            self.assertIsNone(text.bands((bytes(W*H*3//2), W, H), wireless))

    def test_only_negotiated_native_full_colour_and_normal_codecs(self):
        for version in (10, 11, 12, 13, 14, 15):
            channel = SimpleNamespace(panel_profile=3, full_colour=True, panel_degrees=180,
                                      selected_alpn_protocol=lambda: f't113-screen/{version}')
            self.assertFalse(p.can_refine(channel, {'profile': 'fast', 'codec': 'auto'}))
            for codec in ('auto', 'ultra', 'lossless'):
                self.assertEqual(p.can_refine(channel, {'profile': 'original', 'codec': codec}),
                                 version in (11, 13, 14, 15) and codec != 'lossless')
            for change in ({'panel_profile': 1}, {'full_colour': False}, {'panel_degrees': 90}):
                with patch.dict(vars(channel), change):
                    self.assertFalse(p.can_refine(channel, {'profile': 'original', 'codec': 'auto'}))

    def test_slow_encoder_cannot_starve_full_colour_on_an_unchanged_desktop(self):
        # Model a CPU slower than the idle refresh period. An ACK arrives on
        # the next capture, as it would on a real asynchronous connection.
        from concurrent.futures import Future
        clock = SimpleNamespace(now=11.)
        clock.monotonic = clock.perf_counter = lambda: clock.now
        clock.sleep = lambda delay: setattr(clock, 'now', clock.now + delay)
        channel = SimpleNamespace(panel_degrees=0, frame_cap=30, panel_profile=3, full_colour=True)
        sound = SimpleNamespace(start=lambda: None)
        encoder = Mock(hevc=False, size=(W, H), bitrate=20_000_000)
        sent, outstanding = [], []

        def encode(*args):
            clock.sleep(.82)
            return b'frame'

        def get(*args):
            clock.sleep(.035)
            if outstanding:
                seq, task = outstanding.pop(0)
                task.set_result((5, b'VH01', seq, clock.now, 0))
            if clock.now > 30 or (sent and sent[-1] == 33):
                raise p.CaptureClosed('end of sample')
            return frame

        def submit(video, seq, *args, **kwargs):
            task = Future()
            task.timings = {}
            if video:
                sent.append(18)
                outstanding.append((seq, task))
            else:
                sent.append(kwargs['rgb_packet'][15])
                task.set_result((8, b'RGB1', seq, clock.now, 0))
            return task

        frame = (b'unchanged', W, H)
        encoder.encode.side_effect = encode
        with patch.object(p, 'Encoder', return_value=encoder), patch.object(p, 'time', clock), \
                patch.object(p, 'protocol_version', return_value=11), patch.object(p, 'FrameTransfer') as tx, \
                patch.object(text, 'bands', return_value=[b'row']), self.assertRaises(p.CaptureClosed):
            tx.return_value.__enter__.return_value.submit.side_effect = submit
            p._stream(channel, 'usb', {'fps': 30, 'profile': 'original', 'codec': 'auto'},
                      SimpleNamespace(get=get), sound, Mock())
        self.assertEqual(sent[-2:], [160, 33])
        self.assertLessEqual(sent.count(18), 6)

    def test_commit_then_idle_ping_and_motion_or_cancel_before_commit(self):
        # A real TLS sender with H.264 first, then an exact hidden surface. The
        # receiver changes source pixels either just before commit or after PING.
        expected = pixels().tobytes()
        changed = (bytes([30, 70, 255])*(W*H), W, H)
        with tempfile.TemporaryDirectory() as directory, ThreadPoolExecutor(1) as pool:
            root = Path(directory)
            temporary_identity(root)
            for event in ('motion', 'keyboard', 'ping'):
                cancel = event != 'ping'
                with self.subTest(event=event), socket.socket() as server:
                    server.bind(('127.0.0.1', 0))
                    server.listen(1)
                    server.settimeout(5)
                    capture = SimpleNamespace(frame=(expected, W, H), software_avc=True)
                    controls = SimpleNamespace(keyboard=Keyboard(), still_ack=0.)
                    deadline = time.monotonic()+90

                    def get(previous, timeout):
                        if capture.frame is None or time.monotonic() > deadline:
                            raise p.CaptureClosed('completed test')
                        if previous is capture.frame:
                            time.sleep(timeout)
                        return capture.frame

                    def receive():
                        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
                        ctx.load_cert_chain(root/'host.crt', root/'host.key')
                        ctx.set_alpn_protocols(['t113-screen/11'])
                        with server.accept()[0] as conn, ctx.wrap_socket(conn, server_side=True) as s:
                            s.settimeout(30)
                            s.sendall(b'T113SCREEN/11 2048 1536 usb 3 30 180 24\n')
                            assembled, kinds = bytearray(), []
                            for seq in range(1, 90):
                                tag, number, length, count, kind = struct.unpack('>4sIIHH', p.exact(s, 16))
                                self.assertEqual((tag, number), (b'TDS1', seq))
                                payload = p.exact(s, length)
                                kinds.append(kind)
                                if kind == 18:
                                    # A real receiver acknowledges before the test performs
                                    # an expensive independent 2K decode. Signal completion
                                    # now so a slow CPU cannot queue an extra frame on a
                                    # connection that is about to be closed.
                                    s.sendall(struct.pack('>4sIIIHH', b'VH01', seq, seq, 1, 180, 0))
                                    if assembled:
                                        capture.frame = None
                                        # An independent decoder must be able to start here.
                                        decoded, = av.CodecContext.create('h264', 'r').decode(av.Packet(payload))
                                        image = decoded.reformat(format='bgr24', src_colorspace='ITU709').to_ndarray()
                                        if event == 'keyboard':
                                            # Received 180-degree video is preflipped. The panel
                                            # keyboard must be present on the first resumed frame.
                                            self.assertGreater(image[:H//4].mean(), 30)
                                            self.assertLess(image[-H//4:, :W//2].mean(), 10)
                                        else:
                                            self.assertGreater(image[0, 0, 2], 220)
                                        return kinds
                                    continue
                                if kind == 160:
                                    x, y, w, h, n = struct.unpack_from('>HHHHI', payload)
                                    self.assertEqual((count, x, y*W*3, w, n), (1, 0, len(assembled), W, length-12))
                                    assembled.extend(text.block.decompress(payload[12:], uncompressed_size=w*h*3))
                                    if cancel and len(assembled) == len(expected):
                                        if event == 'keyboard':
                                            controls.keyboard.show(True)
                                        else:
                                            capture.frame = changed
                                elif kind in (33, 2):
                                    self.assertFalse(cancel)
                                    self.assertEqual((count, length), (0, 0))
                                    self.assertEqual(assembled, expected)  # never preflip RGB rows
                                    if kind == 2:
                                        self.assertGreater(controls.still_ack, 0)
                                        capture.frame = changed
                                else:
                                    self.fail('unexpected packet type: '+str(kind))
                                s.sendall(struct.pack('>4sI', b'OK01', seq))
                            self.fail('did not resume video')

                    capture.get = get
                    worker = pool.submit(receive)
                    target = SimpleNamespace(endpoint=server.getsockname)
                    ack = Mock()
                    with p.connect(root, {'transport': 'usb'}, target, False, False) as sock:
                        sound = SimpleNamespace(enabled=False, start=lambda: None)
                        with self.assertRaises(p.CaptureClosed):
                            p._stream(sock, 'usb', {'fps': 30, 'profile': 'original', 'codec': 'auto'}, capture, sound, ack, controls)
                    kinds = worker.result(30)
                    self.assertEqual(controls.still_ack > 0., not cancel)
                    self.assertEqual(kinds[-2:] if cancel else kinds[-3:], [160, 18] if cancel else [33, 2, 18])
                    displayed = [call.args[0][1] for call in ack.transfer_complete.call_args_list]
                    self.assertEqual(displayed.count(b'PREP'), kinds.count(160))
                    self.assertEqual(displayed.count(b'RGB1'), 0 if cancel else 1)


class EncoderTests(unittest.TestCase):
    def test_candidates_need_a_real_device_and_available_encoder(self):
        available = {'hevc_videotoolbox', 'h264_videotoolbox', 'hevc_nvenc', 'h264_nvenc', 'h264_qsv'}
        with patch.object(av, 'codecs_available', available), patch.object(p.sys, 'platform', 'darwin'):
            self.assertEqual(p.hardware_encoders(True), ['hevc_videotoolbox'])
            self.assertEqual(p.hardware_encoders(False), ['h264_videotoolbox'])
        with patch.object(av, 'codecs_available', available), patch.object(p.sys, 'platform', 'linux'), \
                patch.object(Path, 'glob', return_value=['renderD128']), patch.object(p.os, 'access') as access:
            access.return_value = False
            self.assertEqual(p.hardware_encoders(False), [])
            access.return_value = True
            self.assertEqual(p.hardware_encoders(True), ['hevc_nvenc'])
            self.assertEqual(p.hardware_encoders(False), ['h264_nvenc', 'h264_qsv'])
            available.clear()
            self.assertFalse(p.hardware_encoders(False))

    def test_failed_or_buffered_hardware_resumes_from_decodable_software_idr(self):
        sample = (bytes([243, 21, 5])*(1024*768), 1024, 768)
        with patch.object(p, 'hardware_encoders', return_value=['not_an_encoder']):
            encoder = p.Encoder(2, 30, False, False, False)
            self.assertFalse(encoder.hardware)
            with self.assertRaises(ValueError):
                p.Encoder(2, 30, True, False, False)  # require a fresh AVC negotiation
        for bad in ([], [av.Packet(b'not-annex-b')]):
            encoder.codec = Mock(pix_fmt='nv12')
            encoder.codec.encode.return_value = bad
            encoder.hardware = True
            result = encoder.encode(sample, False, False)
            self.assertFalse(encoder.hardware)
            picture, = av.CodecContext.create('h264', 'r').decode(av.Packet(result))
            self.assertGreater(picture.reformat(format='bgr24', src_colorspace='ITU709').to_ndarray()[0, 0, 0], 225)

    def test_asynchronous_hardware_does_not_replay_stale_picture_after_rotation(self):
        class Packet(bytes):
            def __new__(cls, pts, key):
                item = super().__new__(cls, b'\0\0\1X'+bytes([pts]))
                item.pts, item.is_keyframe = pts, key
                return item

        encoder = p.Encoder(2, 30, False, False, False, software=True)
        encoder.hardware = True
        encoder.codec = Mock(pix_fmt='yuv420p')
        encoder.codec.encode.side_effect = [[], [Packet(0, True)], [Packet(1, False)], [Packet(2, True)]]
        sample = bytes(1024*768*3//2), 1024, 768
        self.assertEqual(encoder.encode(sample, False, True)[-1], 0)
        self.assertEqual(encoder.encode(sample, True, True)[-1], 2)
        self.assertTrue(encoder.hardware)
