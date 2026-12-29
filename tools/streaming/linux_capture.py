"""Isolated system Python entry point for GStreamer, not a network server.

This file is shipped as data. Python -I ignores the frozen app's modules and
libraries, so the external process uses only system GI and the standard library.
"""
from contextlib import ExitStack, contextmanager
import ctypes as ct
from dataclasses import dataclass
import json
import os
import re
import signal
import struct
import subprocess
import sys
import uuid
import zlib

WAYLAND = bool(os.environ.get('WAYLAND_DISPLAY') or os.environ.get('XDG_SESSION_TYPE') == 'wayland')
BUS = 'org.freedesktop.portal.Desktop'
PATH = '/org/freedesktop/portal/desktop'
IFACE = 'org.freedesktop.portal.ScreenCast'
REMOTE = 'org.freedesktop.portal.RemoteDesktop'


@dataclass(frozen=True)
class Screen:
    name: str
    rect: tuple  # X11 root pixels, x, y, width, height
    key: str
    extended: bool
    auto: bool

    def describe(self):
        _, _, w, h = self.rect
        return dict(id=self.key, label=f'{self.name} · {w} × {h}',
                    extended=self.extended, autoStart=self.auto)


def randr(*args):
    return subprocess.check_output(['/usr/bin/xrandr', *args], timeout=1.5, text=True,
                                   env=dict(os.environ, LC_ALL='C'))


def overlaps(a, b):
    x, y, w, h = a
    u, v, s, t = b
    return x < u+s and u < x+w and y < v+t and v < y+h


def layout(props, monitors):
    bounds = re.search(r'current (\d+) x (\d+), maximum (\d+) x (\d+)', props)
    if not bounds:
        raise ValueError('Missing framebuffer dimensions')
    fb = tuple(map(int, bounds.groups()))
    # Associate an independent output with its connector and display identity.
    # Do not expose serials or raw EDID in a probe response or auto-select by index.
    identities = {}
    for entry in re.split(r'(?m)(?=^\S+ (?:dis)?connected\b)', props):
        output = re.match(r'^(\S+) connected\b', entry)
        if not output:
            continue
        edid = re.search(r'(?m)^\s+EDID:\s*\n((?:[ \t]+[0-9a-fA-F]{32}\s*\n)+)', entry)
        if edid:
            identities[output[1]] = bytes.fromhex(edid[1])
    raw = []
    for line in monitors.splitlines()[1:]:
        m = re.fullmatch(r'\s*\d+:\s+(\S+)\s+(\d+)(?:/\d+)?x(\d+)(?:/\d+)?([+-]\d+)([+-]\d+)(.*)', line)
        if not m:
            raise ValueError('Invalid XRandR monitor')
        name, primary = m[1].lstrip('+*'), '*' in m[1]
        w, h, x, y = map(int, m.groups()[1:5])
        if min(x, y) < 0 or min(w, h) < 16 or x+w > fb[0] or y+h > fb[1]:
            raise ValueError('Unbounded XRandR output')
        outputs = m[6].split()
        identity = identities.get(outputs[0], b'') if len(outputs) == 1 else b''
        raw.append((name, primary, (x, y, w, h), identity, len(outputs) > 1))
    if not raw:
        raise ValueError('No active displays')
    has_primary = any(item[1] for item in raw)
    fallback = next((i for i, v in enumerate(raw) if not re.fullmatch(r'DSC-[0-9a-f]{12}', v[0])), 0)
    screens = []
    for i, (name, primary, rect, identity, clone) in enumerate(raw):
        primary |= not has_primary and i == fallback
        key = 'primary' if primary else str(zlib.crc32(name.encode()+identity))
        if key == '0' or any(s.key == key or s.name == name for s in screens):
            raise ValueError('Ambiguous monitor identity')
        extended = not primary and not clone and not any(overlaps(rect, v[2]) for j, v in enumerate(raw) if i != j)
        # Monitor descriptors are sometimes identical for a whole production
        # run. Require a non-placeholder serial for unattended reconnection.
        stable = (len(identity) >= 128 and identity[:8] == b'\x00'+b'\xff'*6+b'\x00' and
                  sum(identity[:128]) % 256 == 0 and int.from_bytes(identity[12:16], 'little') not in (0, 0xffffffff))
        # If no actual primary is reported, the guessed first output may
        # change with list order. Duplicate EDIDs are not unique identities.
        stable = stable and has_primary and sum(item[3] == identity for item in raw) == 1
        screens.append(Screen(name, rect, key, extended, extended and stable))
    return fb, screens


def outputs(props):
    # RandR 1.2–1.4 has physical output geometry but no monitor objects. Keep
    # manual sharing available there; never advertise --setmonitor support.
    rows = ['Monitors:']
    for line in props.splitlines():
        m = re.match(r'^(\S+) connected (primary )?(\d+x\d+[+-]\d+[+-]\d+)\b', line)
        if m:
            flag = '*' if m[2] else ''
            rows.append(f' {len(rows)-1}: +{flag}{m[1]} {m[3]} {m[1]}')
    return '\n'.join(rows)


def current_layout(monitors=True):
    props = randr('--props', '--current') if monitors else randr('--props')
    return layout(props, randr('--listmonitors') if monitors else outputs(props))


def extension(fb, w, h):
    width, height, max_width, max_height = fb
    if width+w <= max_width and h <= max_height:
        return (width, 0, w, h), (width+w, max(height, h))
    if height+h <= max_height and w <= max_width:
        return (0, height, w, h), (max(width, w), height+h)
    return None


@contextmanager
def virtual_screen(initial, width, height):
    # No physical output is moved, mirrored, disabled, or made primary.
    fb, base = initial
    slot = extension(fb, width, height) or extension(fb, 1024, 768)
    if not slot or current_layout() != initial:
        raise ValueError('No free XRandR area')
    rect, grown = slot
    x, y, w, h = rect
    name = 'DSC-' + uuid.uuid4().hex[:12]
    try:
        randr('--fb', f'{grown[0]}x{grown[1]}')
        randr('--setmonitor', name, f'{w}/{round(w*25.4/96)}x{h}/{round(h*25.4/96)}+{x}+{y}', 'none')
        check, active = current_layout()
        target = next((s for s in active if s.name == name), None)
        if (not target or target.rect != rect or not target.extended or check[:2] != grown
                or [s for s in active if s != target] != base):
            raise ValueError('Desktop rejected the independent XRandR monitor')
        yield target, (check, active)
    finally:
        # Restore only the exact framebuffer we leased. A dock or an external
        # settings change may now be using the space; never shrink over it.
        check, active = current_layout()
        if any(s.name == name and s.rect == rect for s in active):
            randr('--delmonitor', name)
            check, active = current_layout()
        if check[:2] == grown and active == base:
            randr('--fb', f'{fb[0]}x{fb[1]}')


def native(lib, symbol, returns, *args):
    f = getattr(lib, symbol)
    f.argtypes, f.restype = args, returns
    return f


class XSession:
    """Listen for RandR changes even on desktops with no active capture frames."""
    def __init__(self):
        self.x = x = ct.CDLL('libX11.so.6')
        rr = ct.CDLL('libXrandr.so.2')
        ptr, uint, integer = ct.c_void_p, ct.c_ulong, ct.c_int
        self.display = native(x, 'XOpenDisplay', ptr, ct.c_char_p)(None)
        if not self.display:
            raise RuntimeError('No X session')
        major, minor = integer(), integer()
        query = native(rr, 'XRRQueryVersion', integer, ptr, ct.POINTER(integer), ct.POINTER(integer))
        if not query(self.display, ct.byref(major), ct.byref(minor)) or (major.value, minor.value) < (1, 2):
            raise RuntimeError('RandR 1.2 or newer is needed for safe output selection')
        self.monitors = (major.value, minor.value) >= (1, 5)
        self.root = native(x, 'XDefaultRootWindow', uint, ptr)(self.display)
        self.screen = native(x, 'XDefaultScreen', integer, ptr)(self.display)
        self.pending = native(x, 'XPending', integer, ptr)
        self.sync = native(x, 'XSync', integer, ptr, integer)
        self.select = native(rr, 'XRRSelectInput', None, ptr, uint, integer)
        self.flush = native(x, 'XFlush', integer, ptr)
        self.close = native(x, 'XCloseDisplay', integer, ptr)
        self.xtest = None
        try:
            xt = ct.CDLL('libXtst.so.6')
            query = native(xt, 'XTestQueryExtension', integer, ptr, *([ct.POINTER(integer)]*4))
            if query(self.display, *(ct.byref(integer()) for _ in range(4))):
                self.xtest = xt
        except (OSError, AttributeError):
            pass

    def watch(self, expected):
        self.sync(self.display, True)
        # Screen/crtc/output/provider changes invalidate the crop before another
        # frame or input event may proceed. Avoid property notifications caused
        # by ordinary brightness and colour adjustments.
        self.select(self.display, self.root, 1 | 2 | 4 | (16 | 64 if self.monitors else 0))
        # The server can deliver an initial ScreenChangeNotify here because
        # our own --fb ran between XOpenDisplay and XRRSelectInput. Discard
        # historical events, then recheck every bound before sharing.
        self.sync(self.display, True)
        if current_layout(self.monitors) != expected or self.changed():
            raise ValueError('Display changed during startup')

    def changed(self):
        return self.pending(self.display) != 0


KEYS = {'ESC': 'Escape', 'TAB': 'Tab', 'SPACE': 'space', 'DEL': 'BackSpace',
        'LEFT': 'Left', 'RIGHT': 'Right', 'ENTER': 'Return', '.': 'period',
        ',': 'comma', '/': 'slash', '-': 'minus'}
SPECIAL = {'Escape': 0xff1b, 'Tab': 0xff09, 'space': 32, 'BackSpace': 0xff08,
           'Left': 0xff51, 'Right': 0xff53, 'Return': 0xff0d, 'Shift_L': 0xffe1,
           'period': 46, 'comma': 44, 'slash': 47, 'minus': 45}


def keysym(key):
    return SPECIAL[key] if key in SPECIAL else ord(key)


class InputUnavailable(Exception):
    pass


class XInput:
    def __init__(self, session, rect):
        self.conn, self.rect = session, rect
        self.d = session.display
        xt = session.xtest
        if not xt:
            raise PermissionError('XTEST is unavailable')
        ptr, uint, integer = ct.c_void_p, ct.c_ulong, ct.c_int
        self.motion = native(xt, 'XTestFakeMotionEvent', integer, ptr, integer, integer, integer, uint)
        self.click = native(xt, 'XTestFakeButtonEvent', integer, ptr, ct.c_uint, integer, uint)
        self.stroke = native(xt, 'XTestFakeKeyEvent', integer, ptr, ct.c_uint, integer, uint)
        self.keycode = native(session.x, 'XKeysymToKeycode', ct.c_ubyte, ptr, uint)
        self.pointer = native(session.x, 'XQueryPointer', integer, ptr, uint,
                              ct.POINTER(uint), ct.POINTER(uint), *([ct.POINTER(integer)]*4),
                              ct.POINTER(ct.c_uint))

    def position(self):
        x, y, mask = ct.c_int(), ct.c_int(), ct.c_uint()
        pointed = self.pointer(self.d, self.conn.root, ct.byref(ct.c_ulong()), ct.byref(ct.c_ulong()),
                               ct.byref(x), ct.byref(y), ct.byref(ct.c_int()), ct.byref(ct.c_int()), ct.byref(mask))
        if pointed and overlaps((x.value, y.value, 1, 1), self.rect):
            return x.value, y.value, mask.value
        return None

    def move(self, u, v):
        x, y, w, h = self.rect
        target = x+round(u*(w-1)), y+round(v*(h-1))
        moved = self.motion(self.d, self.conn.screen, *target, 0)
        # A window manager may clamp the pointer to a connected CRTC even
        # when a virtual monitor exists. Never click the clamped position.
        actual = self.position()
        if not moved or not actual or actual[:2] != target or self.conn.changed():
            raise InputUnavailable('Pointer did not reach the selected output')

    def button(self, button, pressed):
        self.click(self.d, button, pressed, 0)
        self.conn.flush(self.d)

    def wheel(self, amount):
        code = 5 if amount > 0 else 4
        for _ in range(abs(amount)):
            self.button(code, True)
            self.button(code, False)

    def key(self, name, shift):
        # Never combine panel taps with a physical Ctrl/Alt/Super shortcut,
        # or send after the user moved the mouse onto a different display.
        actual = self.position()
        if not actual or actual[2] & (1 | 4 | 8 | 64):
            return
        codes = [self.keycode(self.d, keysym(k)) for k in (['Shift_L'] if shift else [])+[name]]
        if all(codes):
            for code in codes:
                self.stroke(self.d, code, True, 0)
            for code in reversed(codes):
                self.stroke(self.d, code, False, 0)
            self.conn.flush(self.d)


def portal_sources(kinds):
    sources = []
    if kinds & 1:
        sources.append(dict(id='primary', label='由系统选择显示器', extended=False, autoStart=False))
    if kinds & 4:
        sources.append(dict(id='virtual', label='新建独立虚拟屏', virtual=True, extended=True, autoStart=False))
    return sources


def portal_stream(result, kind, control):
    streams = result.get('streams', [])
    if len(streams) != 1:
        raise PermissionError('Expected exactly one display')
    node, info = streams[0]
    # Only old MONITOR-only portals lack source_type. A virtual request may
    # never turn into a share of an existing screen.
    if info.get('source_type', 1) != kind or not 0 < node < 0xffffffff:
        raise PermissionError('Unexpected display source')
    size = info.get('logical_size') or info.get('size')
    # The user can share one screen without granting either input device.
    # Missing logical coordinates also disable input instead of guessing.
    if not (control and result.get('devices', 0) & 3 == 3 and isinstance(size, (list, tuple))
            and len(size) == 2 and all(type(n) is int and 0 < n <= 65535 for n in size)):
        size = None
    serial = info.get('pipewire-serial', 0)
    if type(serial) is not int or serial < 0 or serial >= 1 << 64:
        raise PermissionError('Invalid PipeWire serial')
    return node, size, serial


def pipewire_source(source, fd, node, serial):
    # An object ID can point to a replacement after hotplug. Do not silently
    # downgrade a serial supplied by the portal to an ID on older plugins.
    if serial and source.find_property('target-object') is None:
        raise PermissionError('PipeWire cannot bind the authorized stream serial')
    target = f'target-object={serial}' if serial else f'path={node}'
    options = ''.join(f' {k}={v}' for k, v in (('dont-reconnect', 'true'), ('on-disconnect', 'eos'))
                      if source.find_property(k) is not None)
    return f'pipewiresrc fd={fd} {target} do-timestamp=true{options}'


class Portal:
    def __init__(self):
        self.bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        self.proxy = Gio.DBusProxy.new_sync(self.bus, Gio.DBusProxyFlags.NONE, None, BUS, PATH, IFACE, None)
        self.owner = self.proxy.get_name_owner()
        self.waiting = None
        if not self.owner:
            raise RuntimeError('No portal')
        try:
            self.remote = Gio.DBusProxy.new_sync(self.bus, Gio.DBusProxyFlags.NONE, None, self.owner, PATH, REMOTE, None)
        except GLib.Error:
            self.remote = None
        self.kinds = self.option(self.proxy, 'AvailableSourceTypes')
        # Version 3 introduced source_type. Older interfaces cannot prove
        # that the portal created an independent output instead of a mirror.
        if self.option(self.proxy, 'version') < 3:
            self.kinds &= 1
        self.control = self.option(self.remote, 'AvailableDeviceTypes') & 3 == 3
        self.closed = False
        self.proxy.connect('notify::g-name-owner', self.revoke)

    @staticmethod
    def option(proxy, name):
        value = proxy.get_cached_property(name) if proxy else None
        return value.unpack() if value else 0

    def revoke(self, *_):
        self.closed = True
        if self.waiting:
            self.waiting.quit()

    def ask(self, proxy, method, signature, prefix=(), **options):
        if self.changed():
            raise PermissionError('Sharing session ended')
        bus = self.bus
        token = 'dsc' + uuid.uuid4().hex
        options['handle_token'] = GLib.Variant('s', token)
        # Subscribe before invoking the portal so even an immediate reply is retained.
        loop = GLib.MainLoop()
        replies = {}
        path = None
        def reply(conn, sender, object_path, iface, name, params, *unused):
            if object_path == path:
                replies[object_path] = params.unpack()
                loop.quit()
        watch = bus.signal_subscribe(self.owner, 'org.freedesktop.portal.Request', 'Response', None,
                                     None, Gio.DBusSignalFlags.NONE, reply)
        timer = GLib.timeout_add_seconds(55, lambda: (loop.quit(), False)[1])
        try:
            path, = proxy.call_sync(method, GLib.Variant(signature, (*prefix, options)),
                                    Gio.DBusCallFlags.NONE, 5000, None).unpack()
            self.waiting = loop
            loop.run()
            if self.changed() or path not in replies or replies[path][0] != 0:
                raise PermissionError('Sharing not authorized')
            return replies[path][1]
        finally:
            self.waiting = None
            bus.signal_unsubscribe(watch)
            if GLib.MainContext.default().find_source_by_id(timer):
                GLib.source_remove(timer)

    def open(self, kind, control):
        if not kind & self.kinds or (control and not self.control):
            raise PermissionError('Portal permission unavailable')
        owner = self.remote if control else self.proxy
        session = self.ask(owner, 'CreateSession', '(a{sv})',
                           session_handle_token=GLib.Variant('s', 'dsc' + uuid.uuid4().hex))['session_handle']
        self.session = session
        self.bus.signal_subscribe(self.owner, 'org.freedesktop.portal.Session', 'Closed', session, None,
                                  Gio.DBusSignalFlags.NONE, self.revoke)
        if control:
            self.ask(owner, 'SelectDevices', '(oa{sv})', (session,), types=GLib.Variant('u', 3))
        opts = {'types': GLib.Variant('u', kind), 'multiple': GLib.Variant('b', False)}
        if self.option(self.proxy, 'AvailableCursorModes') & 2:
            opts['cursor_mode'] = GLib.Variant('u', 2)
        self.ask(self.proxy, 'SelectSources', '(oa{sv})', (session,), **opts)
        response = self.ask(owner, 'Start', '(osa{sv})', (session, ''))
        self.node, self.size, serial = portal_stream(response, kind, control)
        result, fds = self.proxy.call_with_unix_fd_list_sync(
            'OpenPipeWireRemote', GLib.Variant('(oa{sv})', (session, {})), Gio.DBusCallFlags.NONE,
            5000, None, None)
        fd = fds.get(result.unpack()[0])
        source = Gst.ElementFactory.make('pipewiresrc', None)
        return pipewire_source(source, fd, self.node, serial)

    def close(self):
        if not self.closed and hasattr(self, 'session'):
            self.closed = True
            try:
                self.bus.call_sync(self.owner, self.session, 'org.freedesktop.portal.Session', 'Close',
                                   None, None, Gio.DBusCallFlags.NONE, 500, None)
            except GLib.Error:
                pass  # A terminated portal also ends its PipeWire session.

    def changed(self):
        return self.closed or self.bus.is_closed() or self.proxy.get_name_owner() != self.owner

    def notify(self, method, signature, *args):
        if self.size and not self.changed():
            self.remote.call_sync(method, GLib.Variant(signature, (self.session, {}, *args)),
                                  Gio.DBusCallFlags.NONE, 500, None)

    def move(self, u, v):
        w, h = self.size
        self.notify('NotifyPointerMotionAbsolute', '(oa{sv}udd)', self.node, u*(w-1), v*(h-1))

    def button(self, button, pressed):
        self.notify('NotifyPointerButton', '(oa{sv}iu)', 272 if button == 1 else 273, int(pressed))

    def wheel(self, amount):
        self.notify('NotifyPointerAxisDiscrete', '(oa{sv}ui)', 0, amount)

    def key(self, name, shift):
        # Keysyms already encode case. Do not leave modifiers held on release.
        code = keysym(name.upper() if shift else name)
        self.notify('NotifyKeyboardKeysym', '(oa{sv}iu)', code, 1)
        self.notify('NotifyKeyboardKeysym', '(oa{sv}iu)', code, 0)


class Commands:
    def __init__(self, destination):
        self.sender = destination
        self.pending = bytearray()
        self.held = self.armed = False
        os.set_blocking(0, False)

    def release(self):
        if self.held:
            self.sender.button(1, False)
            self.held = False
        self.armed = False

    def handle(self, line):
        parts = line.split()
        if parts == ['reset']:
            self.release()
            return
        if len(parts) == 2 and parts[0] == 'key':
            key = parts[1]
            if not self.armed or self.held:
                return
            if key in KEYS:
                self.sender.key(KEYS[key], False)
            elif len(key) == 1 and key.isascii() and key.isalnum():
                self.sender.key(key.lower(), key.isupper())
            return
        if len(parts) not in (3, 4):
            raise ValueError('Invalid pointer command')
        action = parts[0]
        x, y = map(int, parts[1:3])
        if not min(x, y) >= 0 or max(x, y) > 65535:
            raise ValueError('Pointer outside display')
        if action == 'wheel' and len(parts) == 4 and 0 < abs(int(parts[3])) <= 5:
            self.sender.move(x/65535, y/65535)
            self.sender.wheel(int(parts[3]))
        elif action in ('down', 'move', 'up', 'right') and len(parts) == 3:
            self.sender.move(x/65535, y/65535)
            if action == 'down' and not self.held:
                self.held = self.armed = True
                self.sender.button(1, True)
            elif action == 'up' and self.held:
                self.sender.button(1, False)
                self.held = False
            elif action == 'right' and not self.held:
                self.sender.button(3, True)
                self.sender.button(3, False)
        else:
            raise ValueError('Unsupported input command')

    def drain(self, changed=lambda: False):
        try:
            block = os.read(0, 2048)
        except BlockingIOError:
            return
        if not block:
            self.release()
            raise EOFError('Control pipe closed')
        self.pending.extend(block)
        while b'\n' in self.pending:
            line, _, self.pending = self.pending.partition(b'\n')
            if len(line) > 48:
                raise ValueError('Overlong input command')
            if changed():
                raise PermissionError('Display changed during input')
            self.handle(line.decode('ascii'))
        if len(self.pending) > 48:
            raise ValueError('Overlong input command')


def input_geometry(caps):
    # videoscale uses the negotiated display aspect ratio, not always the
    # ratio of raw pixel counts (e.g. X11 advertises non-square pixels).
    width, height = caps.get_value('width'), caps.get_value('height')
    valid, n, d = caps.get_fraction('pixel-aspect-ratio')
    if not valid:
        n = d = 1
    if min(width, height, n, d) <= 0:
        raise ValueError('Missing source geometry')
    u, v = width*n, height*d
    scale = max(1, max(u, v)/65535)
    return (width, height), (max(1, round(u/scale)), max(1, round(v/scale)))


def input_grant(enabled):
    sys.stdout.buffer.write(struct.pack('>4sIII', b'INPT', 0, int(enabled), 0))
    sys.stdout.buffer.flush()


def expired(session, context, bus):
    # A Closed signal or error can arrive while try-pull-sample blocks. Drain
    # these again before accepting a returned frame or injecting a command.
    while context.iteration(False):
        pass
    return session.changed() or bool(bus.pop_filtered(Gst.MessageType.ERROR | Gst.MessageType.EOS))


def stream(session, source, width, height, par, fps, control, *, full_colour=False):
    # Native full-colour sessions convert to I420 in the encoder process only.
    # Keep all other sessions on the original lower-bandwidth I420 pipe.
    fmt, magic, length = (('BGR', b'BGR3', width*height*3) if full_colour else
                          ('I420', b'I420', width*height*3//2))
    previous = None
    rate = (f'videorate drop-only=true max-rate={fps}' if WAYLAND else
            f'video/x-raw,framerate={fps}/1')
    pipe = Gst.parse_launch(source + f' ! {rate} ! queue max-size-buffers=1 leaky=downstream '
        '! videoscale name=fit add-borders=true ! videoconvert ! '
        f'video/x-raw,format={fmt},width={width},height={height},pixel-aspect-ratio={par} '
        '! appsink name=samples sync=false drop=true max-buffers=1')
    sink = pipe.get_by_name('samples')
    input_pad = pipe.get_by_name('fit').get_static_pad('sink')
    messages = pipe.get_bus()
    context = GLib.MainContext.default()
    geometry = None
    pipe.set_state(Gst.State.PLAYING)
    try:
        while True:
            if expired(session, context, messages):
                return 1
            if control:
                try:
                    control.drain(lambda: expired(session, context, messages))
                except (GLib.Error, InputUnavailable):
                    # A rejected input call is not permission to retry it.
                    # Keep only the screen if the session itself is still live.
                    if session.changed():
                        return 1
                    try:
                        control.release()
                    except GLib.Error:
                        return 1  # Never leave a held button behind.
                    control = None
                    input_grant(False)
            sample = sink.emit('try-pull-sample', (12 if control else 100)*Gst.MSECOND)
            if sample is None:
                continue
            if expired(session, context, messages):
                return 1
            caps = input_pad.get_current_caps().get_structure(0)
            size, aspect = input_geometry(caps)
            if not WAYLAND:
                # ximagesrc can silently switch an out-of-range crop back to
                # the complete root window, sometimes with the same dimensions.
                grabber = pipe.get_by_name('capture')
                crop = tuple(grabber.get_property(k) for k in ('startx', 'starty', 'endx', 'endy'))
                if size != session.expected_size or crop != session.expected_crop:
                    return 3
            if not geometry:
                geometry = (size, aspect)
                sys.stdout.buffer.write(struct.pack('>4sIII', b'GEOM', 0, *aspect))
            elif geometry != (size, aspect):
                return 3
            buf = sample.get_buffer()
            ok, m = buf.map(Gst.MapFlags.READ)
            if not ok:
                continue
            try:
                # All panel profiles have tightly aligned planes. X11 may emit
                # the same pixels at every refresh; avoid piping those big copies.
                data = bytes(m.data) if full_colour else m.data
                if len(data) != length:
                    return 4
                if full_colour:
                    if data == previous:
                        continue
                    previous = data
                sys.stdout.buffer.write(struct.pack('>4sIII', magic, length, width, height))
                sys.stdout.buffer.write(data)
                sys.stdout.buffer.flush()
            finally:
                buf.unmap(m)
    finally:
        pipe.set_state(Gst.State.NULL)


def select_source(sources, key, mode, auto):
    target = next((s for s in sources if s['id'] == key), None)
    if (not target or (mode == 'extended' and not target['extended'])
            or mode not in ('mirror', 'extended') or (mode == 'mirror' and key == 'virtual')
            or (auto and (mode != 'extended' or not target['autoStart']))):
        raise PermissionError('Unavailable display source')
    return target


def run(args, stack):
    if WAYLAND:
        session = Portal()
        stack.callback(session.close)
        displays = portal_sources(session.kinds)
        can_control = session.control
        message = '开始时请在系统弹窗中选择屏幕。'
        input_message = ('开始时请允许系统共享键盘和鼠标。' if can_control else
                         '桌面需要支持 Remote Desktop 门户的鼠标和键盘回传。')
    else:
        session = XSession()
        stack.callback(session.close, session.display)
        try:
            initial = current_layout(session.monitors)
        except subprocess.CalledProcessError:
            if not session.monitors:
                raise
            # A newer X server may still have an older xrandr client.
            session.monitors = False
            initial = current_layout(False)
        fb, screens = initial
        displays = [s.describe() for s in screens if not re.fullmatch(r'DSC-[0-9a-f]{12}', s.name)]
        if session.monitors and extension(fb, 1024, 768):
            displays.append(dict(id='virtual', label='新建独立虚拟屏 · X11',
                                 virtual=True, extended=True, autoStart=True))
        can_control = session.xtest is not None
        message = '扩展时需要窗口管理器支持 XRandR 独立显示器。'
        input_message = ('回传只作用于当前共享会话。' if can_control else
                         '启用回传需安装 libXtst 并启用 XTEST。')
    if args == ['--list']:
        print(json.dumps(dict(sources=displays, input=can_control,
                              inputMessage=input_message, message=message)))
        return 0
    key, rate, _, profile, mode, control, auto, *options = args
    if options and (options != ['bgr24'] or profile != '3'):
        return 3
    if auto not in ('1', '0') or control not in ('1', '0'):
        return 3
    requested_input = control == '1'
    allow_input = requested_input and can_control
    select_source(displays, key, mode, auto == '1')
    width, height, par = {
        '0': (1920, 1080, '3/4'), '1': (1280, 960, '1/1'),
        '2': (1024, 768, '1/1'), '3': (2048, 1536, '1/1')
    }[profile]
    fps = max(1, min(60, int(rate)))
    if WAYLAND:
        source = session.open(4 if key == 'virtual' else 1, allow_input)
        destination = session if allow_input and session.size else None
    else:
        if key == 'virtual':
            target, expected = stack.enter_context(virtual_screen(initial, width, width*3//4))
        else:
            target, expected = next(s for s in screens if s.key == key), initial
        session.watch(expected)
        x, y, w, h = target.rect
        session.expected_size = w, h
        session.expected_crop = x, y, x+w-1, y+h-1
        source = (f'ximagesrc name=capture use-damage=false show-pointer=true startx={x} '
                  f'starty={y} endx={x+w-1} endy={y+h-1}')
        destination = XInput(session, target.rect) if allow_input else None
    commands = Commands(destination) if destination is not None else None
    if requested_input:
        input_grant(commands is not None)
    if commands:
        stack.callback(commands.release)
    return stream(session, source, width, height, par, fps, commands, full_colour=bool(options))


def main():
    global Gio, GLib, Gst
    # Parent death must release any held button and roll back our XRandR lease.
    def terminate(*_):
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        raise SystemExit(0)
    signal.signal(signal.SIGTERM, terminate)
    if ct.CDLL(None).prctl(1, signal.SIGTERM, 0, 0, 0) or os.getppid() == 1:
        return 1
    if not WAYLAND:
        ct.CDLL('libX11.so.6').XInitThreads()
    import gi
    gi.require_version('Gst', '1.0')
    gi.require_version('GstApp', '1.0')
    from gi.repository import Gio, GLib, Gst, GstApp  # noqa: F401
    Gst.init(None)
    factory = 'pipewiresrc' if WAYLAND else 'ximagesrc'
    for name in (factory, 'appsink', 'videoscale', 'videoconvert', 'videorate' if WAYLAND else 'capsfilter'):
        if not Gst.ElementFactory.find(name):
            return 2
    with ExitStack() as stack:
        return run(sys.argv[1:], stack)


if __name__ == '__main__':
    sys.exit(main())
