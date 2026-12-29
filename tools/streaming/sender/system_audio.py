"""Opt-in playback loopback. No microphone fallback and no independent listener."""
from collections import deque
import os
from pathlib import Path
import struct
import subprocess
import sys
import threading
import time

# 20 ms signed 16-bit little-endian stereo, interleaved. A single TLS owner
# multiplexes audio between complete picture packets, including on static pages.
BLOCK = 960 * 4
HEADER = struct.pack('>4sIIHH', b'PCM1', 0, BLOCK, 48000, 2)
AUDIO_PROTOCOLS = {'t113-screen/15': 13, 't113-screen/14': 11}


def protocols(video, enabled):
    result = []
    for name in video:
        if enabled and name in ('t113-screen/13', 't113-screen/11'):
            result.append('t113-screen/15' if name.endswith('13') else 't113-screen/14')
        result.append(name)
    return result


def _pulse(consume, stop):
    # PulseAudio and PipeWire's Pulse compatibility service both expose a
    # monitor of the default output. Never allow the default microphone.
    import select
    path = next((p for p in ('/usr/bin/parec', '/bin/parec') if Path(p).is_file()), None)
    if not path:
        raise OSError('parec unavailable')
    proc = subprocess.Popen([path, '--raw', '--device=@DEFAULT_MONITOR@', '--format=s16le',
                             '--channels=2', '--rate=48000', '--latency-msec=30'],
                            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        while not stop.is_set():
            if select.select([proc.stdout], [], [], .1)[0]:
                sample = os.read(proc.stdout.fileno(), BLOCK)
                if not sample:
                    raise OSError('Playback monitor closed')
                consume(sample)
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=.5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        proc.stdout.close()


class Loopback:
    def __init__(self, enabled, channel):
        self.enabled = enabled and channel.selected_alpn_protocol() in AUDIO_PROTOCOLS
        self.state = 'starting' if self.enabled else 'unsupported' if enabled else 'off'
        self._chunks = deque(maxlen=3)
        self._tail = bytearray()
        self._stop = threading.Event()
        self._thread = None
        self.sent = 0
        self.dropped = 0
        self._last_input = None
        self._failed = False

    def status(self):
        if self._failed:
            return 'unavailable'
        if self.enabled and self._last_input is not None and time.monotonic()-self._last_input > 1:
            return 'starting'
        return self.state

    def feed(self, data):
        if not self.enabled or self._stop.is_set():
            return
        now = time.monotonic()
        # Treat a playback pause as a discontinuity. A partial old block must
        # never be heard when playback resumes or the output device changes.
        if self._last_input is not None and now-self._last_input > .1:
            self._tail.clear()
        self._last_input = now
        self._tail.extend(data)
        while len(self._tail) >= BLOCK:
            if len(self._chunks) == self._chunks.maxlen:
                self.dropped += 1
            self._chunks.append((time.monotonic(), HEADER + self._tail[:BLOCK]))
            del self._tail[:BLOCK]

    def flush(self, channel):
        # Called by the TLS owner, never from the audio callback.
        for _ in range(3):
            try:
                at, data = self._chunks.popleft()
            except IndexError:
                break
            if time.monotonic() - at > .1:
                self.dropped += 1
                continue
            channel.sendall(data)
            self.sent += 1
            self.state = 'sending'

    def _run(self):
        try:
            _pulse(self.feed, self._stop)
        except Exception:
            if not self._stop.is_set():
                self._failed = True
                self.state = 'unavailable'

    def start(self):
        # macOS video and playback audio originate in one ScreenCaptureKit session.
        if self.enabled and sys.platform != 'darwin':
            self._thread = threading.Thread(name='system-playback', target=self._run, daemon=True)
            self._thread.start()

    def close(self):
        self._stop.set()
        if self._thread is not None:
            self._thread.join(1)
        self._chunks.clear()
        self._tail.clear()
