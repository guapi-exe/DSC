"""Frozen DSC streaming component: bounded JSON RPC and explicit capture launch."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import threading
import time
import io
import math
import struct
from collections import deque
from datetime import datetime, timezone

import control
import launch
from device_link import (SetupError, adb_command, bound_api, credentials_ready, device_base,
                         find_usb, usb_api, identity, http_json, paired_serial, prepare_pairing, bind_serial,
                         serial_ok, switch_mode, channel_home, receiver_pin, matched_channel, bound_channel)

LIMIT = 32768

# Keep the Rust RPC stream in UTF-8, independently of the user locale.
if hasattr(sys.stdout, 'reconfigure'):
    sys.stdout.reconfigure(encoding='utf-8')
if hasattr(sys.stderr, 'reconfigure'):
    sys.stderr.reconfigure(encoding='utf-8')


def resources():
    return Path(getattr(sys, '_MEIPASS', Path(__file__).parent))


def adb_path():
    paths = [resources()/'adb/adb', Path('/usr/bin/adb'), Path('/opt/homebrew/bin/adb'),
             Path('/usr/local/bin/adb'), Path.home()/'Library/Android/sdk/platform-tools/adb',
             Path.home()/'Android/Sdk/platform-tools/adb',
             Path('/usr/lib/android-sdk/platform-tools/adb'), Path.home()/'platform-tools/adb']
    # Respect a relocated Android SDK without searching the working
    # directory or PATH. Keep the bundled and known installations first.
    sdk = Path(os.environ.get('ANDROID_HOME', ''))
    if sdk.is_absolute() and '..' not in sdk.parts:
        paths.append(sdk/'platform-tools/adb')
    return next((p for p in paths if p.is_file() and os.access(p, os.X_OK)), paths[0])


def pairing_home():
    if sys.platform == 'darwin':
        return Path.home()/'Library/Application Support/DSC/streaming'
    if sys.platform.startswith('linux'):
        root = Path(os.environ.get('XDG_DATA_HOME', ''))
        return (root if root.is_absolute() else Path.home()/'.local/share')/'DSC/streaming'
    raise SetupError('Unsupported desktop platform')


def display_probe():
    from sender.portable import display_probe as probe_host
    return probe_host(resources())


def config_checked(value):
    if not isinstance(value, dict) or value.get('transport') not in ('auto', 'usb', 'wifi') or value.get('codec') not in ('auto', 'ultra') or (value.get('codec')=='ultra' and value.get('profile')!='original'):
        raise SetupError('副屏选项无效')
    if type(value.get('transmitAudio', False)) is not bool:
        raise SetupError('声音选项无效')
    from sender.portable import valid_config
    if not valid_config(value):
        raise SetupError('请手动选择镜像屏幕或可用的扩展屏')
    if type(value.get('fps')) is not int or not 1 <= value['fps'] <= 60:
        raise SetupError('帧率必须在 1 到 60 之间')
    return value


def state_directory(request):
    path = Path(request.get('stateRoot', ''))
    if not path.is_absolute() or not path.is_dir() or any(p.is_symlink() for p in (path, *path.parents)):
        raise SetupError('副屏数据目录不可用')
    return path


def ensure_sender_idle(home, serial):
    """Refuse a known external sender before switching the device display."""
    path = Path(home) / serial / 'sender.lock'
    if not path.exists():
        return
    if path.is_symlink() or not path.is_file():
        raise SetupError('已有发送会话记录异常，请检查后重试')
    try:
        with path.open('r+b') as file:
            import fcntl
            fcntl.flock(file.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        raise SetupError('其他发送器正在使用这块桌面屏，请先停止它再开始')


def usb_pairing(adb, home, target, serial, *, prepare):
    # Never fall back to LAN to authorize USB credential writes.
    with usb_api(adb, serial) as base:
        identity(base, target)
        token = target.get('token')
        if not token:
            raise SetupError('请先配对桌面屏', 'connect-device')
        http_json(base, '/v1/display', token)
        pin = receiver_pin(adb, serial)
        if pin is not None:
            return matched_channel(home, serial, pin)
        if not prepare:
            return None
        ensure_sender_idle(home, serial)
        return prepare_pairing(adb, home, serial)


def prime_channel(request):
    # Independently of the capture stack and the virtual display, prepare USB
    # only after the user has paired DSC. No mode or display mutation here.
    target = request.get('device')
    _, host = device_base(target)
    state = state_directory(request)
    adb, home = adb_path(), pairing_home()
    serial = find_usb(adb, target)
    if not serial:
        raise SetupError('首次使用副屏请连接 USB 数据线', 'connect-usb')
    channel = usb_pairing(adb, home, target, serial, prepare=True)
    bind_serial(state, target, serial, host, channel)
    return {'pairingReady': True}


def resolve(request, prepare=False):
    config = config_checked(request['config'])
    target = request.get('device')
    _, host = device_base(target)
    state = state_directory(request)
    adb, home = adb_path(), pairing_home()
    # An explicitly selected, already paired Wi-Fi route must also work
    # with a charging cable or an unresponsive USB control endpoint.
    wireless = paired_serial(home, state, target, host) if config['transport'] == 'wifi' else None
    try:
        usb = None if wireless else find_usb(adb, target)
    except SetupError as problem:
        # USB diagnostics must not break auto mode on a previously paired LAN.
        # Authentication and receiver pin failures below never take this path.
        if config['transport'] != 'auto' or problem.action not in ('check-usb', 'repair-installation'):
            raise
        wireless = paired_serial(home, state, target, host)
        if not wireless:
            raise
        usb = None
    serial = usb or wireless or paired_serial(home, state, target, host)
    via = 'usb' if config['transport'] == 'usb' or (config['transport'] == 'auto' and usb) else 'wifi'
    required = 'mode.wired' if via == 'usb' else 'mode.wireless'
    if required not in target.get('capabilities', []):
        raise SetupError('当前设备程序尚未启用副屏接收功能')
    if via == 'usb' and not usb:
        raise SetupError('请连接桌面屏的 USB 数据线', 'connect-usb')
    if via == 'wifi' and (host == '127.0.0.1' or not host):
        raise SetupError('无线串流需要通过局域网连接当前桌面屏', 'connect-device')
    channel = bound_channel(state, target, serial)
    if usb:
        channel = usb_pairing(adb, home, target, usb, prepare=prepare)
        ready = channel is not None
    else:
        ready = credentials_ready(channel_home(home, channel), serial)
        if not ready:
            raise SetupError('首次串流请连接一次 USB 数据线，之后可直接无线使用', 'connect-usb')
    if via == 'wifi':
        # Verify the LAN identity even when USB was used for first pairing.
        with bound_api(adb, target) as base:
            if not target.get('token'):
                raise SetupError('请先配对桌面屏', 'connect-device')
            http_json(base, '/v1/display', target['token'])
    if prepare:
        selected = channel_home(home, channel)
        ensure_sender_idle(selected, serial)
        bind_serial(state, target, serial, host, channel)
    return {'serial': serial, 'address': host if host != '127.0.0.1' else '', 'transport': via,
            'usbMatched': bool(usb), 'pairingReady': ready, 'pairingOnStart': not ready and bool(usb),
            'channel': channel or '', 'deviceId': target['deviceId']}


def probe(request, *, prepare=False):
    display = display_probe()
    from sender.portable import source_error
    error = source_error(display, request.get('config', {}))
    if error:
        display.update(state='timeout' if display['state'] == 'timeout' else 'missing', message=error)
    dependencies = [{'id': 'component', 'status': 'ready', 'message': '内置发送组件已准备好'},
                    {'id': 'virtualDisplay', 'driverState': display['state'], 'repairable': display['state']=='missing' and display['setupAvailable'], 'status': 'ready' if display['state'] in ('ready', 'inactive') else ('unknown' if display['state'] == 'timeout' else 'missing'), 'message': display['message']}]
    result = {'sources': display.get('sources', []), 'keepDisplayV1': True, 'dependencies': dependencies, 'display': display, 'detected': {'adbPath': '', 'pairingRoot': ''},
              'readiness': {'state': 'unavailable', 'canStart': False, 'message': '', 'action': None, 'selectedTransport': None}}
    try:
        if not request.get('device'):
            raise SetupError('请先连接并配对桌面屏', 'connect-device')
        # A cached address is not evidence that the device is still there.
        # Prepare once, and only write pairing data when the driver is usable.
        resolved = resolve(request, prepare=prepare and display['state'] in ('ready', 'inactive'))
        result['resolved'] = resolved
        result['readiness']['selectedTransport'] = resolved['transport']
        dependencies.append({'id': 'connection', 'status': 'ready', 'message': '已识别当前配对设备的 USB 连接' if resolved['transport']=='usb' else '已验证当前配对设备的无线连接'})
        dependencies.append({'id': 'secureChannel', 'status': 'ready' if resolved['pairingReady'] else 'unknown', 'message': '安全通道已准备好' if resolved['pairingReady'] else '首次开始时自动准备安全通道'})
        if display['state'] not in ('ready', 'inactive'):
            raise SetupError(display['message'], 'check-display')
        result['readiness'].update(state='ready', canStart=True,
                                  message='已准备好，点击开始即可使用' if resolved['pairingReady'] else '点击开始，自动完成首次连接准备')
    except SetupError as error:
        result['readiness'].update(state='device-required' if error.action == 'connect-device' else 'setup-required',
                                  message=str(error), action=error.action)
    return result


def setup_display():
    raise SetupError('此平台使用系统屏幕共享。')


class StatusWriter:
    """One pending snapshot per path; no disk I/O in the frame ACK callback."""
    def __init__(self, write):
        self.write = write
        self.changed = threading.Condition()
        self.latest = {}
        self.closed = False
        self.thread = threading.Thread(target=self._run, name='display-status', daemon=True)
        self.thread.start()

    def submit(self, path, snapshot):
        with self.changed:
            if not self.closed:
                self.latest[path] = snapshot
                self.changed.notify()

    def _run(self):
        while True:
            with self.changed:
                self.changed.wait_for(lambda: self.latest or self.closed)
                if not self.latest:
                    return
                batch, self.latest = self.latest, {}
            for path, value in batch.items():
                try:
                    self.write(path, value)
                except OSError:
                    pass  # A later snapshot replaces this one.

    def close(self):
        with self.changed:
            self.closed = True
            self.changed.notify()
        self.thread.join(timeout=1)


class Acknowledgements:
    def __init__(self, path, nonce, transport):
        self.path = launch.checked_path(path)
        self.nonce, self.transport = nonce, transport
        self.count, self.generation, self.last_write = 0, 0, 0.0
        self.confirmed = False
        self.last_response = time.monotonic()
        self.responses = self.retries = self.slow_frames = 0
        self.waits = self.duplicates = 0
        self.last_issue = self.last_frame = None
        self.seen = set()
        self.lock = threading.Lock()
        self.events = []
        self.video_samples=deque(maxlen=180)
        self.video_source=None
        self.rgb888_ready=False
        self.frame_times=deque(maxlen=240)
        self.latencies=deque(maxlen=120)
        self.latency_times=deque(maxlen=120)
        self.started_at=self.last_response
        self.first_frame_ms=None
        self.capture_backend=None
        self.encoder=None
        self.video_width=self.video_height=None
        self.session_frames=0
        self.diagnostics = self.path.with_name('diagnostics.json')
        self.state = 'connecting'
        self.message = '正在连接桌面屏，等待画面确认'
        self.write(force=True)

    def write(self, force=False):
        now = time.monotonic()
        if not force and now - self.last_write < 0.4:
            return
        recent=[stamp for stamp in self.frame_times if now-stamp<=2]
        fps=(len(recent)-1)/max(.001,now-recent[0]) if len(recent)>1 else 0
        # Count only acknowledged video payload. Exclude the first picture
        # because its transfer preceded this window's first timestamp.
        video=[sample for sample in self.video_samples if now-sample[0]<=2]
        span=now-video[0][0] if len(video)>1 else 0.
        mbps=round(sum(size for _,size in video[1:])*8e-6/span,2) if span>=.5 else None
        source=self.video_source() if self.video_source else None
        times=sorted(ms for t,ms in zip(self.latency_times,self.latencies) if now-t<=2)
        # This is the observed interval between distinct display confirmations,
        # not the video codec clock or an estimate of physical panel refresh.
        gaps=sorted(1000*(b-a) for a,b in zip(recent,recent[1:]))
        value = {'nonce': self.nonce, 'state': self.state, 'message': self.message, 'transport': self.transport,
                 'responses':self.responses, 'reconnects':max(0,self.generation-1), 'retryCount':self.retries,
                 'lastIssue':self.last_issue, 'slowFrames':self.slow_frames, 'decoderWaits':self.waits,
                 'duplicateFrames':self.duplicates, 'firstFrameMs':self.first_frame_ms,
                 'frameP95Ms':round(gaps[math.ceil(.95*len(gaps))-1],1) if len(gaps)>=8 else None,
                 'rgb888Displayed':self.confirmed and self.encoder=='RGB888',
                 'lastFrameAgeMs':round(1000*(now-self.last_frame)) if self.last_frame is not None else None,
                 'framesAcknowledged': self.count, 'checkedAt': datetime.now(timezone.utc).isoformat(),
                 'contentFps':round(fps,1),'ackP95Ms':round(times[min(len(times)-1,math.ceil(len(times)*.95)-1)],1) if times and recent else None,
                 'captureBackend':self.capture_backend,'encoder':self.encoder,
                 'ultraActive':bool(getattr(source,'ultra',False)),'rgb888Ready':self.rgb888_ready,
                 'videoMbps':mbps,'targetMbps':source.bitrate/1e6 if source is not None and video else None,
                 'videoWidth':self.video_width,'videoHeight':self.video_height}
        if hasattr(self, 'input_state'):
            value['inputState'] = self.input_state
        loopback = getattr(self,'system_audio',None)
        if loopback is not None:
            value.update(audioState=loopback.status(), audioPackets=loopback.sent, audioDropped=loopback.dropped)
        self.document(self.path, value)
        self.last_write = now

    @staticmethod
    def document(path, value):
        # Observability must never interrupt a valid video session. On Windows a
        # simultaneous diagnostic reader can temporarily deny atomic replacement.
        try:
            temporary = path.with_suffix('.new')
            temporary.write_text(json.dumps(value, ensure_ascii=False), encoding='utf-8')
            os.replace(temporary, path)
        except OSError:
            pass

    def record(self, phase, error=None, backend=None):
        # Fixed phase names + class names only: no exception text, frame pixels,
        # certificate content, bearer token, application titles or chat content.
        event = {'phase': phase, 'at': datetime.now(timezone.utc).isoformat(), 'generation': self.generation}
        if error is not None:
            event['errorType'] = type(error).__name__[:64]
        if backend in ('GDI', 'Windows.Graphics.Capture', 'ScreenCaptureKit', 'PipeWire', 'X11'):
            event['capture'] = backend
        self.events.append(event)
        self.events = self.events[-48:]
        self.document(self.diagnostics, {'nonce': self.nonce, 'events': list(self.events)})

    def note(self, phase, backend=None):
        with self.lock:
            if phase=='capture-open':self.capture_backend=backend
            self.record(phase, backend=backend)

    def retry(self, error):
        with self.lock:
            self.state = 'connecting'
            self.confirmed = False
            self.message = '接收端尚未确认画面，正在重连' if isinstance(error, TimeoutError) else '串流连接中断，正在重试'
            self.retries += 1
            self.last_issue = type(error).__name__[:64]
            self.record('retry', error=error)
            self.write(force=True)

    def connected(self, lane):
        with self.lock:
            self.video_width=self.video_height=self.encoder=None
            self.last_frame=None
            self.generation += 1; self.seen.clear(); self.transport = lane; self.confirmed = False
            self.frame_times.clear();self.latencies.clear();self.latency_times.clear()
            self.video_samples.clear();self.video_source=None;self.rgb888_ready=False
            self.session_frames=0
            self.state = 'connecting'; self.message = '安全连接已建立，等待画面确认'
            self.record('tls-connected')
            self.write(force=True)
            return self.generation

    def ack(self, sequence, displayed=True, generation=None,latency_ms=None,video_bytes=0,rgb888=False):
        with self.lock:
            if generation is not None and generation != self.generation:
                return
            if displayed and sequence in self.seen:
                self.duplicates += 1
                self.write()
                return
            self.responses += 1
            if displayed:self.rgb888_ready=rgb888
            self.last_response = time.monotonic()  # includes idle PINGs, never a mere TLS handshake
            if displayed and sequence not in self.seen:
                self.seen.add(sequence); self.count += 1
                now=time.monotonic()
                if self.first_frame_ms is None:
                    self.first_frame_ms = max(0, round(1000*(now-self.started_at)))
                self.last_frame = now
                if self.session_frames > 4 and latency_ms is not None and latency_ms > 80:
                    self.slow_frames += 1
                self.frame_times.append(now)
                if video_bytes>0:
                    source=self.video_source() if self.video_source else None
                    self.encoder=getattr(source,'label',None) or ('NVENC H.265' if getattr(source,'hevc',False) else 'NVENC H.264')
                    self.video_samples.append((now,video_bytes))
                else:
                    self.encoder='RGB888' if rgb888 else 'RGB565'
                    self.video_samples.clear()
                self.session_frames+=1
                # Decoder bootstrap is a startup phase, not steady playback latency.
                if self.session_frames>4 and latency_ms is not None and math.isfinite(latency_ms) and 0<=latency_ms<=60000:
                    self.latencies.append(latency_ms)
                    self.latency_times.append(now)
                if len(self.seen) > 1024:
                    self.seen = {sequence}
            if displayed:
                if not self.confirmed:
                    self.record('first-frame-acknowledged')
                self.confirmed = True
            if self.confirmed:
                self.state = 'receiving'; self.message = '桌面屏已确认接收画面'
            self.write()

    def transfer_complete(self, result, sequence, generation, duration_ms, rgb888, strip_bytes):
        size, kind, shown = result[:3]
        if kind in (b'VH01', b'RGB1') and shown > 0:
            self.ack(shown, True, generation, duration_ms, rgb888=rgb888,
                     video_bytes=max(0,size-16-strip_bytes) if kind==b'VH01' else 0)
        elif kind in (b'VW01', b'VH01'):
            with self.lock:
                if generation == self.generation:
                    self.waits += 1
                    self.write()
        elif kind in (b'PING', b'PREP'):
            # Refinement rows are acknowledged by the receiver. They keep the
            # transport alive but only the final RGB commit is a displayed frame.
            self.ack(sequence, False, generation)

    def reconnect_allowed(self):
        # Short USB/Wi-Fi interruptions may recover. A powered-off board must
        # release the desktop even when the supervisor cannot query its mode.
        with self.lock:
            return time.monotonic() - self.last_response < 12

    def failed(self, message='发送已停止，请检查连接后重试'):
        with self.lock:
            self.state = 'error'; self.message = message
            self.record('sender-exited')
            self.write(force=True)


def launch_sender(request):
    config = config_checked(request['config'])
    resolved = request['resolved']
    serial = resolved.get('serial', '')
    launch.validate_identity(request.get('nonce', ''), serial)
    selected = channel_home(pairing_home(), resolved.get('channel', ''))
    if not credentials_ready(selected, serial):
        raise SetupError('安全通道尚未准备好，请重新点击开始', 'connect-usb')
    journal = launch.checked_path(request['journal'])
    status = launch.checked_path(request['statusPath'])
    # The lease stays stable, while frame acknowledgements must belong to
    # this launch only. Never take over a journal on an ordinary first start.
    resume = 'leaseNonce' in request
    lease = request.get('leaseNonce', request['nonce'])
    launch.validate_identity(lease, serial)
    if (journal.parent != status.parent or journal == status or journal.exists() != resume
            or status.exists() or (resume and lease == request['nonce'])):
        raise SetupError('副屏会话目录无效')
    if resolved.get('transport') not in ('usb', 'wifi'):
        raise SetupError('连接方式无效')
    ack = Acknowledgements(status, request['nonce'], resolved['transport'])
    # Importing the capture stack happens only in this explicit launch branch.
    from sender import portable
    writer = StatusWriter(ack.document)
    ack.document = writer.submit
    try:
        portable.run(config, resolved, selected/serial, resources(), adb_path(), ack,
                     lambda: launch.attach(portable, journal, lease, serial, resume=resume,
                                           adb=adb_path() if resolved['transport']=='usb' else None))
        return 0
    except portable.CaptureClosed as exc:
        ack.failed(str(exc))
        # An OS capture session has ended. Do not reconnect like a failed network.
        return 23
    except BaseException:
        ack.failed()
        raise
    finally:
        writer.close()


def execute(request):
    operation = request.get('operation')
    if operation == 'route-status':
        # Read only. Pairing and mode writes remain in explicit prepare/mode.
        target = request['device']
        base, host = device_base(target)
        if not target.get('token'):
            raise SetupError('请先配对桌面屏', 'connect-device')
        def check(url):
            identity(url, target)
            status = http_json(url, '/v1/system', target['token'], timeout=2)
            if status.get('deviceId') != target['deviceId'] or status.get('mode') not in ('wired','wireless','cards'):
                raise SetupError('无法核对当前模式', 'connect-device')
            secondary = status.get('secondaryDisplay') or {}
            return {'deviceId':target['deviceId'],'mode':status['mode'],
                    'secondary':{key:secondary.get(key) for key in ('profile','fpsLimit')}}
        if request['config']['transport'] == 'usb':
            adb = adb_path()
            serial = find_usb(adb, target)
            if serial:
                with usb_api(adb, serial) as url:
                    return check(url)
            raise SetupError('未检测到已配对设备的 USB 数据连接', 'connect-usb')
        if host == '127.0.0.1':
            raise SetupError('尚未获得设备的无线地址', 'connect-device')
        return check(base)
    if operation == 'prime-channel':
        return prime_channel(request)
    if operation == 'probe':
        return probe(request)
    if operation == 'prepare':
        result = probe(request, prepare=True)
        if not result['readiness']['canStart']:
            raise SetupError(result['readiness']['message'], result['readiness']['action'])
        return result
    if operation == 'mode':
        serial = None if request.get('mode') == 'wireless' else request.get('serial')
        switch_mode(adb_path(), request['device'], serial, request.get('mode'),request.get('profile'),request.get('fps'))
        return {'message': '显示模式已切换'}
    if operation == 'configure':
        config=config_checked(request['config']);target=request['device']
        with bound_api(adb_path(),target,request.get('serial')) as base:
            current=http_json(base,'/v1/system',target['token'])
            mode=current.get('mode')
            if mode not in ('cards','wired','wireless'):raise SetupError('设备未返回当前显示模式')
            profile=config.get('profile','balanced')
            if profile not in ('quality','balanced','fast','original'):raise SetupError('画质档位无效')
            cap=next(n for n in (30,45,60) if n>=config['fps'])
            http_json(base,'/v1/mode',target['token'],{'mode':mode,'profile':profile,'fpsLimit':cap},timeout=8)
        return {'message':'副屏配置已应用'}
    if operation == 'control':
        resolved = request['resolved']
        return {'status': control.execute({'serial': resolved['serial'], 'address': resolved['address'], 'transport': resolved['transport'], 'action': request['action']}, adb_path(), channel_home(pairing_home(), resolved.get('channel', '')))}
    if operation == 'cleanup':
        warnings = launch.cleanup(request['journal'], request['nonce'], request['serial'], adb_path())
        if warnings:
            raise SetupError('发送已停止，但副屏资源尚未释放；请再次点击停止')
        return {'message': '本次 USB 连接已清理'}
    if operation == 'request-input-access' and sys.platform == 'darwin':
        # Invoke the same signed helper that posts events. Never pass the
        # request object, session credentials or a user-supplied path to it.
        from sender.portable import _environment, _helper
        try:
            subprocess.run([*_helper(resources()), '--request-input'], env=_environment(),
                           stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, timeout=20, check=True)
        except (OSError, subprocess.SubprocessError) as exc:
            raise SetupError('无法请求触控权限，请在系统设置的辅助功能中允许 DSC。') from exc
        return {'requested': True}
    if operation == 'setup-display':
        return setup_display()
    raise SetupError('不支持的副屏组件操作')


def prepare_clock_sound(request):
    """Decode local audio only; emit canonical bounded PCM, never network input."""
    import av
    source = Path(request.get('source', ''))
    destination = Path(request.get('destination', ''))
    start = request.get('startSeconds', 0)
    if type(start) not in (int, float) or not math.isfinite(start) or not 0 <= start <= 86400:
        raise SetupError('音频起始时间无效')
    if not source.is_absolute() or source.suffix.lower() not in ('.wav', '.mp3', '.flac', '.ogg', '.m4a', '.aac', '.opus'):
        raise SetupError('请选择支持的音频文件')
    if not destination.is_absolute() or destination.exists():
        raise SetupError('音频临时输出无效')
    if not source.is_file() or not 0 < source.stat().st_size <= 128 * 1024 * 1024:
        raise SetupError('音频文件为空或超过 128 MiB')
    # In-memory bounded input prevents FFmpeg opening playlists, URLs or sidecars.
    with source.open('rb') as file:
        raw = file.read(128 * 1024 * 1024 + 1)
    if len(raw) > 128 * 1024 * 1024:
        raise SetupError('音频文件超过 128 MiB')
    pcm = bytearray()
    deadline = time.monotonic() + 25
    with av.open(io.BytesIO(raw), mode='r', options={'protocol_whitelist': 'file,pipe'}) as container:
        if container.format.name not in ('wav', 'mp3', 'flac', 'ogg', 'mov,mp4,m4a,3gp,3g2,mj2', 'aac'):
            raise SetupError('实际文件格式不是支持的音频')
        if len(container.streams.audio) != 1 or container.streams.video:
            raise SetupError('请选择仅包含一条音轨的音频文件')
        stream = container.streams.audio[0]
        if start:
            container.seek(max(0, int(start * av.time_base)), backward=True)
        resampler = av.AudioResampler(format='s16', layout='mono', rate=24000)
        for frame in container.decode(stream):
            if time.monotonic() > deadline:
                raise SetupError('音频转换超时，请选择较短的音频')
            for converted in resampler.resample(frame):
                timestamp = float(converted.pts * converted.time_base) if converted.pts is not None else 0
                skip = max(0, min(converted.samples, int(round((start - timestamp) * 24000))))
                data = bytes(converted.planes[0])[skip * 2:converted.samples * 2]
                pcm.extend(data[:720000 - len(pcm)])
            if len(pcm) >= 720000:
                break
        if len(pcm) < 720000:
            for converted in resampler.resample(None):
                timestamp = float(converted.pts * converted.time_base) if converted.pts is not None else start
                skip = max(0, min(converted.samples, int(round((start - timestamp) * 24000))))
                pcm.extend(bytes(converted.planes[0])[skip * 2:converted.samples * 2][:720000 - len(pcm)])
    if not pcm:
        raise SetupError('所选时间之后没有可用音频')
    header = struct.pack('<4sI4s4sIHHIIHH4sI', b'RIFF', 36 + len(pcm), b'WAVE', b'fmt ', 16, 1, 1, 24000, 48000, 2, 16, b'data', len(pcm))
    with destination.open('xb') as output:
        output.write(header + pcm)
    return {'bytes': 44 + len(pcm), 'durationMs': len(pcm) * 1000 // 48000}


def prepare_child_environment():
    # The frozen process links its own libraries. System ADB, parec and the
    # GI helper must load those installed for the desktop session instead.
    if getattr(sys, 'frozen', False):
        for name in ('LD_LIBRARY_PATH', 'LD_LIBRARY_PATH_ORIG', 'LD_PRELOAD', 'DYLD_LIBRARY_PATH',
                     'GI_TYPELIB_PATH', 'PYTHONHOME', 'PYTHONPATH', 'GST_PLUGIN_PATH',
                     'GST_PLUGIN_PATH_1_0', 'GST_PLUGIN_SYSTEM_PATH', 'GST_PLUGIN_SYSTEM_PATH_1_0',
                     'GST_PLUGIN_SCANNER', 'GST_PLUGIN_SCANNER_1_0'):
            os.environ.pop(name, None)


def main():
    prepare_child_environment()
    if os.name == 'posix':
        os.umask(0o077)
    parser = argparse.ArgumentParser()
    parser.add_argument('--request', action='store_true')
    parser.add_argument('--launch', action='store_true')
    parser.add_argument('--self-test', action='store_true')
    parser.add_argument('operation', nargs='?', choices=['prepare-clock-sound'])
    args = parser.parse_args()
    if args.self_test:
        # Import/ABI verification only: no ADB, network, enumeration or capture.
        import numpy, cryptography, av
        from sender import portable
        portable.self_test(resources())
        # Exercise the actual FFmpeg conversion ABI without desktop capture or
        # opening a hardware encoder. This also checks relocated shared library resolution.
        converted = av.VideoFrame(16, 16, 'rgb565le').reformat(format='nv12')
        if converted.format.name != 'nv12':
            raise SetupError('视频转换组件不可用')
        print(json.dumps({'ok': True, 'numpy': numpy.__version__, 'pyav': av.__version__, 'cryptography': cryptography.__version__, 'captureLibraryLoaded': True, 'ffmpegConversion': True}))
        return 0
    raw = sys.stdin.buffer.read(LIMIT + 1)
    if len(raw) > LIMIT:
        raise SetupError('副屏请求过大')
    request = json.loads(raw)
    if not isinstance(request, dict):
        raise SetupError('副屏请求无效')
    if args.launch:
        return launch_sender(request)
    if args.operation == 'prepare-clock-sound':
        print(json.dumps({'ok': True, **prepare_clock_sound(request)}))
        return 0
    if not args.request:
        raise SetupError('需要指定副屏操作')
    print(json.dumps({'ok': True, **execute(request)}, ensure_ascii=False))
    return 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except SetupError as error:
        print(json.dumps({'ok': False, 'error': str(error), 'action': error.action}, ensure_ascii=False))
        sys.exit(1)
    except Exception:
        print(json.dumps({'ok': False, 'error': '副屏组件暂时无法完成操作，请检查连接或修复安装', 'action': None}, ensure_ascii=False))
        sys.exit(1)
