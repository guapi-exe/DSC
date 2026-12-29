"""Host-independent preflight checks. Never open a USB, network or capture session."""
import json
import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import component
import device_link


class ToolDiscovery(unittest.TestCase):
    def test_input_permission_is_user_triggered_and_scoped_to_the_capture_helper(self):
        from sender import portable
        sample = {'sources': [dict(id='primary', label='Main', extended=False, autoStart=False)]}
        out = portable.subprocess.CompletedProcess([], 0, stdout=json.dumps(sample).encode())
        with patch.object(sys, 'platform', 'darwin'), patch.object(component, 'resources', return_value=Path('bundle')), \
                patch.object(portable.subprocess, 'run', return_value=out) as run:
            component.display_probe()
            self.assertEqual(run.call_args.args[0], [str(Path('bundle/DSC-capture')), '--list'])
            self.assertEqual(run.call_count, 1)
            reply = component.execute({'operation': 'request-input-access', 'source': '/not/an/executable'})
            self.assertEqual(reply, {'requested': True})
            self.assertEqual(run.call_args.args[0], [str(Path('bundle/DSC-capture')), '--request-input'])
            self.assertEqual(run.call_count, 2)
            self.assertEqual(run.call_args.kwargs['stdin'], portable.subprocess.DEVNULL)

    def test_slow_display_helper_is_retryable_without_installing_a_driver(self):
        from sender import portable
        request = {'config': dict(source='mirror', displayId='primary', autoStart=False)}
        response = {'sources': [dict(id='primary', label='Main', extended=False, autoStart=False)]}
        answers = [portable.subprocess.TimeoutExpired(['capture', '--list'], 10),
                   portable.subprocess.CompletedProcess([], 0, stdout=json.dumps(response).encode())]
        with patch.object(sys, 'platform', 'linux'), patch.object(component, 'resources', return_value=Path('.')), \
                patch.object(portable.subprocess, 'run', side_effect=answers):
            first = component.probe(request)
            driver = next(d for d in first['dependencies'] if d['id'] == 'virtualDisplay')
            self.assertEqual(driver['status'], 'unknown')
            self.assertIn('重新检测', driver['message'])
            self.assertFalse(driver['repairable'])
            self.assertEqual(component.probe(request)['sources'], response['sources'])

    def test_only_absolute_sdk_and_prefer_bundle(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            bundled = root/'runtime/adb/adb'
            relocated = root/'sdk/platform-tools/adb'
            for platform in ('darwin', 'linux'):
                with patch.object(sys, 'platform', platform), patch.object(component, 'resources', return_value=root/'runtime'), \
                        patch.dict(os.environ, ANDROID_HOME=str(root/'sdk')), patch.object(os, 'access', return_value=True), \
                        patch.object(Path, 'is_file', lambda p: p == relocated):
                    self.assertEqual(component.adb_path(), relocated)
                    with patch.object(Path, 'is_file', lambda p: p in (relocated, bundled)):
                        self.assertEqual(component.adb_path(), bundled)
                    with patch.dict(os.environ, ANDROID_HOME='sdk'), patch.object(Path, 'is_file', lambda p: p == Path('sdk/platform-tools/adb')):
                        self.assertEqual(component.adb_path(), bundled)


    def test_unpacked_tools_are_discovered_without_a_login_shell(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for platform, tool in [('darwin', root/'platform-tools/adb'), ('linux', root/'platform-tools/adb'),
                                   ('linux', Path('/usr/lib/android-sdk/platform-tools/adb'))]:
                with self.subTest(platform=platform, tool=tool), patch.object(sys, 'platform', platform), \
                        patch.object(Path, 'home', return_value=root), patch.object(component, 'resources', return_value=root/'runtime'), \
                        patch.object(Path, 'is_file', lambda p: p == tool), patch.object(os, 'access', return_value=True):
                    self.assertEqual(component.adb_path(), tool)
                    with patch.object(os, 'access', return_value=False):
                        self.assertEqual(component.adb_path(), root/'runtime/adb/adb')


class PortableSetup(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name).resolve()
        self.config = dict(source='mirror', displayId='primary', autoStart=False,
                           transport='usb', codec='auto', fps=30)
        self.target = dict(deviceId='desk', token='private-token', address='192.168.1.2',
                           capabilities=['mode.wired', 'mode.wireless'])
        self.request = dict(config=self.config, device=self.target, stateRoot=str(self.root))
        self.display = dict(state='ready', setupAvailable=False, message='ok',
                            sources=[dict(id='primary', extended=False, autoStart=False)])
        self.mock(sys, 'platform', 'linux')
        self.mock(component, 'pairing_home', return_value=self.root)
        self.adb = self.mock(component, 'adb_path', return_value=Path(__file__))
        self.mock(component, 'display_probe', return_value=self.display)
        self.command = self.mock(device_link, 'adb_command')
        self.http = self.mock(device_link, 'http_json')
        self.auth = self.mock(component, 'http_json')
        self.provision = self.mock(component, 'prepare_pairing')

    def mock(self, obj, name, *args, **kwargs):
        p = patch.object(obj, name, *args, **kwargs)
        self.addCleanup(p.stop)
        return p.start()

    def test_revoked_capture_is_distinct_from_retryable_transport_failure(self):
        from sender import portable
        request = dict(self.request, nonce='dsc-test-0123456789',
                       journal=str(self.root / 'lease.json'), statusPath=str(self.root / 'status.json'),
                       resolved=dict(serial='DUMMY', transport='wifi'))
        self.mock(component, 'credentials_ready', return_value=True)
        run = self.mock(portable, 'run', side_effect=portable.CaptureClosed('共享已结束'))
        self.assertEqual(component.launch_sender(request), 23)
        self.assertFalse((self.root / 'lease.json').exists())
        request['statusPath'] = str(self.root / 'other.json')
        run.side_effect = ConnectionError('link down')
        with self.assertRaises(ConnectionError):
            component.launch_sender(request)

    def test_inaccessible_usb_reports_fixed_messages_and_no_user_data(self):
        for status, hint in [('no permissions (user private-account)', 'udev'),
                             ('unauthorized', '未授权'), ('offline', '离线')]:
            with self.subTest(status=status):
                self.command.return_value = 'List of devices attached\nprivate-serial\t' + status
                result = component.probe(self.request, prepare=True)
                self.assertEqual(result['readiness']['action'], 'check-usb')
                self.assertIn(hint, result['readiness']['message'])
                self.assertNotIn('private-', json.dumps(result))
        self.assertEqual(device_link.usb_serials(__file__), [])
        self.command.return_value = 'List of devices attached\n'
        self.assertEqual(component.probe(self.request)['readiness']['action'], 'connect-usb')
        self.provision.assert_not_called()
        self.http.assert_not_called()

    def test_missing_runtime_does_not_claim_cable_is_unplugged(self):
        self.adb.return_value = self.root/'missing'
        for platform in ('darwin', 'linux'):
            with patch.object(sys, 'platform', platform):
                result = component.probe(self.request)['readiness']
                self.assertEqual(result['action'], 'check-usb')
                self.assertIn('Platform-Tools', result['message'])
                self.assertIn('~/platform-tools', result['message'])
        self.command.assert_not_called()
        self.adb.return_value = Path(__file__)
        self.command.side_effect = OSError('private-detail')
        with self.assertRaises(device_link.SetupError) as error:
            component.prime_channel(self.request)
        self.assertEqual(error.exception.action, 'check-usb')
        self.assertNotIn('private-', str(error.exception))
        self.provision.assert_not_called()

    def test_unrelated_unauthorized_device_cannot_block_the_paired_screen(self):
        self.command.return_value = 'phone unauthorized\n192.168.1.9:5555 device\nscreen device'
        self.assertEqual(device_link.usb_serials(__file__, diagnose=True), ['screen'])

    def test_auto_falls_back_only_to_authenticated_previously_paired_wifi(self):
        self.adb.return_value = self.root/'missing'
        self.config['transport'] = 'auto'
        self.assertEqual(component.probe(self.request)['readiness']['action'], 'check-usb')
        self.http.assert_not_called()
        self.mock(component, 'paired_serial', return_value='screen')
        self.mock(component, 'credentials_ready', return_value=True)
        self.http.return_value = dict(ok=True, model='t113-s3', deviceId='different')
        self.assertFalse(component.probe(self.request)['readiness']['canStart'])
        self.auth.assert_not_called()
        self.http.return_value['deviceId'] = 'desk'
        result = component.probe(self.request)['readiness']
        self.assertTrue(result['canStart'])
        self.assertEqual(result['selectedTransport'], 'wifi')
        self.auth.assert_called_once_with('http://192.168.1.2:17832', '/v1/display', 'private-token')
        self.provision.assert_not_called()

    def test_missing_extended_screen_does_not_recommend_windows_driver(self):
        self.config.update(source='extended', displayId='42', autoStart=True)
        resolve = self.mock(component, 'resolve', return_value=dict(transport='usb', pairingReady=True))
        for platform in ('darwin', 'linux'):
            with patch.object(sys, 'platform', platform):
                self.display.update(state='ready', message='ok')
                result = component.probe(self.request, prepare=True)
                self.assertFalse(result['readiness']['canStart'])
                self.assertEqual(result['readiness']['action'], 'check-display')
                self.assertIn('已断开', result['readiness']['message'])
                self.assertFalse(result['dependencies'][1]['repairable'])
                resolve.assert_called_with(self.request, prepare=False)


if __name__ == '__main__':
    unittest.main()
