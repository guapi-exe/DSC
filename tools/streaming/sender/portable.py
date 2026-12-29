"""User-initiated sharing on macOS/Linux. No display capture in status probes."""
from collections import deque
from contextlib import closing, nullcontext
import hashlib
import json
import os
from pathlib import Path
import socket
import ssl
import struct
import subprocess
import sys
import threading
import time
import weakref

from . import portable_text as text
from .portable_input import PortableInput
from .system_audio import Loopback, protocols
from .transfer import FrameTransfer, VideoProgress, protocol_version

SIZES = ((1920, 1080), (1280, 960), (1024, 768), (2048, 1536))
HEADER = struct.Struct('>4sIII')


def _environment():
    # System helpers must not link against the frozen application's libraries.
    env = os.environ.copy()
    for key in ('LD_LIBRARY_PATH', 'DYLD_LIBRARY_PATH', 'PYTHONHOME', 'PYTHONPATH'):
        env.pop(key, None)
    if env.get('LD_LIBRARY_PATH_ORIG'):
        env['LD_LIBRARY_PATH'] = env.pop('LD_LIBRARY_PATH_ORIG')
    return env


def _helper(root):
    if sys.platform == 'darwin':
        return [str(root / 'DSC-capture')]
    return ['/usr/bin/python3', '-I', '-B', str(root / 'linux_capture.py')]


def self_test(root):
    import av
    if not all(Path(arg).is_file() for arg in _helper(root) if not arg.startswith('-')):
        raise RuntimeError('Capture helper not installed')
    av.Codec('libx264', 'w')
    sample = b'BGR'*64
    if text.block is None or text.block.decompress(text.block.compress(sample, store_size=False),
                                                   uncompressed_size=len(sample)) != sample:
        raise RuntimeError('Static text codec not installed')


def _display_id(key):
    return isinstance(key, str) and (key in ('primary', 'virtual') or
            (key.isascii() and key.isdigit() and len(key) <= 10 and 0 < int(key) <= 0xffffffff
             and str(int(key)) == key))


def valid_config(cfg):
    key = cfg.get('displayId', 'primary')
    mode = cfg.get('source')
    return (type(cfg.get('autoStart')) is bool and type(cfg.get('allowInput', False)) is bool
            and _display_id(key) and ((mode == 'mirror' and not cfg['autoStart'] and key != 'virtual')
                                      or (mode == 'extended' and key != 'primary')))


def source_error(display, cfg):
    if not valid_config(cfg):
        return '请选择镜像屏幕或独立扩展屏，自动连接仅供扩展屏使用。'
    if display['state'] != 'ready':
        return display['message']
    source = next((s for s in display['sources'] if s['id'] == cfg.get('displayId', 'primary')), None)
    if source is None:
        return '选定的显示器已断开，请重新选择。'
    if cfg['source'] == 'extended' and not source.get('extended'):
        return '所选屏幕不是独立扩展屏，请在系统显示设置中关闭镜像。'
    if cfg['autoStart'] and not source.get('autoStart'):
        return '无法自动确认此屏幕，请手动连接。'
    # Input is optional. The helper has the actual grant after the portal
    # chooser or OS permission check, and confirms it before the first frame.
    return None


def display_probe(root):
    result = dict(state='missing', installed=False, setupAvailable=False, sources=[],
                  extendedDesktop=False, input=False, rotation=True, inputMessage='',
                  message='请安装当前平台的屏幕采集组件。')
    try:
        # Linux may need to build the GStreamer plugin registry on first use.
        # Stay inside the desktop's bounded 24 s probe, including transport checks.
        limit = 10 if sys.platform.startswith('linux') else 5
        out = subprocess.run([*_helper(root), '--list'], env=_environment(), timeout=limit,
                             capture_output=True, stdin=subprocess.DEVNULL, check=True)
        info = json.loads(out.stdout[:16384])
        if not isinstance(info, dict):
            return result
        items = info.get('sources')
        if not isinstance(items, list) or not items or len(items) > 32:
            return result
        seen = set()
        for item in items:
            if not isinstance(item, dict) or not isinstance(item.get('label'), str):
                return result
            key = item.get('id')
            if (not _display_id(key) or key in seen or type(item.get('extended')) is not bool
                    or (key == 'primary' and item['extended']) or type(item.get('autoStart')) is not bool
                    or (item['autoStart'] and not item['extended']) or (key == 'virtual' and not item['extended'])):
                return result
            seen.add(key)
        result.update(state='ready', installed=True, sources=items, input=info.get('input') is True,
                      extendedDesktop=any(item['extended'] for item in items),
                      inputMessage=str(info.get('inputMessage', '')), message=str(info.get('message', '可开始共享。')))
    except subprocess.TimeoutExpired:
        result.update(state='timeout', installed=True,
                      message='检测显示器超时。请稍后点击「重新检测」。')
    except (OSError, ValueError, subprocess.SubprocessError):
        if sys.platform.startswith('linux'):
            result['message'] = '需要图形桌面、Python GObject、GStreamer 和适用的屏幕共享插件。'
    return result


class USB:
    def __init__(self, adb, serial, remote_port=49351):
        if remote_port not in (49351, 49352):
            raise ValueError('Unsupported USB endpoint')
        self.remote_port = remote_port
        self.adb, self.serial, self.port = adb, serial, None

    def endpoint(self):
        from device_link import adb_command
        if self.port is None:
            port = adb_command(self.adb, '-s', self.serial, 'forward', 'tcp:0', f'tcp:{self.remote_port}')
            self.port = int(port)
        return '127.0.0.1', self.port

    def close(self):
        from device_link import adb_command
        if self.port is None:
            return
        try:
            listing = adb_command(self.adb, 'forward', '--list')
            check = [self.serial, f'tcp:{self.port}', f'tcp:{self.remote_port}']
            if any(row.split() == check for row in listing.splitlines()):
                adb_command(self.adb, '-s', self.serial, 'forward', '--remove', check[1])
        except Exception:
            pass  # supervisor also owns the forward in the validated lease journal
        self.port = None


def exact(sock, size):
    buf = bytearray()
    while len(buf) < size:
        part = sock.recv(size - len(buf))
        if not part:
            raise ConnectionError('Display closed')
        buf.extend(part)
    return bytes(buf)


def connect(root, resolved, usb, audio, hevc):
    lane = resolved['transport']
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.minimum_version = ssl.TLSVersion.TLSv1_2
    ctx.set_alpn_protocols(protocols((['t113-screen/13'] if hevc else []) + ['t113-screen/11'], audio))
    ctx.load_verify_locations(cafile=str(root/'ca.pem'))
    ctx.load_cert_chain(str(root/'host.crt'), str(root/'host.key'))
    endpoint = usb.endpoint() if lane == 'usb' else (resolved['address'], 49350)
    with socket.create_connection(endpoint, 3) as raw:
        raw.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        s = ctx.wrap_socket(raw, server_hostname='t113-side-screen')
    try:
        if hashlib.sha256(s.getpeercert(binary_form=True)).hexdigest() not in (root/'server.sha256').read_text().split():
            raise ssl.SSLError('Display identity changed')
        if protocol_version(s) not in (11, 13):
            raise ConnectionError('Unsupported display')
        wire = s.selected_alpn_protocol().split('/')[-1]
        line = b''
        while len(line) < 80 and not line.endswith(b'\n'):
            line += exact(s, 1)
        fields = line.split()
        if (not line.endswith(b'\n') or len(fields) != 8 or
                fields[:4] != [f'T113SCREEN/{wire}'.encode(), b'2048', b'1536', lane.encode()] or
                fields[4] not in (b'0', b'1', b'2', b'3') or fields[5] not in (b'30', b'45', b'60') or
                fields[6] not in (b'0', b'90', b'180', b'270') or fields[7] not in (b'16', b'24')):
            raise ConnectionError('Invalid receiver capabilities')
        s.panel_profile, s.frame_cap, s.panel_degrees = map(int, fields[4:7])
        s.full_colour = fields[7] == b'24'
        s.settimeout(4)
        return s
    except BaseException:
        s.close()
        raise


class CaptureClosed(RuntimeError):
    """User cancelled the chooser, revoked access, or disconnected the display."""


class Capture:
    """One system session. Read even while the encoder is blocked; keep one frame."""
    def __init__(self, root, cfg, with_audio, profile, full_colour=False):
        allow_input = cfg.get('allowInput', False)
        command = [*_helper(root), cfg.get('displayId', 'primary'), str(cfg['fps']),
                   '1' if with_audio else '0', str(profile), cfg['source'],
                   '1' if allow_input else '0', '1' if cfg['autoStart'] else '0']
        if sys.platform == 'linux' and profile == 3 and full_colour:
            command.append('bgr24')
        self.geometry = None
        self.input_requested = allow_input
        self.input_allowed = False
        self.no_source = ('未能启用独立扩展屏，请检查系统显示设置，或手动选择要镜像的屏幕。'
                          if cfg['source'] == 'extended' else '屏幕共享已取消或未获授权，请重新选择屏幕。')
        self.process = subprocess.Popen(command, stdout=subprocess.PIPE,
                                        stdin=subprocess.PIPE if allow_input else subprocess.DEVNULL,
                                        stderr=subprocess.DEVNULL, env=_environment(), bufsize=256*1024)
        if self.process.stdin:
            os.set_blocking(self.process.stdin.fileno(), False)
        self.frame = None
        self.sound = None
        self.closed = False
        self.wake = threading.Condition()
        self.thread = threading.Thread(target=self._reader, name='display-samples', daemon=True)
        self.thread.start()

    def send_input(self, *parts):
        # Only short, atomic, non-blocking writes. EOF cancels any held button
        # in the native helper, including when its command pipe fills up.
        pipe = self.process.stdin
        if not self.input_allowed or self.closed or not pipe or pipe.closed:
            return
        command = (' '.join(map(str, parts))+'\n').encode('ascii')
        try:
            if os.write(pipe.fileno(), command) == len(command):
                return
        except (OSError, ValueError):
            pass
        self.input_allowed = False
        pipe.close()

    def _reader(self):
        stream = self.process.stdout
        try:
            while True:
                magic, length, w, h = HEADER.unpack(stream.read(HEADER.size))
                if magic == b'INPT' and not length and not h and w in (0, 1):
                    # A denial or revocation cannot be reversed in this session.
                    self.input_allowed = bool(w and self.input_requested and self.geometry is None)
                    self.input_requested = False
                elif magic == b'GEOM' and not length and 0 < w <= 65535 and 0 < h <= 65535:
                    if self.geometry is not None and self.geometry != (w, h):
                        return
                    self.geometry = w, h
                elif ((magic == b'BGRA' and 0 < w <= 4096 and 0 < h <= 4096 and 0 < length == w*h*4 <= 2048*2048*4)
                        or (magic == b'BGR3' and (w,h) == SIZES[3] and length == w*h*3)
                        or (magic == b'I420' and (w,h) in SIZES and length == w*h*3//2)):
                    data = stream.read(length)
                    if len(data) != length:
                        return
                    with self.wake:
                        self.frame = (data, w, h)
                        self.wake.notify()
                elif magic == b'PCM1' and w == 48000 and h == 2 and 0 < length <= 65536 and length % 4 == 0:
                    data = stream.read(length)
                    if len(data) != length:
                        return
                    sound = self.sound
                    if sound is not None:
                        sound.feed(data)
                else:
                    return
        except (OSError, ValueError, struct.error):
            pass
        finally:
            with self.wake:
                self.closed = True
                self.wake.notify_all()

    def get(self, previous, timeout):
        with self.wake:
            self.wake.wait_for(lambda: self.closed or self.frame is not previous, timeout)
            if self.closed:
                raise CaptureClosed('屏幕共享已结束或显示布局已改变，请重新选择屏幕。'
                                    if self.frame is not None else self.no_source)
            return self.frame

    def close(self):
        self.sound = None
        if self.process.stdin:
            try:
                self.process.stdin.close()
            except BrokenPipeError:
                pass  # The OS may have already closed the shared display.
        self.process.terminate()
        try:
            self.process.wait(timeout=4)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.thread.join(1)
        self.process.stdout.close()
        self.frame = None


def frame_for_panel(sample, size, flipped):
    """Letterbox *before* non-square 1080p sampling. Always retain the full desktop."""
    import av
    import numpy as np
    data, w, h = sample
    target_w, target_h = size
    if (w, h) in SIZES and len(data) == w*h*3//2:
        # The portal helper has already letterboxed for this physical panel.
        # Rotate the three planes separately; reversing a flat I420 frame would
        # swap the luma and chroma channels and corrupt the picture.
        planes = np.frombuffer(data, dtype=np.uint8)
        if flipped:
            y = w*h
            split = y+y//4
            planes = np.concatenate((planes[y-1::-1], planes[split-1:y-1:-1], planes[:split-1:-1]))
        array = planes.reshape(h*3//2, w)
        frame = av.VideoFrame.from_numpy_buffer(array, format='yuv420p')
        return frame if (w,h)==size else frame.reformat(width=target_w, height=target_h, format='yuv420p')
    visible_w, visible_h, x, y = text.panel_fit(w, h, size)
    channels = 3 if len(data) == w*h*3 else 4
    pixels = np.frombuffer(data, dtype=np.uint8).reshape(h, w, channels)
    frame = av.VideoFrame.from_numpy_buffer(pixels[::-1, ::-1].copy() if flipped else pixels,
                                           format='bgr24' if channels == 3 else 'bgra')
    # The panel decodes video with BT.709. Match that matrix when converting
    # BGR/BGRA; the portal's I420 planes above are already in video space.
    inner = frame.reformat(width=visible_w, height=visible_h, format='yuv420p', dst_colorspace='ITU709')
    if (visible_w, visible_h) == size:
        return inner
    output = av.VideoFrame(target_w, target_h, 'yuv420p')
    for index, (src, dest) in enumerate(zip(inner.planes, output.planes)):
        dx, dy = (x//2,y//2) if index else (x,y)
        plane = np.frombuffer(dest, dtype=np.uint8).reshape(dest.height, dest.line_size)
        plane.fill(128 if index else 16)
        plane[dy:dy+src.height, dx:dx+src.width] = np.frombuffer(src, dtype=np.uint8).reshape(src.height, src.line_size)[:, :src.width]
    return output


def hardware_encoders(hevc):
    # Installed codecs are candidates only. A driver may be missing or busy,
    # or reject this profile. Never probe an encoder from display enumeration.
    import av
    kind = 'hevc' if hevc else 'h264'
    names = []
    if sys.platform == 'darwin':
        names.append(kind+'_videotoolbox')
    elif sys.platform == 'linux':
        if os.access('/dev/nvidiactl', os.R_OK | os.W_OK):
            names.append(kind+'_nvenc')
        if not hevc and any(os.access(node, os.R_OK | os.W_OK) for node in Path('/dev/dri').glob('renderD*')):
            names.append('h264_qsv')
    return [name for name in names if name in av.codecs_available]


class Encoder:
    def __init__(self, profile, fps, hevc, ultra, wireless, software=False):
        import av
        self.size = SIZES[profile]
        self.hevc, self.fps = hevc, fps
        self.ultra = ultra and profile == 3
        self.bitrate = (36 if self.ultra else (16, 10, 6, 23)[profile])*1_000_000
        if wireless:
            self.bitrate = self.bitrate * 4//5
        self.index = 0
        if not software:
            for name in hardware_encoders(hevc):
                try:
                    self._open(name)
                    return
                except (ValueError, av.error.FFmpegError):
                    pass
        if hevc:
            raise ValueError('No hardware HEVC encoder for this profile')
        self._open('libx264')

    def _open(self, name):
        import av
        from fractions import Fraction
        c = av.CodecContext.create(name, 'w')
        c.width, c.height = self.size
        c.pix_fmt = 'nv12' if name == 'h264_qsv' else 'yuv420p'
        c.time_base, c.framerate = Fraction(1,self.fps), Fraction(self.fps,1)
        c.max_b_frames = 0
        c.bit_rate, c.gop_size = self.bitrate, self.fps
        if name.endswith('_videotoolbox'):
            label = 'VideoToolbox'
            c.options = {'realtime':'1', 'allow_sw':'0'}
        elif name.endswith('_nvenc'):
            label = 'NVENC'
            c.options = {'preset':'p4', 'tune':'ll', 'zerolatency':'1', 'delay':'0', 'rc-lookahead':'0',
                         'refs':'1', 'forced-idr':'1', 'profile':'main', 'rc':'vbr',
                         'maxrate':str(self.bitrate), 'bufsize':'4500k'}
        elif name == 'h264_qsv':
            label = 'Quick Sync'
            c.options = {'preset':'veryfast', 'async_depth':'1', 'forced_idr':'1', 'look_ahead':'0'}
        else:
            label = 'x264'
            c.options = {'preset':'ultrafast', 'tune':'zerolatency', 'profile':'main',
                         'x264-params':f'annexb=1:repeat-headers=1:scenecut=0:vbv-maxrate={self.bitrate//1000}:vbv-bufsize=4500'}
        c.open()
        self.codec, self.hardware = c, name != 'libx264'
        self.label = label + (' H.265' if self.hevc else ' H.264')

    def _encode(self, frame, key):
        import av
        if self.codec.pix_fmt == 'nv12':
            frame = frame.reformat(format='nv12')
        requested = self.index
        if key:
            frame.pict_type = av.video.frame.PictureType.I
        # VideoToolbox is asynchronous even without B frames. Prime a bounded
        # pipeline; a resume/rotation must not release a queued old picture.
        for _ in range(5):
            frame.pts = self.index
            self.index += 1
            packets = self.codec.encode(frame)
            if not packets:
                if self.hardware:
                    time.sleep(.004)  # let the async callback produce its first picture
                continue
            if len(packets) != 1:
                raise ValueError('Encoder returned multiple pictures')
            packet = packets[0]
            if key and packet.pts is not None and packet.pts < requested:
                continue  # old references will be superseded by the requested IDR
            if (key and not packet.is_keyframe or packet.pts is None or
                    not self.index-5 <= packet.pts < self.index):
                raise ValueError('Encoder delayed or missed a picture')
            payload = bytes(packet)
            break
        else:
            raise ValueError('Encoder did not produce a timely frame')
        if len(payload) > 1024*1024 or not payload.startswith((b'\0\0\1', b'\0\0\0\1')):
            raise ValueError('Not a supported access unit')
        return payload

    def encode(self, sample, flipped, key, keyboard=None):
        import av
        frame = frame_for_panel(sample, self.size, flipped)
        if keyboard is not None:
            frame = keyboard.compose(frame, flipped)
        try:
            payload = self._encode(frame, key)
        except (ValueError, av.error.FFmpegError):
            if self.hevc or not self.hardware:
                raise  # Codec changes need ALPN renegotiation, unlike an AVC IDR.
            self._open('libx264')
            payload = self._encode(frame, True)
        return payload


def can_refine(channel, cfg):
    return (text.block is not None and cfg.get('profile') == 'original' and cfg['codec'] in ('auto', 'ultra')
            and protocol_version(channel) in (11, 13) and channel.panel_profile == 3
            and channel.panel_degrees in (0, 180) and getattr(channel, 'full_colour', False))


def _stream(channel, lane, cfg, capture, sound, ack, controls=None):
    fps = min(channel.frame_cap, cfg['fps'])
    encoder = Encoder(channel.panel_profile, fps, protocol_version(channel) == 13,
                      cfg['codec'] == 'ultra', lane == 'wifi', getattr(capture, 'software_avc', False))
    generation = ack.connected(lane)
    ack.video_source = weakref.ref(encoder)
    ack.video_width, ack.video_height = encoder.size
    channel.system_audio = ack.system_audio = sound
    capture.sound = sound
    sound.start()
    seq, last_sample, last_sent = 1, None, 0.
    pending = deque()
    progress = VideoProgress()
    degrees, key, due = channel.panel_degrees, True, time.monotonic()
    keyboard = controls.keyboard if controls else None
    revision = 0
    refine = can_refine(channel, cfg)
    staging = None
    displayed = refined = attempted = False
    unchanged_since = cutoff = 0.
    # Buffer only already-encoded reference pictures. Never drop one between P frames.
    with FrameTransfer(channel, exact, None, 2, wireless=lane=='wifi') as tx:
        tx.wifi_bps = encoder.bitrate
        while seq < 0xffffffff:
            while pending and (len(pending) >= 2 or pending[0][1].done()):
                index, future, sent = pending.popleft()
                result = future.result(timeout=5)
                duration = 1000*(time.perf_counter()-sent)
                if result[1] == b'VERR':
                    if encoder.hevc:
                        raise ValueError('HEVC decode rejected')
                    capture.software_avc = True
                    raise ConnectionError('Decode rejected')
                ack.transfer_complete(result, index, generation, duration, False, 0)
                displayed = result[1] == b'VH01' and result[2] > 0
                action = progress.observe(result[2], time.monotonic())
                if action == 'reconnect':
                    raise ConnectionError('No display progress')
                next_degrees = future.timings.get('degrees', degrees)
                if degrees != next_degrees:
                    degrees, key = next_degrees, True
                    if controls:
                        controls.epoch += 1
                key |= action == 'keyframe'
            wait = due-time.monotonic()
            if wait > 0:
                time.sleep(wait)
            sample = capture.get(last_sample, 0. if staging is not None else .035)
            if cfg.get('allowInput') and not capture.input_allowed:
                ack.input_state = 'unavailable'
                if keyboard is not None:
                    keyboard, key = None, True
            if keyboard and revision != keyboard.revision:
                revision, key = keyboard.revision, True
            now = time.monotonic()
            if sample is None:
                continue
            same = sample is last_sample or (refine and sample == last_sample)
            if same:
                last_sample = sample  # wait for a newer surface even if contents matched
            if not same or key or (staging is not None and now >= cutoff):
                # A link that could not finish in time gets no repeated upload
                # of the same picture; wait for a new scene before trying again.
                unchanged_since, attempted = now, same and not key
                if staging is not None or refined:
                    # A fresh video key cancels hidden rows or replaces the RGB surface.
                    key, displayed, staging, refined = True, False, None, False
                    # Let the previous confirmation expire normally while the
                    # first keyframe is in flight, so a drag isn't interrupted.
            elif (refine and not attempted and not pending and displayed and seq > 5
                  and degrees in (0, 180) and not (keyboard and keyboard.open)
                  and now-unchanged_since >= .32 and seq < 0xffffffff-66):
                attempted = True
                rows = text.bands(sample, lane == 'wifi')
                if rows:
                    staging, cutoff = deque(rows), now+1.25
                    del rows
                    continue  # re-read the latest pixels before sending anything
            if staging is not None or refined:
                if refined and now-last_sent < .7:
                    continue
                # Keep at most one bounded strip ahead of a change. Recheck the
                # complete source, keyboard and revocation before every row and
                # once more before commit; receivers never display partial rows.
                body = staging.popleft() if staging else None
                packet = text.packet(seq, body, ping=refined)
                stamp = time.perf_counter()
                result = tx.submit(False, seq, rgb_packet=packet).result(timeout=5)
                if body is not None:
                    result = (result[0], b'PREP', *result[2:])
                else:
                    staging, refined = None, True
                    if controls:
                        controls.still_ack = time.monotonic()
                ack.transfer_complete(result, seq, generation, 1000*(time.perf_counter()-stamp), refined, 0)
                progress.reset()
                last_sent, seq = time.monotonic(), seq+1
                continue
            # Use a fresh access unit at idle, never replay a compressed delta.
            # A duplicate keepalive must not occupy the second in-flight slot.
            # Let the pending ACK drain so static RGB refinement can start.
            if same and not key and (pending or now-last_sent < (.7 if seq > 5 else .05)):
                continue
            due = max(due + 1/fps, now)
            flip = degrees == 180
            payload = encoder.encode(sample, flip, key, keyboard)
            last_sample, key = sample, False
            stamp = time.perf_counter()
            future = tx.submit(True, seq, payload, preflipped=flip,
                               interval_us=round(1e6/fps) if fps >= 30 else 0)
            # A software encode can last longer than the idle heartbeat.
            last_sent = time.monotonic()
            pending.append((seq, future, stamp))
            seq += 1


def run(cfg, resolved, root, resources, adb, ack, attach):
    import av
    import fcntl
    error = source_error(display_probe(resources), cfg)
    if error:
        raise CaptureClosed(error)
    ack.input_state = 'connecting' if cfg.get('allowInput') else 'disabled'
    lane = resolved['transport']
    capture = None
    hevc = bool(hardware_encoders(True))
    control = USB(adb, resolved['serial'], 49352)
    endpoint = control.endpoint if lane == 'usb' else lambda: (resolved['address'], 49352)
    with (root / 'sender.lock').open('a+b') as lock, closing(USB(adb, resolved['serial'])) as usb, closing(control):
        fcntl.flock(lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        attach()
        try:
            while True:
                try:
                    with connect(root, resolved, usb, cfg.get('transmitAudio'), hevc) as channel:
                        sound = Loopback(cfg.get('transmitAudio', False), channel)
                        if capture is None:
                            ack.message = ('正在连接已选扩展屏。' if cfg['autoStart'] else
                                           '如有系统提示，请允许共享所选屏幕。')
                            ack.write(force=True)
                            capture = Capture(resources, cfg, sound.enabled, channel.panel_profile,
                                              can_refine(channel, cfg))
                            if capture.get(None, 60) is None:
                                raise CaptureClosed(capture.no_source)
                            ack.last_response = time.monotonic()
                            ack.note('capture-open', 'ScreenCaptureKit' if sys.platform=='darwin' else
                                     'PipeWire' if os.environ.get('WAYLAND_DISPLAY') else 'X11')
                        try:
                            if cfg.get('allowInput') and not capture.input_allowed:
                                ack.input_state = 'unavailable'
                            inputs = (PortableInput(root, endpoint, capture, ack)
                                      if capture.input_allowed else nullcontext(None))
                            with inputs as controls:
                                _stream(channel, lane, cfg, capture, sound, ack, controls)
                        except (ValueError, av.error.FFmpegError) as exc:
                            if protocol_version(channel) != 13:
                                raise RuntimeError('AVC encoding failed') from exc
                            hevc = False  # Renegotiate a fresh AVC session on either platform.
                            raise ConnectionError('Retry in AVC') from exc
                        finally:
                            capture.sound = None
                            sound.close()
                except (ConnectionError, TimeoutError, OSError) as exc:
                    if isinstance(exc, ssl.SSLError) and not isinstance(exc, ssl.SSLEOFError):
                        raise
                    if capture is not None and capture.closed:
                        raise CaptureClosed('屏幕共享已结束，请重新选择屏幕。') from exc
                    if not ack.reconnect_allowed():
                        raise
                    ack.retry(exc)
                    usb.close()
                    control.close()
                    time.sleep(.25)
        finally:
            if capture is not None:
                capture.close()
