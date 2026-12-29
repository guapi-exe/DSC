"""Hardware-free tests of Unix sharing, authenticated input and display leases."""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import io
import json
from pathlib import Path
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import threading
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch

import linux_capture as linux
from sender import portable, portable_input as touch
from test_portable import temporary_identity


def packet(phase, seq=1, x=32000, y=32000, points=()):
    return (struct.pack('>4sBBHII', b'TCH2' if points else b'TCH1', phase, len(points), seq, x, y)
            + b''.join(struct.pack('>HHH', *p) for p in points))


@unittest.skipUnless(sys.platform == 'darwin', 'Requires macOS and the Xcode SDK')
class MacCaptureTests(unittest.TestCase):
    def test_native_helper_builds_without_private_imports_or_automatic_creation(self):
        from build_component import build_macos_capture
        with tempfile.TemporaryDirectory() as temp:
            helper = build_macos_capture(Path(temp))
            undefined = subprocess.check_output(['xcrun', 'nm', '-u', helper], text=True)
            self.assertNotIn('CGVirtualDisplay', undefined)
            info = json.loads(subprocess.check_output([helper, '--list'], timeout=5))
            for source in info['sources']:
                if source['id'] == 'virtual':
                    self.assertTrue(source['extended'])
                    self.assertFalse(source['autoStart'])
            # These must exit *before* any recording request or display creation.
            for mode, auto in [('mirror', '0'), ('extended', '1')]:
                result = subprocess.run([helper, 'virtual', '30', '0', '2', mode, '0', auto],
                                        capture_output=True, timeout=5, check=False)
                self.assertEqual((result.returncode, result.stdout), (3, b''))


class SelectionTests(unittest.TestCase):
    def test_wayland_virtual_requires_version_and_capability_without_prompting(self):
        for version, types, expected in [(2, 5, 1), (3, 3, 3), (6, 5, 5), (6, 0, 0)]:
            gio, screen, remote = Mock(), Mock(), Mock()
            gio.DBusProxy.new_sync.side_effect = [screen, remote]
            properties = {'version': version, 'AvailableSourceTypes': types}
            screen.get_cached_property.side_effect = lambda k: SimpleNamespace(unpack=lambda: properties[k])
            remote.get_cached_property.return_value.unpack.return_value = 3
            with patch.object(linux, 'Gio', gio, create=True):
                portal = linux.Portal()
                self.assertEqual(portal.kinds, expected)
                self.assertEqual(any(s['id'] == 'virtual' for s in linux.portal_sources(portal.kinds)),
                                 version >= 3 and bool(types & 4))
                screen.call_sync.assert_not_called()
                remote.call_sync.assert_not_called()

    def test_permission_probe_does_not_open_a_chooser_or_input(self):
        monitor = dict(id='primary', label='Monitor', extended=False, autoStart=False)
        extra = dict(id='234456', label='Projector', extended=True, autoStart=True)
        info = dict(sources=[monitor, extra], input=False, inputMessage='Permission required')
        with patch.object(portable.subprocess, 'run') as run:
            run.return_value.stdout = json.dumps(info).encode()
            display = portable.display_probe(Path('resources'))
            self.assertEqual(run.call_args.args[0][-1], '--list')
            self.assertEqual(run.call_args.kwargs['stdin'], portable.subprocess.DEVNULL)
        self.assertTrue(display['extendedDesktop'] and display['rotation'])
        self.assertFalse(display['input'])
        cfg = dict(source='extended', displayId=extra['id'], autoStart=True)
        self.assertIsNone(portable.source_error(display, cfg))
        self.assertIsNone(portable.source_error(display, dict(cfg, allowInput=True)))
        for options in (dict(displayId='primary'), dict(displayId='123'), dict(source='mirror'),
                        dict(displayId='12e3'), dict(allowInput=1), dict(displayId='4294967296')):
            self.assertTrue(portable.source_error(display, dict(cfg, **options)))
        for field in ('autoStart', 'extended'):
            with patch.dict(display['sources'][1], {field: False}):
                self.assertTrue(portable.source_error(display, cfg))

    def test_ambiguous_duplicate_or_unsafe_probe_does_not_become_ready(self):
        item = dict(id='primary', label='first', extended=False, autoStart=False)
        for sources in ([item, item], [dict(item, autoStart=True)], [dict(item, extended=True)],
                        [dict(item, id='virtual')], [dict(item, id='0')]):
            with patch.object(portable.subprocess, 'run') as run:
                run.return_value.stdout = json.dumps(dict(sources=sources)).encode()
                self.assertEqual(portable.display_probe(Path('.'))['state'], 'missing')

    def test_portal_checks_the_actual_selected_type_and_device_grants(self):
        self.assertEqual([s['id'] for s in linux.portal_sources(3)], ['primary'])
        self.assertEqual([s['id'] for s in linux.portal_sources(5)], ['primary', 'virtual'])
        with self.assertRaises(PermissionError):
            linux.select_source(linux.portal_sources(5), 'virtual', 'extended', True)
        info = dict(size=(1366, 768), source_type=4, **{'pipewire-serial': 1998})
        result = dict(streams=[(42, info)], devices=3)
        self.assertEqual(linux.portal_stream(result, 4, True), (42, (1366, 768), 1998))
        for partial in (dict(devices=2), dict(devices=1), dict(devices=0),
                        dict(streams=[(42, dict(info, size=(0, 0)))])):
            self.assertEqual(linux.portal_stream(dict(result, **partial), 4, True), (42, None, 1998))
        self.assertEqual(linux.portal_stream(result, 4, False), (42, None, 1998))
        for bad in (dict(streams=[]), dict(streams=result['streams']*2),
                    dict(streams=[(1, dict(info, source_type=1))]), dict(streams=[(1, {})])):
            with self.assertRaises(PermissionError):
                linux.portal_stream(dict(result, **bad), 4, True)
        # Older portals may omit source_type only when mirroring.
        self.assertEqual(linux.portal_stream({'streams': [(1, {})]}, 1, False), (1, None, 0))

    def test_wayland_only_opens_the_authorized_virtual_source_and_closes_its_session(self):
        portal = linux.Portal.__new__(linux.Portal)
        portal.remote, portal.proxy, portal.bus = Mock(), Mock(), Mock()
        portal.kinds, portal.control, portal.closed = 5, True, False
        portal.owner, portal.waiting = ':1.243', None
        portal.option = Mock(return_value=2)
        metadata = dict(source_type=4, size=(1280, 960), logical_size=(640, 480), **{'pipewire-serial': 191})
        portal.ask = Mock(side_effect=[{'session_handle': '/test/session'}, {}, {},
                                      {'streams': [(501, metadata)], 'devices': 3}])
        indexes, descriptors = Mock(), Mock()
        indexes.unpack.return_value, descriptors.get.return_value = (0,), 55
        portal.proxy.call_with_unix_fd_list_sync.return_value = indexes, descriptors
        glib, gio, gst = Mock(), Mock(), Mock()
        glib.Variant.side_effect = lambda kind, value: (kind, value)
        with patch.multiple(linux, create=True, GLib=glib, Gio=gio, Gst=gst):
            source = portal.open(4, True)
            self.assertIn('target-object=191', source)
            self.assertNotIn('path=501', source)
            self.assertEqual(portal.size, (640, 480))
            self.assertEqual([c.args[1] for c in portal.ask.call_args_list],
                             ['CreateSession', 'SelectDevices', 'SelectSources', 'Start'])
            select = portal.ask.call_args_list[2]
            self.assertEqual(select.args[0], portal.proxy)
            self.assertEqual(select.args[3], ('/test/session',))
            self.assertEqual(select.kwargs['types'], ('u', 4))
            self.assertEqual(select.kwargs['multiple'], ('b', False))
            self.assertEqual(portal.ask.call_args_list[3].args[0], portal.remote)
            portal.close()
            portal.close()
            self.assertEqual(portal.bus.call_sync.call_count, 1)
            self.assertEqual(portal.bus.call_sync.call_args.args[:4],
                             (portal.owner, '/test/session', 'org.freedesktop.portal.Session', 'Close'))

    def test_screen_only_without_pointer_grant_never_creates_a_control_pipe(self):
        for supports, granted in [(False, False), (True, False), (True, True)]:
            portal = Mock(kinds=1, control=supports, size=(800, 600) if granted else None)
            portal.open.return_value = 'authorized'
            with self.subTest(supports=supports, granted=granted), patch.object(linux, 'WAYLAND', True), \
                    patch.object(linux, 'Portal', return_value=portal), patch.object(linux, 'Commands') as commands, \
                    patch.object(linux, 'stream') as stream, patch.object(linux, 'input_grant') as report, ExitStack() as stack:
                linux.run(['primary', '24', '0', '2', 'mirror', '1', '0'], stack)
                portal.open.assert_called_once_with(1, supports)
                report.assert_called_once_with(granted)
                self.assertEqual(commands.called, granted)
                self.assertEqual(stream.call_args.args[-1], commands.return_value if granted else None)
            portal.close.assert_called_once()

    def test_pipewire_serial_cannot_be_downgraded_to_a_reused_node(self):
        source = Mock()
        source.find_property.return_value = None
        with self.assertRaises(PermissionError):
            linux.pipewire_source(source, 7, 42, 920012)
        self.assertIn('path=42', linux.pipewire_source(source, 7, 42, 0))
        source.find_property.return_value = object()
        text = linux.pipewire_source(source, 7, 42, 920012)
        self.assertIn('dont-reconnect=true', text)
        self.assertIn('on-disconnect=eos', text)
        self.assertNotIn('path=42', text)

    def test_revocation_while_sample_is_pending_discards_the_returned_frame(self):
        portal = linux.Portal.__new__(linux.Portal)
        portal.owner, portal.closed, portal.waiting = ':1.8', False, None
        portal.bus, portal.proxy = Mock(), Mock()
        portal.bus.is_closed.return_value = False
        portal.proxy.get_name_owner.return_value = portal.owner
        gst, glib = Mock(), Mock()
        gst.MessageType = SimpleNamespace(ERROR=1, EOS=2)
        gst.MSECOND = 1000000
        pipe = gst.parse_launch.return_value
        pipe.get_bus.return_value.pop_filtered.return_value = None
        sink, fit = Mock(), Mock()
        pipe.get_by_name.side_effect = [sink, fit]
        sink.emit.return_value = Mock()
        def poll(_):
            if sink.emit.called:
                portal.revoke()
            return False
        glib.MainContext.default.return_value.iteration.side_effect = poll
        with patch.multiple(linux, create=True, GLib=glib, Gst=gst, WAYLAND=True):
            self.assertEqual(linux.stream(portal, 'authorized', 1024, 768, '1/1', 30, None), 1)
        sink.emit.assert_called_once()
        sink.emit.return_value.get_buffer.assert_not_called()
        pipe.set_state.assert_called_with(gst.State.NULL)
        portal.closed = False
        portal.proxy.get_name_owner.return_value = ':1.17'
        self.assertTrue(portal.changed())

    def test_portal_uses_logical_display_coordinates_and_serialized_key_taps(self):
        portal = linux.Portal.__new__(linux.Portal)
        portal.node, portal.size = 42, (1366, 768)
        portal.notify = Mock()
        portal.move(1, 0)
        portal.key('a', True)
        portal.wheel(2)
        self.assertEqual(portal.notify.call_args_list, [
            call('NotifyPointerMotionAbsolute', '(oa{sv}udd)', 42, 1365, 0),
            call('NotifyKeyboardKeysym', '(oa{sv}iu)', 65, 1),
            call('NotifyKeyboardKeysym', '(oa{sv}iu)', 65, 0),
            call('NotifyPointerAxisDiscrete', '(oa{sv}ui)', 0, 2)])


class XRandRTests(unittest.TestCase):
    fb = (1920, 1080, 8192, 4096)
    base = [linux.Screen('eDP-1', (0, 0, 1920, 1080), 'primary', False, False)]

    def test_display_identity_changes_when_monitor_is_replaced_on_same_connector(self):
        def layout(serial, x=1920):
            edid = bytearray(128)
            edid[:8] = bytes.fromhex('00ffffffffffff00')
            edid[12] = serial
            edid[-1] = -sum(edid) % 256
            props = ('Screen 0: minimum 1 x 1, current 3840 x 1080, maximum 8192 x 4096\n'
                     'HDMI-1 connected 1920x1080+1920+0\n\tEDID: \n' +
                     ''.join('\t\t'+edid[i:i+16].hex()+'\n' for i in range(0, 128, 16)))
            monitors = ('Monitors: 2\n 0: +*eDP-1 1920/320x1080/180+0+0 eDP-1\n'
                        f' 1: +HDMI-1 1920/320x1080/180+{x}+0 HDMI-1\n')
            return linux.layout(props, monitors)[1][1]
        self.assertTrue(layout(4).auto)
        self.assertFalse(layout(0).auto)
        self.assertFalse(layout(4, x=0).extended)
        self.assertNotEqual(layout(4).key, layout(5).key)

    def test_ambiguous_primary_or_identical_displays_disable_auto_start(self):
        edid = bytearray(128)
        edid[:8] = bytes.fromhex('00ffffffffffff00')
        edid[12], edid[-1] = 17, (-sum(edid)-17) % 256
        line = ''.join('\t\t'+edid[i:i+16].hex()+'\n' for i in range(0,128,16))
        props = ('Screen 0: minimum 1 x 1, current 3840 x 1080, maximum 8192 x 4096\n'
                 'DP-1 connected 1920x1080+1920+0\n\tEDID: \n'+line)
        monitors = ('Monitors: 2\n 0: +eDP-1 1920x1080+0+0 eDP-1\n'
                    ' 1: +DP-1 1920x1080+1920+0 DP-1\n')
        self.assertFalse(linux.layout(props, monitors)[1][1].auto)
        primary = monitors.replace('+eDP-1', '+*eDP-1')
        self.assertTrue(linux.layout(props, primary)[1][1].auto)
        twins = props+'eDP-1 connected primary 1920x1080+0+0\n\tEDID: \n'+line
        self.assertFalse(linux.layout(twins, primary)[1][1].auto)

    def test_x11_pointer_must_reach_selected_monitor_before_click(self):
        device = linux.XInput.__new__(linux.XInput)
        device.d, device.rect = 10, (1920, 240, 1280, 960)
        device.conn = Mock(screen=0)
        device.conn.changed.return_value = False
        device.motion, device.position, device.button = Mock(return_value=1), Mock(), Mock()
        with patch.object(linux.os, 'set_blocking', create=True):
            commands = linux.Commands(device)
        device.position.return_value = (1919, 400, 0)
        with self.assertRaises(linux.InputUnavailable):
            commands.handle('down 65535 65535')
        device.motion.assert_called_once_with(10, 0, 3199, 1199, 0)
        device.button.assert_not_called()
        device.position.return_value = (1920, 240, 0)
        commands.handle('down 0 0')
        device.button.assert_called_once_with(1, True)
        commands.release()
        device.button.assert_called_with(1, False)

    def test_source_pixel_aspect_controls_letterboxing_and_touch_bounds(self):
        caps = Mock()
        caps.get_value.side_effect = {'width':1920, 'height':1080}.__getitem__
        for par, first in [((True,3,4), (0, 0)), ((True,1,1), None), ((False,0,0), None)]:
            caps.get_fraction.return_value = par
            raw, geometry = linux.input_geometry(caps)
            self.assertEqual(raw, (1920,1080))
            self.assertEqual(touch.project(0, 0, geometry), first)
            self.assertEqual(touch.project(32768,32768,geometry), (32768,32768))

    def test_old_randr_lists_only_bounded_connected_displays(self):
        props = ('Screen 0: minimum 1 x 1, current 3000 x 1920, maximum 8192 x 8192\n'
                 'eDP-1 connected primary 1920x1080+0+0 (normal)\n'
                 'HDMI-1 connected 1080x1920+1920+0 left (normal)\n'
                 'DP-1 disconnected (normal)\nDP-2 connected (normal)')
        with patch.object(linux, 'randr', return_value=props) as query:
            _, active = linux.current_layout(False)
            self.assertEqual([s.rect for s in active], [(0, 0, 1920, 1080), (1920, 0, 1080, 1920)])
            self.assertFalse(active[1].auto)
            query.assert_called_once_with('--props')

    def test_right_then_below_and_no_room(self):
        self.assertEqual(linux.extension(self.fb, 1280, 960), ((1920, 0, 1280, 960), (3200, 1080)))
        self.assertEqual(linux.extension((1920, 1080, 2048, 2048), 1280, 960), ((0, 1080, 1280, 960), (1920, 2040)))
        self.assertIsNone(linux.extension((1920, 1080, 2048, 1536), 1024, 768))

    def test_lease_is_rolled_back_even_if_capture_raises_but_dock_is_preserved(self):
        for docked in (True, False):
            initial = self.fb, self.base
            grown = (3200, 1080, *self.fb[2:])
            monitor = linux.Screen('DSC-123456789abc', (1920, 0, 1280, 960), '9', True, False)
            extra = linux.Screen('HDMI-2', monitor.rect, '10', True, True)
            after = self.base+[extra] if docked else self.base
            states = [initial, (grown, self.base+[monitor]), (grown, after+[monitor]), (grown, after)]
            with patch.object(linux, 'current_layout', side_effect=states), patch.object(linux, 'randr') as run, \
                    patch.object(linux.uuid, 'uuid4', return_value=SimpleNamespace(hex='123456789abcde')):
                with self.assertRaisesRegex(ValueError, 'test failure'):
                    with linux.virtual_screen(initial, 1280, 960) as (selected, _):
                        self.assertEqual(selected, monitor)
                        raise ValueError('test failure')
                self.assertIn(call('--delmonitor', monitor.name), run.call_args_list)
                self.assertEqual(call('--fb', '1920x1080') in run.call_args_list, not docked)

    def test_rejected_virtual_output_does_not_capture_the_primary(self):
        initial = self.fb, self.base
        grown = (3200, 1080, *self.fb[2:]), self.base
        with patch.object(linux, 'current_layout', side_effect=[initial, grown, grown]), \
                patch.object(linux, 'randr') as run:
            with self.assertRaises(ValueError):
                with linux.virtual_screen(initial, 1280, 960):
                    self.fail('Never fall back to a physical monitor')
            self.assertEqual(run.call_args, call('--fb', '1920x1080'))


class GestureTests(unittest.TestCase):
    def setUp(self):
        self.send, self.keyboard = Mock(), touch.Keyboard()
        self.gesture = touch.Gestures(self.send, (1600, 900), self.keyboard)

    def test_letterbox_and_existing_receiver_rotation(self):
        self.assertIsNone(touch.project(30000, 0, (1920, 1080)))
        self.assertIsNone(touch.project(2000, 20000, (1080, 1920)))
        self.assertEqual(touch.project(0, 65535, (1024, 768)), (0, 65535))
        self.assertEqual(touch.project(32768, 32768, (1920, 1080)), (32768, 32768))
        self.gesture.event(1, 32000, 0, [])
        self.gesture.event(3, 32000, 32000, [])
        self.send.assert_not_called()

    def test_single_tap_drag_and_cancel(self):
        g = self.gesture.event
        g(1, 32768, 32768, [])
        g(3, 32768, 32768, [])
        g(1, 32768, 32768, [])
        g(2, 40000, 32768, [])
        g(4, 40000, 32768, [])
        g(3, 40000, 32768, [])
        self.assertEqual(self.send.call_args_list, [call('down', 32768, 32768), call('up', 32768, 32768),
                                                    call('down', 32768, 32768), call('move', 40000, 32768), call('reset')])

    def test_two_finger_scroll_does_not_click_or_drag(self):
        g = self.gesture.event
        for move in (False, True):
            g(1, 0, 0, [(3, 32768, 32768)])
            g(2, 0, 0, [(3, 32768, 32768), (2, 35000, 32768)])
            if move:
                g(2, 0, 0, [(2, 35000, 29000), (3, 32768, 29000)])
            g(2, 0, 0, [(2, 35000, 29000)])
            g(3, 35000, 29000, [])
        self.assertEqual(self.send.call_args_list, [call('right', 32768, 32768), call('wheel', 32768, 32768, 2)])

    def test_keyboard_is_not_a_desktop_click(self):
        g = self.gesture.event
        g(1, 65000, 32000, [])
        g(2, 58000, 32000, [])
        g(3, 57000, 32000, [])
        self.assertTrue(self.keyboard.open)
        for x, y in [(2400, 56800), (3100, 46400), (3100, 46400), (63000, 62300)]:
            g(1, x, y, [])
            g(3, x, y, [])
        self.assertFalse(self.keyboard.open)
        self.assertEqual(self.send.call_args_list, [call('key', 'Q'), call('key', 'q')])

    def test_static_surface_and_all_keyboard_profiles(self):
        import numpy as np
        for width, height in portable.SIZES:
            yuv = bytes([110])*(width*height*3//2)
            frame = portable.frame_for_panel((yuv, width, height), (width, height), False)
            self.keyboard.show(True)
            image = self.keyboard.compose(frame, False).to_ndarray()
            flipped = self.keyboard.compose(frame, True).to_ndarray()
            self.assertEqual(int(image[:height].max()), 229)
            np.testing.assert_array_equal(image[:height, :], flipped[height-1::-1, ::-1])
            self.keyboard.show(False)
            self.assertEqual(self.keyboard.compose(frame, False).to_ndarray().tobytes(), yuv)

    def test_linux_keys_are_allowed_only_after_a_click_and_release_after_disconnect(self):
        sender = Mock()
        with patch.object(linux.os, 'set_blocking', create=True):
            native = linux.Commands(sender)
        native.handle('key a')
        sender.key.assert_not_called()
        native.handle('down 100 250')
        native.handle('up 100 250')
        native.handle('key A')
        native.handle('key F12')
        native.handle('down 345 210')
        with patch.object(linux.os, 'read', return_value=b''), self.assertRaises(EOFError):
            native.drain()
        native.handle('key DEL')
        sender.key.assert_called_once_with('a', True)
        self.assertEqual(sender.button.call_args_list, [call(1, True), call(1, False)]*2)


class ControlTests(unittest.TestCase):
    def test_fragmented_and_coalesced_touch_sequence_including_wrap(self):
        packets = touch.Packets()
        a = packet(1, seq=65535, points=[(3, 25, 100)])
        b = packet(2, seq=0, points=[(3, 25, 200), (2, 25, 430)])
        c = packet(3, seq=1)
        self.assertEqual(list(packets.feed(a[:10])), [])
        self.assertEqual(list(packets.feed(a[10:]+b[:-1])), [(1, 32000, 32000, [(3, 25, 100)])])
        self.assertEqual(list(packets.feed(b[-1:]+c)), [(2, 32000, 32000, [(3, 25, 200), (2, 25, 430)]),
                                                      (3, 32000, 32000, [])])
        for bad in (packet(0, 4), packet(1, 2, points=[(3, 25, 200), (3, 25, 430)]),
                    packet(2, 2, x=65536), packet(7, 2)):
            with self.assertRaises(ConnectionError):
                list(packets.feed(bad))
            packets.pending.clear()

    def test_input_requires_both_user_request_and_current_helper_grant(self):
        header = portable.HEADER.pack
        allow = header(b'INPT', 0, 1, 0)
        deny = header(b'INPT', 0, 0, 0)
        geom = header(b'GEOM', 0, 2, 2)
        picture = header(b'BGRA', 16, 2, 2) + bytes(16)
        for opt_in, grants, expected in [(False, allow+geom, False), (True, geom, False),
                (True, allow+geom, True), (True, deny+allow+geom, False),
                (True, allow+geom+deny+allow, False), (True, geom+allow, False)]:
            with self.subTest(requested=opt_in, grants=grants):
                cap = portable.Capture.__new__(portable.Capture)
                cap.process = SimpleNamespace(stdout=io.BytesIO(grants+picture))
                cap.geometry = cap.frame = None
                cap.wake = threading.Condition()
                cap.input_requested, cap.input_allowed = opt_in, False
                cap._reader()
                self.assertEqual(cap.input_allowed, expected)
                self.assertEqual(cap.frame, (bytes(16), 2, 2))

    def test_input_needs_fresh_video_and_does_not_retry_certificate_failures(self):
        ack = SimpleNamespace(state='starting', last_frame=None)
        capture = SimpleNamespace(geometry=(1280, 960), closed=False, input_allowed=True)
        worker = touch.PortableInput(Path('.'), lambda: None, capture, ack)
        self.assertFalse(worker._current())
        ack.state, ack.last_frame = 'receiving', time.monotonic()-3
        self.assertFalse(worker._current())
        worker.still_ack = time.monotonic()
        self.assertTrue(worker._current())  # resume keyframe may still be in flight
        capture.input_allowed = False
        self.assertFalse(worker._current())
        capture.input_allowed = True
        worker.still_ack -= 3
        self.assertFalse(worker._current())
        ack.last_frame = time.monotonic()
        self.assertTrue(worker._current())
        capture.input_allowed = False
        self.assertFalse(worker._current())
        capture.input_allowed = True
        with patch.object(touch, 'paired_control', side_effect=ssl.SSLError('Identity mismatch')) as connect:
            with self.assertRaises(ssl.SSLError):
                worker._open()
            self.assertEqual(connect.call_count, 1)
        with patch.object(touch, 'paired_control', side_effect=[touch.PeerClosedDuringNegotiation(), 'legacy']) as connect:
            self.assertEqual(worker._open(), 'legacy')
            self.assertEqual([c.args[2] for c in connect.call_args_list], [b'TCH2\0', b'TCH1\0'])

    def test_authenticated_loopback_and_identity_mismatch(self):
        with tempfile.TemporaryDirectory() as d, ThreadPoolExecutor(1) as executor:
            root = Path(d)
            temporary_identity(root)
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.load_cert_chain(root/'host.crt', root/'host.key')
            ctx.load_verify_locations(root/'ca.pem')
            ctx.verify_mode = ssl.CERT_REQUIRED
            # Avoid racing TLS 1.3 post-handshake tickets with the intentional
            # immediate close on a pin mismatch (WSAECONNABORTED on Windows).
            ctx.num_tickets = 0
            for valid in (True, False):
                with self.subTest(pinned=valid), socket.socket() as server:
                    if not valid:
                        (root/'server.sha256').write_text('0'*64)
                    server.bind(('127.0.0.1', 0))
                    server.listen(1)
                    server.settimeout(4)

                    def receiver():
                        with server.accept()[0] as connection, ctx.wrap_socket(connection, server_side=True) as sock:
                            sock.settimeout(3)
                            if not valid:
                                self.assertFalse(sock.recv(5))
                                return
                            self.assertEqual(portable.exact(sock, 5), b'TCH2\0')
                            sock.sendall(b'TA')
                            sock.sendall(b'K2'+packet(1, 1, 400, 500, [(5, 400, 500)])+packet(3, 2, 400, 500))

                    future = executor.submit(receiver)
                    ack = SimpleNamespace(state='receiving', last_frame=time.monotonic())
                    capture = SimpleNamespace(geometry=(1024, 768), closed=False, input_allowed=True, send_input=Mock())
                    worker = touch.PortableInput(root, server.getsockname, capture, ack)
                    if valid:
                        with worker._open() as sock, self.assertRaises(ConnectionError):
                            worker._receive(sock)
                        self.assertEqual(capture.send_input.call_args_list,
                                         [call('down', 400, 500), call('up', 400, 500)])
                    else:
                        with self.assertRaises(ssl.SSLError):
                            worker._open()
                        capture.send_input.assert_not_called()
                    future.result(4)


if __name__ == '__main__':
    unittest.main()
