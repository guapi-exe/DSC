"""Regression checks for sender ingestion. No Internet access or deployment."""
import hashlib
import io
import os
import json
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

stage = runpy.run_path(str(Path(__file__).with_name('stage-streaming.py')))


class Staging(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.exe = self.root/('DSC-streaming.exe' if sys.platform == 'win32' else 'DSC-streaming')
        self.exe.write_bytes(b'test')
        self.exe.chmod(0o755)
        self.helpers = self.root/'_internal'
        self.helpers.mkdir()
        for name in ('DSC-capture', 'linux_capture.py'):
            (self.helpers/name).write_bytes(b'helper')
            (self.helpers/name).chmod(0o755)
        self.meta = self.root/'component-manifest.json'
        self.manifest = dict(schemaVersion=1, component='DSC-streaming', platform=sys.platform,
                             architecture=stage['MACHINE'], executableSha256=hashlib.sha256(b'test').hexdigest())
        self.meta.write_text(json.dumps(self.manifest))

    def test_identity(self):
        stage['verify'](self.root)
        for key in ('platform', 'architecture', 'executableSha256'):
            self.meta.write_text(json.dumps({**self.manifest, key: 'wrong'}))
            with self.subTest(key), self.assertRaises(ValueError):
                stage['verify'](self.root)

    def test_unix_without_sender_never_produces_an_empty_installer(self):
        for platform in ('darwin', 'linux'):
            with self.subTest(platform=platform), patch.object(sys, 'platform', platform), \
                    patch.object(sys, 'argv', ['stage-streaming.py']), \
                    patch.dict(os.environ, DSC_STREAMING_RUNTIMES='', DSC_REQUIRE_STREAMING='0'), \
                    self.assertRaisesRegex(SystemExit, 'No sender provisioned'):
                stage['main']()

    def test_unix_cannot_use_an_external_runtime(self):
        configured = json.dumps({stage['HOST']: {'url': 'https://example.invalid/asset.zip'}})
        with patch.object(sys, 'platform', 'linux'), patch.object(sys, 'argv', ['stage-streaming.py']), \
                patch.dict(os.environ, DSC_STREAMING_RUNTIMES=configured), \
                self.assertRaisesRegex(SystemExit, 'use --local'):
            stage['main']()

    def test_unix_requires_the_correct_capture_helper(self):
        (self.root/'DSC-streaming').write_bytes(b'test')
        (self.root/'DSC-streaming').chmod(0o755)
        for platform, helper in [('linux', 'linux_capture.py'), ('darwin', 'DSC-capture')]:
            self.meta.write_text(json.dumps({**self.manifest, 'platform': platform}))
            with self.subTest(platform=platform), patch.object(sys, 'platform', platform):
                stage['verify'](self.root)
                (self.helpers/helper).unlink()
                with self.assertRaisesRegex(ValueError, 'Capture helper'):
                    stage['verify'](self.root)

    def test_mac_signs_nested_code_before_refreshing_the_executable_hash(self):
        check = runpy.run_path(str(Path(__file__).with_name('verify-unix-streaming.py')))
        identity = 'Developer ID Application: Example (ABCDEFGHIJ)'
        signed = []
        exe, helper = self.root/'DSC-streaming', self.helpers/'DSC-capture'
        lib = self.helpers/'codec.so'
        for path in (exe, helper, lib):
            path.write_bytes(bytes.fromhex('cffaedfe') + b'unsigned')
            path.chmod(0o755)
        digest = hashlib.sha256(exe.read_bytes()).hexdigest()
        self.meta.write_text(json.dumps({**self.manifest, 'platform': 'darwin', 'executableSha256': digest}))

        def codesign(args, **kw):
            if '--sign' in args:
                self.assertIn('--timestamp', args)
                self.assertIn('runtime', args)
                signed.append(args[-1])
                args[-1].write_bytes(args[-1].read_bytes() + b'signed')

        description = f'Authority={identity}\nTeamIdentifier=ABCDEFGHIJ\nTimestamp=Dec 1\nflags=0x10000(runtime)'
        with patch.object(sys, 'platform', 'darwin'), patch('subprocess.run', side_effect=codesign), \
                patch('subprocess.check_output', return_value=description):
            check['sign_inner'](self.root, identity)
            self.assertEqual(set(signed), {exe, helper, lib})
            self.assertEqual(signed[-1], exe)
            self.assertNotEqual(json.loads(self.meta.read_bytes())['executableSha256'], digest)
            stage['verify'](self.root)

    def test_rejects_device_state(self):
        (self.root/'host.key').write_text('fixture')
        with self.assertRaises(ValueError):
            stage['verify'](self.root)

    def test_download_hash(self):
        response = io.BytesIO(b'wrong download')
        response.url = 'https://example.invalid/asset.zip'
        with patch('urllib.request.urlopen', return_value=response), self.assertRaisesRegex(ValueError, 'checksum mismatch'):
            stage['download']({'url':response.url, 'sha256':'0'*64}, self.root/'asset.zip')

    def test_linux_mount_layout_preserves_the_supervisor_path(self):
        bundle = {'resources': {'cards': 'cards/', 'old': 'streaming/'},
                  'linux': {'deb': {'depends': ['adb']}}}
        stage['map_resources'](bundle, self.root/'runtime', 'linux')
        self.assertEqual(bundle['resources']['cards'], 'cards/')
        self.assertNotIn('old', bundle['resources'])
        self.assertEqual(bundle['linux']['deb']['depends'], ['adb'])
        for target in ('deb', 'appimage'):
            self.assertEqual(bundle['linux'][target]['files']['/usr/libexec/DSC/streaming'], '../../.build/runtime')
        if os.name == 'posix':
            mount = self.root/'mounted package'
            folder = mount/'usr/lib/DSC/streaming'
            shutil.copytree(self.root/stage['LINUX_WRAPPER'], folder)
            binary = mount/'usr/libexec/DSC/streaming/DSC-streaming'
            binary.parent.mkdir(parents=True)
            binary.write_text('#!/bin/sh\ncat\nprintf "%s" "$1"\n')
            binary.chmod(0o755)
            result = subprocess.check_output([folder/'DSC-streaming', 'a b'], input=b'input:')
            self.assertEqual(result, b'input:a b')

    def test_conflicting_installation_targets_are_rejected(self):
        for value in ('/usr/bin/adb', '../libexec/DSC', 'streaming/DSC-streaming', 'a/../../etc'):
            with self.subTest(value=value), self.assertRaisesRegex(ValueError, 'Tauri resource'):
                stage['map_resources']({'resources': {'other': value}}, self.root/'runtime', 'linux')
        for target in ('deb', 'appimage'):
            bundle = {'resources': {}, 'linux': {target: {'files': {'/usr/bin/adb': 'override'}}}}
            with self.subTest(target=target), self.assertRaisesRegex(ValueError, 'system file mapping'):
                stage['map_resources'](bundle, self.root/'runtime', 'linux')

    def test_modified_linux_launcher_rejected_before_running(self):
        check = runpy.run_path(str(Path(__file__).with_name('verify-unix-streaming.py')))
        mount = self.root.resolve()/'test package'
        runtime = mount/'usr/libexec/DSC/streaming'
        runtime.mkdir(parents=True)
        entry = mount/'usr/lib/DSC/streaming/DSC-streaming'
        entry.parent.mkdir(parents=True)
        entry.write_bytes(stage['LINUX_ENTRY'].encode())
        entry.chmod(0o755)
        check['verify_linux_entry'](runtime, entry)
        entry.write_bytes(b'not a valid launcher')
        with self.assertRaisesRegex(ValueError, 'launcher'), patch('subprocess.check_output') as run:
            check['smoke'](runtime, entry)
        run.assert_not_called()

    def test_invalid_paths(self):
        for index, path in enumerate(('../escape', '/root', 'a\\..\\b', 'c:/entry', 'streaming./x', 'file:stream')):
            archive = self.root/f'{index}.zip'
            with zipfile.ZipFile(archive, 'x') as z:
                z.writestr(path, b'no')
            with self.subTest(path), self.assertRaises(ValueError):
                stage['extract'](archive, self.root/'unpack')
        self.assertFalse((self.root/'escape').exists())


if __name__ == '__main__':
    unittest.main()
