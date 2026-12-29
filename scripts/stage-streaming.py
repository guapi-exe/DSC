"""Stage a native sender in the release workspace; never embed credentials or local source paths."""
import argparse
import hashlib
import json
import os
import platform
from pathlib import Path, PurePosixPath
import shutil
import stat
import sys
import urllib.parse
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
MACHINE = {'amd64': 'x86_64', 'aarch64': 'arm64'}.get(platform.machine().lower(), platform.machine().lower())
HOST = ('windows' if sys.platform == 'win32' else sys.platform) + '-' + ('aarch64' if MACHINE == 'arm64' else MACHINE)
LIMIT = 512 * 1024 * 1024


def download(source, output):
    url = urllib.parse.urlparse(source['url'])
    if url.scheme != 'https' or url.username or url.password or not url.hostname:
        raise ValueError('Expected HTTPS sender URL')
    digest = hashlib.sha256()
    with urllib.request.urlopen(source['url'], timeout=60) as response, output.open('xb') as archive:
        if urllib.parse.urlparse(response.url).scheme != 'https':
            raise ValueError('Expected HTTPS sender URL')
        while chunk := response.read(1024*1024):
            if archive.tell() + len(chunk) > LIMIT:
                raise ValueError('Sender archive too large')
            digest.update(chunk)
            archive.write(chunk)
    if digest.hexdigest() != source['sha256']:
        raise ValueError('Sender checksum mismatch')


def extract(archive, target):
    with zipfile.ZipFile(archive) as z:
        if len(z.infolist()) > 16000 or sum(i.file_size for i in z.infolist()) > LIMIT:
            raise ValueError('Sender uncompressed size exceeded')
        for i in z.infolist():
            parts = i.filename.rstrip('/').split('/')
            mode = i.external_attr >> 16
            if (not all(p and p not in ('.','..') and not p.endswith(('.', ' ')) for p in parts)
                    or any(c in i.filename for c in ('\\',':','\0')) or stat.S_ISLNK(mode)):
                raise ValueError('Unexpected archive path')
            if i.is_dir():
                continue
            path = target.joinpath(*parts)
            path.parent.mkdir(parents=True, exist_ok=True)
            with z.open(i) as src, path.open('xb') as dest:
                shutil.copyfileobj(src, dest)
            if mode & 0o111:
                path.chmod(0o755)


def verify(directory):
    if directory.is_symlink() or not directory.is_dir():
        raise ValueError('Unexpected sender directory')
    for path in directory.rglob('*'):
        mode = path.lstat().st_mode
        if (not (stat.S_ISREG(mode) or stat.S_ISDIR(mode)) or
                (os.name == 'posix' and mode & (stat.S_IWOTH | stat.S_ISUID | stat.S_ISGID)) or
                path.suffix.lower() in ('.key', '.pfx', '.p12', '.p8', '.jks', '.keystore', '.keychain-db', '.log') or
                path.name.lower() in ('host.crt', 'board.crt', 'ca.pem', 'host.pem', 'peer.sha256',
                                       'server.sha256', 'streaming-devices.json')):
            raise ValueError('Unexpected private file, permission or symbolic link: '
                             f'{path.relative_to(directory)} ({stat.filemode(mode)})')
    data = json.loads((directory/'component-manifest.json').read_bytes())
    arch = data['architecture'].lower()
    arch = {'amd64':'x86_64', 'aarch64':'arm64'}.get(arch, arch)
    if (data['component'] != 'DSC-streaming' or data['schemaVersion'] != 1 or
            data['platform'] != sys.platform or arch != MACHINE):
        raise ValueError('Wrong native sender for ' + HOST)
    exe = directory/('DSC-streaming.exe' if sys.platform=='win32' else 'DSC-streaming')
    if not exe.is_file() or not os.access(exe, os.X_OK) or hashlib.sha256(exe.read_bytes()).hexdigest() != data['executableSha256']:
        raise ValueError('Invalid native sender')
    if sys.platform in ('darwin', 'linux'):
        helper = directory/'_internal'/('DSC-capture' if sys.platform == 'darwin' else 'linux_capture.py')
        if not helper.is_file() or not os.access(helper, os.X_OK if sys.platform == 'darwin' else os.R_OK):
            raise ValueError('Capture helper missing or inaccessible for ' + HOST)


LINUX_RUNTIME = '/usr/libexec/DSC/streaming'
LINUX_WRAPPER = 'streaming-linux-launcher'
LINUX_ENTRY = '#!/bin/sh\nexec "${0%/*}/../../../libexec/DSC/streaming/DSC-streaming" "$@"\n'


def map_resources(bundle, out, host):
    resources = bundle['resources']
    for old in [key for key, value in resources.items() if value == 'streaming/']:
        del resources[old]
    for value in resources.values():
        dest = PurePosixPath(value)
        if (not dest.parts or dest.is_absolute() or '..' in dest.parts or '\\' in value or
                dest.parts[0].casefold() == 'streaming'):
            raise ValueError('Unsafe or conflicting Tauri resource: ' + value)
    if host == 'linux':
        # linuxdeploy recursively rewrites ELF RPATHs in usr/lib. Keep the
        # frozen runtime intact in libexec; use exec to preserve the PID,
        # signal handling and the Rust supervisor's existing RPC path.
        for package in ('appimage', 'deb'):
            options = bundle.setdefault('linux', {}).setdefault(package, {})
            mapping = options.setdefault('files', {})
            # This project has no other system-file mappings. Do not allow a
            # resource or user-supplied path to become an installation target.
            expected = {LINUX_RUNTIME: f'../../.build/{out.name}'}
            if mapping and mapping != expected:
                raise ValueError('Unexpected system file mapping in ' + package)
            mapping.update(expected)
        launcher = out.parent / LINUX_WRAPPER
        launcher.mkdir()
        entry = launcher/'DSC-streaming'
        entry.write_bytes(LINUX_ENTRY.encode())
        entry.chmod(0o755)
        out = launcher
    resources[f'../../.build/{out.name}/'] = 'streaming/'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--local',type=Path,help='Trusted native onedir build')
    parser.add_argument('--verify-only',action='store_true')
    args = parser.parse_args()
    # On Unix the runner builds a reviewed local component for its own ABI.
    # Never let a stale Windows ZIP configuration replace or suppress it.
    if sys.platform != 'win32' and not args.local:
        raise SystemExit('No sender provisioned for ' + HOST + ': use --local with the native build')
    entries = {} if args.local else json.loads(os.getenv('DSC_STREAMING_RUNTIMES') or '{}')
    if not args.local and HOST not in entries:
        if os.getenv('DSC_REQUIRE_STREAMING') == '1':
            raise SystemExit('No sender provisioned for ' + HOST)
        print('Management edition: no sender provisioned for ' + HOST)
        return
    native = ROOT/'desktop/src-tauri'
    conf = native/'tauri.conf.json'
    out = ROOT/'.build'/('streaming-' + HOST)
    if out.parent.is_symlink() or conf.is_symlink():
        raise ValueError('Unexpected symbolic link in staging paths')
    if args.local:
        local = args.local.absolute()
        verify(local)
        if not args.verify_only:
            shutil.copytree(local,out)
    else:
        out.mkdir(exist_ok=False,parents=True)
        archive = out.with_suffix('.zip')
        download(entries[HOST],archive)
        extract(archive,out)
        verify(out)
    if not args.verify_only:
        config = json.loads(conf.read_bytes())
        map_resources(config['bundle'], out, sys.platform)
        conf.write_text(json.dumps(config,ensure_ascii=False,indent=2)+'\n',encoding='utf8')
    print('Verified native sender for ' + HOST)


if __name__ == '__main__':
    main()
