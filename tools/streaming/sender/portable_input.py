"""Explicitly enabled panel gestures. The native helper alone can post input.

Touch coordinates have already been unrotated by the receiver. The keyboard
is composited into the video, so it never takes focus or appears on the host.
"""
import socket
import ssl
import struct
import threading
import time

from .paired_control import PeerClosedDuringNegotiation, paired_control


# Five by seven pixel labels. No platform fonts, font caches or GUI frameworks
# are needed in the frozen sender. Text is rendered only on layout changes.
_GLYPHS = dict(zip('ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.,-/', (
    '0e11111f111111', '1e11111e11111e', '0f10101010100f', '1e11111111111e',
    '1f10101e10101f', '1f10101e101010', '0f10101711110f', '1111111f111111',
    '0e04040404040e', '0702020212120c', '11121418141211', '1010101010101f',
    '111b1515111111', '11191513111111', '0e11111111110e', '1e11111e101010',
    '0e11111115120d', '1e11111e141211', '0f10100e01011e', '1f040404040404',
    '1111111111110e', '11111111110a04', '1111111515150a', '11110a040a1111',
    '11110a04040404', '1f01020408101f', '0e11131519110e', '040c040404040e',
    '0e11010204081f', '1e01010e01011e', '02060a121f0202', '1f10101e01011e',
    '0e10101e11110e', '1f010204080808', '0e11110e11110e', '0e11110f01010e',
    '00000000000606', '00000000060604', '0000001f000000', '01010204081010',
)))
_ROWS = ('1234567890', 'QWERTYUIOP', 'ASDFGHJKL-',
         ('SHIFT', 'Z', 'X', 'C', 'V', 'B', 'N', 'M', '.', 'DEL'),
         ('ESC', 'TAB', '/', ',', 'LEFT', 'SPACE', 'RIGHT', 'ENTER', 'HIDE'))
_KEYBOARD_TOP = 0.58


def key_at(x, y):
    if y / 65535 < _KEYBOARD_TOP:
        return None
    row = _ROWS[min(len(_ROWS)-1, int((y/65535-_KEYBOARD_TOP)*len(_ROWS)/(1-_KEYBOARD_TOP)))]
    return row[x*len(row)//65536]


def _render(width, height, shift):
    import numpy as np
    board = np.full((height, width), 29, dtype=np.uint8)
    row_height = height/len(_ROWS)
    for i, row in enumerate(_ROWS):
        y1, y2 = round(row_height*i)+3, round(row_height*(i+1))-3
        for j, key in enumerate(row):
            x1, x2 = round(width*j/len(row))+4, round(width*(j+1)/len(row))-4
            selected = key == 'SHIFT' and shift
            board[y1:y2, x1:x2] = 196 if selected else (59 if len(key) == 1 else 79)
            # Match the visual proportions on the 4:3 panel, including profile 0.
            sy = min((y2-y1)//12, (x2-x1-8)//(6*len(key)))
            sx = max(1, min(round(sy*width/(height/(1-_KEYBOARD_TOP)*4/3)), (x2-x1-6)//(6*len(key))))
            x = (x1+x2-(6*len(key)-1)*sx)//2
            y = (y1+y2-7*sy)//2
            for char in key:
                bits = np.frombuffer(bytes.fromhex(_GLYPHS[char]), np.uint8)[:, None]
                mask = (bits & (1 << np.arange(4, -1, -1))) != 0
                board[y:y+7*sy, x:x+5*sx][mask.repeat(sy, 0).repeat(sx, 1)] = 22 if selected else 229
                x += 6*sx
    return board


class Keyboard:
    def __init__(self):
        self.revision = 0
        self.open = self.shift = False
        self.cache = None

    def show(self, visible, shift=False):
        if (visible, shift) != (self.open, self.shift):
            self.open, self.shift = visible, shift
            self.revision += 1

    def compose(self, frame, flipped):
        if not self.open:
            return frame
        import av
        import numpy as np
        width, height = frame.width, frame.height
        rows = round(height*(1-_KEYBOARD_TOP)) & ~1
        cache_key = (width, rows, self.shift)
        if self.cache is None or self.cache[0] != cache_key:
            self.cache = cache_key, _render(*cache_key)
        # The Linux I420 source may alias the last static frame. Copy only while
        # the keyboard is open, and never write back to the captured desktop.
        pixels = frame.to_ndarray().copy().reshape(-1)
        y, chroma = width*height, width*height//4
        start = 0 if flipped else width*(height-rows)
        pixels[start:start+width*rows] = (self.cache[1][::-1, ::-1] if flipped else self.cache[1]).ravel()
        for base in (y, y+chroma):
            pixels[base+start//4:base+(start+width*rows)//4] = 128
        return av.VideoFrame.from_numpy_buffer(pixels.reshape(height*3//2, width), format='yuv420p')


def project(x, y, geometry):
    """Remove sender letterbox, without mapping black bars to desktop edges."""
    w, h = geometry
    vw, vh = min(1, 3*w/(4*h)), min(1, 4*h/(3*w))
    u, v = (x/65535-.5)/vw+.5, (y/65535-.5)/vh+.5
    return (round(u*65535), round(v*65535)) if 0 <= u <= 1 and 0 <= v <= 1 else None


class Gestures:
    def __init__(self, send, geometry, keyboard):
        self.send, self.geometry, self.keyboard = send, geometry, keyboard
        self.mode = None

    def reset(self):
        if self.mode == 'drag':
            self.send('reset')
        self.mode = None

    def _key(self, key):
        if key == 'HIDE':
            self.keyboard.show(False)
        elif key == 'SHIFT':
            self.keyboard.show(True, not self.keyboard.shift)
        else:
            if len(key) == 1 and not self.keyboard.shift:
                key = key.lower()
            self.send('key', key)
            self.keyboard.show(True)

    def event(self, phase, x, y, points):
        if phase == 4 or len(points) > 2:
            self.reset()
            return
        if phase == 1:
            self.reset()
            self.primary, x, y = points[0] if points else (0, x, y)
            self.start = x, y
            self.first = project(x, y, self.geometry)
            self.key = key_at(x, y) if self.keyboard.open else None
            if self.key:
                self.mode = 'key'
            elif x >= 64224 and 19660 <= y <= 45875:
                self.mode = 'edge'
            elif self.first:
                self.mode = 'tap'
        if self.mode is None:
            return  # Never start an interaction partway through a contact.
        if self.mode in ('scroll', 'right') or len(points) == 2:
            if self.mode not in ('scroll', 'right'):
                if self.mode != 'tap':
                    self.reset()
                    return
                self.mode = 'right'
                self.scroll_at = (points[0][2]+points[1][2])//2
                self.fingers = {p[0] for p in points}
            if phase == 3:
                if self.mode == 'right':
                    self.send('right', *self.first)
                self.reset()
            elif len(points) == 2:
                if (self.fingers != {p[0] for p in points} or
                        any(not project(u, v, self.geometry) or (self.keyboard.open and key_at(u, v))
                            for _, u, v in points)):
                    self.reset()
                    return
                here = (points[0][2]+points[1][2])//2
                steps = int((self.scroll_at-here)/1800)
                if steps:
                    self.mode = 'scroll'
                    self.send('wheel', *self.first, max(-5, min(5, steps)))
                    self.scroll_at = here
            return
        if points:
            finger, x, y = points[0]
            if finger != self.primary:
                self.reset()
                return
        dx, dy = x-self.start[0], y-self.start[1]
        if self.mode == 'edge':
            if dx < -4200 and abs(dy) < 6000:
                self.keyboard.show(not self.keyboard.open)
                self.reset()
                return
            if phase == 3 or abs(dy) >= 6000:
                self.mode = 'tap' if self.first else None
            else:
                return
        if self.mode == 'key':
            if phase == 3:
                if self.key == key_at(x, y):
                    self._key(self.key)
                self.reset()
            return
        point = project(x, y, self.geometry)
        if not point or (self.keyboard.open and key_at(x, y)):
            self.reset()
            return
        if self.mode == 'tap' and (max(abs(dx), abs(dy)) >= 650 or phase == 3):
            self.send('down', *self.first)
            self.mode = 'drag'
        if self.mode == 'drag':
            if phase == 3:
                self.send('up', *point)
                self.mode = None
            else:
                self.send('move', *point)


class Packets:
    """Framing matches receiver/touch.inc. Split/coalesced TLS reads are normal."""
    def __init__(self):
        self.pending = bytearray()
        self.sequence = None

    def feed(self, data):
        buf = self.pending
        buf.extend(data)
        while len(buf) >= 16:
            magic, phase, count, number, x, y = struct.unpack_from('>4sBBHII', buf)
            legacy = magic == b'TCH1' and count == 0 and phase <= 4
            snapshot = magic == b'TCH2' and phase in (1, 2) and 0 < count <= 10
            if not (legacy or snapshot) or max(x, y) > 65535:
                raise ConnectionError('Invalid touch packet')
            if self.sequence is not None and number != (self.sequence+1) % 65536:
                raise ConnectionError('Interrupted touch sequence')
            length = 16 + count*6
            if len(buf) < length:
                break
            points = list(struct.iter_unpack('>HHH', buf[16:length]))
            if len({p[0] for p in points}) != count:
                raise ConnectionError('Duplicate contact ID')
            self.sequence = number
            del buf[:length]
            yield phase, x, y, points


class PortableInput:
    """One worker per authenticated video connection, never across a reconnect."""
    def __init__(self, credentials, endpoint, capture, ack):
        self.credentials, self.endpoint = credentials, endpoint
        self.capture, self.ack = capture, ack
        self.socket = None
        self.keyboard = Keyboard()
        self.stop = threading.Event()
        self.epoch = 0
        # Only a fully committed static desktop may renew input via PING.
        self.still_ack = 0.
        self.worker = threading.Thread(target=self._run, name='panel-input', daemon=True)

    def __enter__(self):
        self.ack.input_state = 'connecting'
        self.worker.start()
        return self

    def __exit__(self, *_):
        self.stop.set()
        sock = self.socket
        if sock:
            try:
                sock.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
        self.worker.join(2.5)
        self.ack.input_state = 'disabled'

    def _current(self):
        return (not self.stop.is_set() and not self.capture.closed and self.capture.input_allowed
                and self.capture.geometry
                and self.ack.state == 'receiving' and self.ack.last_frame is not None
                and time.monotonic()-max(self.ack.last_frame, self.still_ack) <= 2.)

    def _open(self):
        try:
            return paired_control(self.credentials, self.endpoint, b'TCH2\0', b'TAK2', .08, self)
        except PeerClosedDuringNegotiation:
            if not self._current():
                raise
            return paired_control(self.credentials, self.endpoint, b'TCH1\0', b'TACK', .08, self)

    def _receive(self, channel):
        packets = Packets()
        gestures = Gestures(self.capture.send_input, self.capture.geometry, self.keyboard)
        last, epoch = time.monotonic(), self.epoch
        while self._current():
            if time.monotonic()-last > 2:
                raise TimeoutError('Missing touch heartbeat')
            if epoch != self.epoch:
                gestures.reset()
                epoch = self.epoch
            try:
                data = channel.recv(4096)
            except socket.timeout:
                continue
            if not data:
                raise ConnectionError('Touch channel closed')
            for phase, x, y, points in packets.feed(data):
                last = time.monotonic()
                if not self._current() or epoch != self.epoch:
                    return
                if phase:
                    gestures.event(phase, x, y, points)

    def _run(self):
        while not self.stop.wait(.08):
            if not self.capture.input_allowed:
                self.ack.input_state = 'unavailable'
                return
            if not self._current():
                continue
            try:
                with self._open() as channel:
                    if self._current():
                        self.ack.input_state = 'active'
                        self._receive(channel)
            except ssl.SSLError:
                return  # Never retry identity failures on this video connection.
            except (OSError, ValueError):
                pass
            finally:
                self.socket = None
                self.keyboard.show(False)
                if not self.stop.is_set():
                    self.ack.input_state = 'unavailable'
                self.capture.send_input('reset')
            if self.stop.wait(1.):
                return
