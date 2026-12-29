"""Single TLS owner with a bounded number of frames waiting for a display acknowledgement."""
from collections import deque
from .system_audio import AUDIO_PROTOCOLS
from concurrent.futures import Future
from queue import Empty, Queue
import select
import socket
import struct
import threading
import time


_VERSIONS = {f't113-screen/{n}': n for n in range(2, 14)}


_VERSIONS.update(AUDIO_PROTOCOLS)


def protocol_version(channel):
    return _VERSIONS.get(getattr(channel, 'selected_alpn_protocol', lambda: None)(), 1)


class VideoProgress:
    """Repeated display IDs while *submitting video*, never a static desktop.

    PING and still-image traffic break the sampling interval. A slow decoder
    can repeat an ID briefly; allow a keyframe before requesting a new session.
    """
    def __init__(self):
        self.reset()

    def reset(self):
        self.shown = self.since = self.previous = None
        self.repeats = 0
        self.recovering = False

    def observe(self, shown, now):
        if shown != self.shown or self.previous is None or now - self.previous > .65:
            self.reset()
            self.shown = shown
            self.previous = self.since = now
            return 'new'
        self.previous = now
        self.repeats += 1
        if self.repeats >= 4 and now - self.since >= .4:
            if not self.recovering:
                self.recovering = True
                return 'keyframe'
            if now - self.since >= 1.8:
                return 'reconnect'
        return 'repeat'


def wifi_burst(bps):
    # ~0.9 ms of the paced stream; cap each TLS write below one record.
    return 1452 * min(10, max(3, round(bps * .2 * .0009 / 1452)))


class FrameTransfer:
    def __init__(self, channel, receive, native, depth, *, wireless=False):
        self.wireless = wireless
        self.native_wifi = wireless and protocol_version(channel) >= 9 and getattr(channel,'panel_profile',None) == 3
        self.wifi_bps = 14_000_000
        self.next_write = 0.
        self.playout = protocol_version(channel) >= 6
        self.channel = channel
        self.audio = getattr(channel, "system_audio", None)
        self.receive = receive
        self.native = native
        self.depth = depth
        self.inbox = Queue()
        self.wake, self.notify = socket.socketpair()
        self.wake.setblocking(False)
        self.error = None
        self.lock = threading.Lock()
        self.thread = threading.Thread(target=self._run, name="panel-transfer", daemon=True)
        self.thread.start()

    def submit(self, video, seq, *args, earliest=0., interval_us=0, preflipped=False, rgb_strip=None, rgb_packet=None):
        if rgb_strip is not None or rgb_packet is not None:
            if protocol_version(self.channel)<(11 if self.wireless else 10):
                raise ValueError('RGB requires USB protocol 10 or Wi-Fi protocol 11')
            if video!=(rgb_strip is not None) or video==(rgb_packet is not None):
                raise ValueError('Invalid RGB transfer')
        future = Future()
        future.rgb_packet = rgb_packet
        future.timings={'enqueued': time.perf_counter(), 'earliest': earliest, 'interval_us': interval_us, 'preflipped': preflipped}
        future.rgb_strip = rgb_strip
        if video and isinstance(args[0], Future):
            # The TLS owner must still service earlier ACKs while NVENC runs.
            # The job is queued in capture order, never in callback order.
            def encoded(job):
                future.timings['enqueued'] = time.perf_counter()
                future.timings['encoded'] = True
                try:
                    self.notify.send(b'e')
                except OSError:
                    pass  # transfer is already closing
            args[0].add_done_callback(encoded)
        with self.lock:
            if self.error is not None:
                future.set_exception(self.error)
                return future
            self.inbox.put((future, video, seq, args))
        self.notify.send(b'x')
        return future

    def _read_ack(self, pending):
        future, seq, size, _ = pending[0]
        future.timings['read_start']=time.perf_counter()
        if getattr(future, 'rgb_packet', None) is not None:
            if self.receive(self.channel, 8) != struct.pack('>4sI', b'OK01', seq):
                raise ConnectionError('RGB patch ACK mismatch')
            future.timings['read_end']=time.perf_counter()
            # A header-only keepalive confirms connectivity, never a new picture.
            ping = size == 16 and future.rgb_packet[14:16] == b'\0\x02'
            future.set_result((size, b'PING' if ping else b'RGB1', seq, time.perf_counter(), 0))
            pending.popleft()
            return
        ack = self.receive(self.channel, 20 if self.playout else 16)
        magic, num, shown, board_ms = struct.unpack_from('>4sIII', ack)
        if self.playout:
            degrees, delay_us = struct.unpack_from('>HH', ack, 16)
            if degrees not in (0, 90, 180, 270) or delay_us > 28000:
                raise ConnectionError('无效的板端缓冲时间')
            future.timings['playout_ms'] = delay_us / 1000
            future.timings['degrees'] = degrees
        future.timings['read_end']=time.perf_counter()
        if num != seq or magic not in (b'VH01', b'VW01', b'VERR'):
            raise ConnectionError('硬解帧确认异常')
        future.set_result((size, magic, shown, time.perf_counter(), board_ms))
        pending.popleft()

    def _send_video(self, packet, pending=None, *, header=b'', trailer=b''):
        # Only boundary records need joining. Full middle records view the
        # original encoder/RGB buffer; USB retains a single contiguous write.
        size = len(header) + len(packet) + len(trailer)
        # Smooth Wi-Fi bursts within a frame.
        # This is still a single ordered TLS byte stream. Keep small deltas,
        # USB and all control traffic on the original single-write path.
        # On native Wi-Fi spread a picture over part of one display tick.
        # Keep a ceiling on the additional delay, even for a recovery IDR.
        burst = wifi_burst(self.wifi_bps) if self.native_wifi else 6200
        if not self.wireless or size <= burst:
            self.channel.sendall(b''.join((header, packet, trailer)) if header or trailer else packet)
            return
        byte_rate = 4_500_000
        start = time.perf_counter()
        if self.native_wifi:
            # Spread VBR peaks across frame boundaries. Do not let large IDRs
            # block the ACK reader for a full retransmission interval.
            # Keep large keyframes within their transmission budget even on
            # the 40/48 Mbps rungs. Preserve the old bounds on slow links.
            deadline = start + max(.013, size / max(4_500_000, self.wifi_bps / 8))
            byte_rate = max(1_750_000, self.wifi_bps * .2, size / (deadline - start))
            start = max(self.next_write, start)
        view = memoryview(packet)
        end = len(header) + len(view)
        tail = memoryview(trailer)
        for pos in range(0, size, burst):
            if pos or self.native_wifi:
                due = start + pos / byte_rate
                if self.native_wifi:
                    due = min(due, deadline)
                delay = due - time.perf_counter()
                if delay > 0:
                    time.sleep(delay)
            # A previous frame can be confirmed while this picture is being
            # paced. Free the encoder slot promptly, on the same TLS owner.
            if self.native_wifi and pending and (self.channel.pending() or select.select([self.channel], [], [], 0)[0]):
                self._read_ack(pending)
            limit = min(size, pos + burst)
            if pos >= end:
                chunk = tail[pos-end:limit-end]
            elif pos >= len(header) and limit <= end:
                chunk = view[pos-len(header):limit-len(header)]
            else:
                chunk = b''.join((header[pos:limit],
                                  view[max(0, pos-len(header)):max(0, limit-len(header))],
                                  tail[:max(0, limit-end)]))
            self.channel.sendall(chunk)
            if self.native_wifi:
                # A blocked send consumes its pacing slot. Avoid replaying a
                # whole train of late writes when the Wi-Fi channel clears.
                start = max(start, time.perf_counter() - (pos + burst) / byte_rate)
        if self.native_wifi:
            self.next_write = min(deadline, start + size / byte_rate)

    def _run(self):
        queue = deque()
        pending = deque()
        current = None
        try:
            while True:
                while True:
                    try:
                        queue.append(self.inbox.get_nowait())
                    except Empty:
                        break
                if self.audio and self.audio.enabled:
                    self.audio.flush(self.channel)
                scheduled = None
                while queue and len(pending) < self.depth:
                    if queue[0] is None:
                        if not pending:
                            return
                        break
                    future, video, seq, args = queue[0]
                    if pending:
                        # Overlap USB writes with the prior patch's short ACK.
                        # Keep a barrier across formats and cap RGB at two jobs.
                        if pending[0][0].rgb_packet is not None:
                            if future.rgb_packet is None or len(pending)>=2:break
                        elif not video:break
                    if video and isinstance(args[0], Future) and not future.timings.get('encoded'):
                        break
                    if video and future.timings['earliest'] > time.perf_counter():
                        # Still listen for earlier ACKs during the pacing delay.
                        scheduled = future.timings['earliest']
                        break
                    queue.popleft()
                    current = future
                    if future.rgb_packet is not None:
                        future.timings['send_start']=time.perf_counter()
                        self._send_video(future.rgb_packet,pending)
                        future.timings['send_end']=time.perf_counter()
                        pending.append((future, seq, len(future.rgb_packet), time.monotonic()+4))
                    elif video:
                        payload, = args
                        if isinstance(payload, Future):
                            payload = payload.result()
                        interval = future.timings['interval_us'] if self.playout else 0
                        kind = 18 if self.playout and future.timings['preflipped'] else 16
                        if future.rgb_strip is not None:
                            # The optional /10 RGB strip shares the frame's ACK.
                            # It never sits in front of a later drag as a separate job.
                            kind |= 64
                            if getattr(self.channel,'rgb888',False):kind |= 128
                        strip = future.rgb_strip or b''
                        size = len(payload) + len(strip)
                        header = struct.pack('>4sIIHH', b'TDS1', seq, size, interval, kind)
                        future.timings['send_start']=time.perf_counter()
                        self._send_video(payload, pending, header=header, trailer=strip)
                        future.timings['send_end']=time.perf_counter()
                        pending.append((future, seq, 16 + size, time.monotonic()+4))
                        payload = strip = args = None
                    else:
                        future.timings['send_start']=time.perf_counter()
                        future.set_result(self.native(self.channel, seq, *args))
                    current = None
                if pending and self.channel.pending():
                    ready = [self.channel]
                else:
                    watch = [self.wake, self.channel] if pending else [self.wake]
                    timeout = max(0, pending[0][3]-time.monotonic()) if pending else None
                    if scheduled is not None:
                        wait = max(0., scheduled - time.perf_counter())
                        timeout = min(timeout, wait) if pending else wait
                    if self.audio and self.audio.enabled:
                        timeout = min(timeout if timeout is not None else .01, .01)
                    ready, _, _ = select.select(watch, [], [], timeout)
                    if not ready and pending and time.monotonic() >= pending[0][3]:
                        raise TimeoutError('板端图像确认超时')
                if self.wake in ready:
                    try:
                        self.wake.recv(256)
                    except BlockingIOError:
                        pass
                if self.channel in ready:
                    self._read_ack(pending)
        except Exception as exc:
            with self.lock:
                self.error = exc
            outstanding = [current] + [p[0] for p in pending] + [q[0] for q in queue if q]
            while True:
                try:
                    item = self.inbox.get_nowait()
                    if item:
                        outstanding.append(item[0])
                except Empty:
                    break
            for future in outstanding:
                if future is not None and not future.done():
                    future.set_exception(exc)

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb):
        if exc_type:
            try:
                self.channel.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
        self.inbox.put(None)
        try:
            self.notify.send(b'x')
            self.thread.join(5)
        finally:
            self.notify.close()
            self.wake.close()
