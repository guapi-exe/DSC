"""Sign inner Mach-O files, then check relocated senders without user I/O."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import runpy
import struct
import subprocess
import sys
import tempfile


stage = runpy.run_path(str(Path(__file__).with_name('stage-streaming.py')))
ROOT, HOST = stage['ROOT'], stage['HOST']
NATIVE = ROOT / 'desktop/src-tauri'
STAGED = ROOT / '.build' / ('streaming-' + HOST)
MACH = {bytes.fromhex(value) for value in ('cffaedfe', 'feedfacf', 'cafebabe', 'bebafeca', 'cafebabf', 'bfbafeca')}


def mach_files(folder):
    for path in sorted(folder.rglob('*')):
        if not path.is_file():
            continue
        with path.open('rb') as stream:
            if stream.read(4) in MACH:
                yield path


def sign_inner(folder, identity):
    if sys.platform != 'darwin' or not identity.startswith('Developer ID Application: '):
        raise ValueError('Developer ID signing requires a native Mac')
    stage['verify'](folder)
    # Tauri signs the app and sidecars. Resources/streaming is a self-contained
    # onedir runtime: every extension and dylib must have the same Team ID.
    paths = list(mach_files(folder))
    exe = folder / 'DSC-streaming'
    if exe not in paths or folder / '_internal/DSC-capture' not in paths:
        raise ValueError('Missing native macOS executable')
    for path in sorted(paths, key=lambda p: (p == exe, -len(p.parts))):
        subprocess.run(['codesign', '--force', '--sign', identity, '--options', 'runtime',
                        '--timestamp', path], check=True, timeout=90)
        subprocess.run(['codesign', '--verify', '--strict', path], check=True, timeout=30)
        details = subprocess.check_output(['codesign', '--display', '--verbose=4', path],
                                          text=True, stderr=subprocess.STDOUT, timeout=30)
        if ('Authority=' + identity not in details.splitlines() or 'Timestamp=' not in details
                or not any('flags=' in line and 'runtime' in line for line in details.splitlines())):
            raise ValueError('Missing Developer ID, timestamp or hardened runtime: ' + path.name)
    manifest = folder / 'component-manifest.json'
    data = json.loads(manifest.read_bytes())
    data['executableSha256'] = hashlib.sha256(exe.read_bytes()).hexdigest()
    manifest.write_text(json.dumps(data, indent=2) + '\n', encoding='utf-8')
    stage['verify'](folder)
    print('Verified signatures on', len(paths), 'native sender files')


def verify_linux_entry(folder, entry):
    root = folder.parents[3]
    if (folder != root/stage['LINUX_RUNTIME'].lstrip('/') or entry.parent.parent.parent != root/'usr/lib' or
            entry.parent.name != 'streaming' or entry.name != 'DSC-streaming' or
            entry.resolve(strict=True) != entry.absolute() or folder.resolve(strict=True) != folder.absolute() or
            not entry.is_file() or not os.access(entry, os.X_OK) or
            (os.name == 'posix' and entry.stat().st_mode & 0o6002) or
            entry.read_bytes() != stage['LINUX_ENTRY'].encode()):
        raise ValueError('Unexpected installed Linux sender launcher or runtime path')


def check_x11_frame(helper):
    for profile, options, tag, size in (('2', [], b'I420', (1024, 768)),
                                        ('3', ['bgr24'], b'BGR3', (2048, 1536))):
        check_x11_profile(helper, profile, options, tag, *size)


def check_x11_profile(helper, profile, options, expected, width, height):
    # Invoked inside a fresh xvfb-run display. Disable input and sound. Check
    # only framing and byte counts, never save or print the pixels.
    import signal
    signal.alarm(15)  # The parent also enforces an outer limit on xvfb-run.
    cmd = ['/usr/bin/python3', '-I', '-B', helper, 'primary', '5', '0', profile, 'mirror', '0', '0', *options]
    with subprocess.Popen(cmd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE) as process:
        try:
            tag, length, w, h = struct.unpack('>4sIII', process.stdout.read(16))
            if tag != b'GEOM' or length or not w or not h:
                raise ValueError('Missing native X11 capture geometry')
            header = struct.unpack('>4sIII', process.stdout.read(16))
            size = width * height * 3 // (2 if expected == b'I420' else 1)
            if header != (expected, size, width, height) or len(process.stdout.read(size)) != size:
                raise ValueError('Missing native X11 video frame')
        finally:
            process.terminate()
            try:
                process.wait(timeout=4)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
            signal.alarm(0)


def check_mac_packets(packets):
    # SCK surfaces can have a padded row stride. The reader expects packed BGRA
    # and the same stereo PCM for planar and interleaved floating point buffers.
    video = struct.pack('>4sIII', b'BGRA', 16, 2, 2) + bytes(range(1, 17))
    audio = struct.pack('>4sIII', b'PCM1', 16, 48000, 2) + struct.pack(
        '<8h', -32768, 32767, 16384, -8192, 0, 0, 32767, -32768)
    if packets != video * 2 + audio * 2:
        raise ValueError('Mac capture stride, PCM conversion or packet framing failed')


def smoke(folder, entry=None):
    if entry is not None:
        verify_linux_entry(folder, entry)
    stage['verify'](folder)
    command = [entry or folder/'DSC-streaming']
    env = {k: v for k, v in os.environ.items() if k not in ('LD_LIBRARY_PATH', 'LD_PRELOAD', 'PYTHONHOME', 'PYTHONPATH')}
    info = json.loads(subprocess.check_output(command + ['--self-test'], env=env, timeout=45))
    if not info.get('ok') or not info.get('ffmpegConversion'):
        raise ValueError('Codec self-test failed')
    if sys.platform == 'linux':
        env.pop('WAYLAND_DISPLAY', None)
        env['XDG_SESSION_TYPE'] = 'x11'
        subprocess.run(['/usr/bin/gst-inspect-1.0', 'pipewiresrc'], check=True, timeout=25,
                       stdout=subprocess.DEVNULL, env=env)
        # Enumeration alone cannot detect caps negotiation or stride errors.
        # Keep the complete pipeline under a timeout in an isolated X server.
        xvfb = ['/usr/bin/xvfb-run', '-a', '-s', '-screen 0 1280x960x24 -nolisten tcp']
        subprocess.run([*xvfb, sys.executable, '-I', '-B', '-c',
                        "import runpy,sys; runpy.run_path(sys.argv[1])['check_x11_frame'](sys.argv[2])",
                        Path(__file__).resolve(), folder/'_internal/linux_capture.py'],
                       check=True, timeout=25, stdin=subprocess.DEVNULL, env=env)
        command = [*xvfb, *command]
    else:
        helper = folder/'_internal/DSC-capture'
        check_mac_packets(subprocess.check_output([helper, '--test-wire'], env=env, timeout=15))
        # Headless macOS agents may have no displays. Listing cannot request access.
        displays = json.loads(subprocess.check_output([helper, '--list'], env=env, timeout=15))
        if not isinstance(displays.get('sources'), list):
            raise ValueError('Invalid native display list')
    request = {'operation': 'probe', 'config': {'source': 'mirror', 'displayId': 'primary', 'autoStart': False}}
    response = json.loads(subprocess.check_output(command + ['--request'], input=json.dumps(request).encode(),
                                                  env=env, timeout=30))
    if not response.get('ok') or response['readiness']['action'] != 'connect-device':
        raise ValueError('Offline sender probe failed')
    if sys.platform == 'linux' and not any(x['id'] == 'primary' for x in response['sources']):
        raise ValueError('Frozen sender did not detect the isolated Xvfb monitor')
    print('Native sender verified:', folder)


def single(folder, pattern):
    paths = list(folder.glob(pattern))
    if len(paths) != 1:
        raise ValueError(f'Expected one {pattern} in {folder}')
    return paths[0]


def installers(config):
    target = Path(os.environ.get('CARGO_TARGET_DIR', NATIVE/'target')).resolve()
    output = target/'release/bundle'
    name = config['productName']
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        if sys.platform == 'darwin':
            resources = Path(name + '.app')/'Contents/Resources/streaming'
            smoke(output/'macos'/resources)
            image = single(output/'dmg', '*.dmg')
            mount = root/'image'
            subprocess.run(['hdiutil', 'attach', '-readonly', '-nobrowse', '-noautoopen',
                            '-mountpoint', mount, image], check=True, timeout=120)
            try:
                smoke(mount/resources)
            finally:
                subprocess.run(['hdiutil', 'detach', mount], check=True, timeout=60)
            if config['bundle'].get('createUpdaterArtifacts'):
                archive = single(output/'macos', '*.app.tar.gz')
                subprocess.run(['tar', '-xzf', archive, '-C', root], check=True, timeout=120)
                smoke(root/resources)
        else:
            entry = Path('usr/lib')/name/'streaming/DSC-streaming'
            runtime = Path(stage['LINUX_RUNTIME'].lstrip('/'))
            deb = single(output/'deb', '*.deb')
            depends = subprocess.check_output(['dpkg-deb', '--field', deb, 'Depends'], text=True)
            installed = {dep.strip().split()[0] for dep in depends.split(',') if dep.strip()}
            missing = set(config['bundle']['linux']['deb']['depends']) - installed
            if missing:
                raise ValueError('Missing Debian dependencies: ' + ', '.join(sorted(missing)))
            subprocess.run(['dpkg-deb', '--extract', deb, root/'deb'], check=True, timeout=120)
            smoke(root/'deb'/runtime, root/'deb'/entry)
            image = single(output/'appimage', '*.AppImage')
            subprocess.run([image, '--appimage-extract'], cwd=root, check=True, timeout=180,
                           stdout=subprocess.DEVNULL)
            smoke(root/'squashfs-root'/runtime, root/'squashfs-root'/entry)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('task', choices=('staged', 'sign', 'installers'))
    parser.add_argument('--platform', default=HOST)
    parser.add_argument('--identity', default='')
    args = parser.parse_args()
    if sys.platform not in ('darwin', 'linux') or args.platform != HOST:
        raise SystemExit('Wrong native build host: ' + HOST)
    config = json.loads((NATIVE/'tauri.conf.json').read_bytes())
    bundle = config['bundle']
    resource = STAGED.name
    if sys.platform == 'linux':
        resource = stage['LINUX_WRAPPER']
        for package in ('appimage', 'deb'):
            if bundle['linux'][package]['files'] != {stage['LINUX_RUNTIME']: f'../../.build/{STAGED.name}'}:
                raise SystemExit('Missing native sender in ' + package)
    if bundle['resources'].get(f'../../.build/{resource}/') != 'streaming/':
        raise SystemExit('Native sender not staged in Tauri resources')
    if args.task == 'sign':
        sign_inner(STAGED, args.identity)
    elif args.task == 'staged':
        smoke(STAGED)
    else:
        installers(config)


if __name__ == '__main__':
    main()
