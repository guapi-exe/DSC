"""Freeze the native DSC sender from this checkout, without pairing or capturing."""
import argparse
import hashlib
import importlib.metadata as metadata
import json
import os
import platform
from pathlib import Path
import shutil
import subprocess
import sys
import sysconfig
import tempfile

from component_archive import normalize, seal_permissions

HERE = Path(__file__).resolve().parent


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def build_macos_capture(work):
    helper = work/'DSC-capture'
    target = platform.machine() + '-apple-macos13.0'
    bridge = work / 'virtual_display.o'
    subprocess.run(['xcrun', 'clang', '-O2', '-fobjc-arc', '-fobjc-arc-exceptions', '-fblocks',
                    '-target', target, '-c', str(HERE / 'virtual_display.m'), '-o', str(bridge)], check=True)
    subprocess.run(['xcrun', 'swiftc', '-O', '-parse-as-library', '-target', target,
                    '-import-objc-header', str(HERE / 'virtual_display.h'), str(HERE / 'capture.swift'),
                    str(bridge), '-o', str(helper)], check=True)
    return helper


def freeze(work):
    if sys.platform == 'darwin':
        helper = build_macos_capture(work)
        extra = ['--add-binary', str(helper) + ':.']
    elif sys.platform == 'linux':
        # GI and the portal must come from the user's desktop session, never
        # from the isolated interpreter used for transport and media codecs.
        extra = ['--add-data', str(HERE / 'linux_capture.py') + ':.', '--exclude-module', 'gi']
    else:
        raise RuntimeError('Build on a native macOS or Linux host')
    subprocess.run([sys.executable, '-m', 'PyInstaller', '--onedir', '--console', '--clean',
                    '--name', 'DSC-streaming', '--paths', str(HERE), '--distpath', str(work/'dist'),
                    '--workpath', str(work/'work'), '--specpath', str(work),
                    '--collect-all', 'av', '--collect-all', 'cryptography', '--exclude-module', 'tkinter',
                    *extra, str(HERE/'component.py')], cwd=work, check=True,
                   env={**os.environ, 'PYINSTALLER_CONFIG_DIR': str(work/'cache')})
    return work/'dist/DSC-streaming'


def notices(output):
    import av
    directory = output/'licenses'
    shutil.copytree(HERE/'licenses', directory/'ffmpeg')
    shutil.copy2(HERE/'sender/LICENSE-lz4.txt', directory/'LZ4-LICENSE.txt')
    # CPython's standalone, framework and normal installs use different
    # layouts. Only read the license belonging to this interpreter.
    candidates = (Path(sysconfig.get_path('stdlib'))/'LICENSE.txt',
                  Path(sys.base_prefix)/'LICENSE.txt', Path(sys.base_prefix)/'LICENSE',
                  Path(sys.base_prefix)/'share/licenses/python/LICENSE')
    license_file = next((p for p in candidates if p.is_file()), None)
    if license_file is None:
        raise FileNotFoundError('Python license not found in the build interpreter')
    shutil.copy2(license_file, directory/'Python-LICENSE.txt')
    versions = {}
    for package in ('av', 'numpy', 'lz4', 'cryptography', 'cffi', 'pycparser', 'pyinstaller', 'pyinstaller-hooks-contrib'):
        distribution = metadata.distribution(package)
        versions[package] = distribution.version
        for entry in distribution.files or ():
            if not entry.parts or not entry.parts[0].endswith('.dist-info'):
                continue
            if not any(word in entry.name.lower() for word in ('license', 'copying', 'notice')):
                continue
            target = directory/package/Path(*entry.parts[1:])
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(distribution.locate_file(entry), target)
    info = {'pyav': av.__version__, 'libraries': av.library_versions,
            'source': 'https://github.com/PyAV-Org/PyAV/tree/v' + av.__version__,
            'wheelBuildRecipes': 'https://github.com/PyAV-Org/pyav-ffmpeg'}
    (directory/'FFmpeg-build-info.json').write_text(json.dumps(info, indent=2)+'\n', encoding='utf-8')
    return versions


def build(destination):
    if destination.exists() or destination.is_symlink():
        raise FileExistsError('Choose a new output directory')
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as temporary:
        work = Path(temporary)
        built = work/'normalized'
        normalize(freeze(work), built)
        executable = built/'DSC-streaming'
        packages = notices(built)
        result = {'schemaVersion': 1, 'component': 'DSC-streaming', 'platform': sys.platform,
                  'architecture': platform.machine(), 'executableSha256': digest(executable),
                  'python': platform.python_version(), 'packages': packages, 'driverIncluded': False}
        (built/'component-manifest.json').write_text(json.dumps(result, indent=2)+'\n', encoding='utf-8')
        subprocess.run([executable, '--self-test'], check=True, timeout=45, cwd=work)
        # Wheels may preserve permissive modes, and runner directories may inherit
        # setgid. Only normalize our own copies; the independent stager still rejects
        # unsafe external archives and checks every generated path.
        if os.name == 'posix':
            seal_permissions(built)
        built.rename(destination)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True)
    build(parser.parse_args().out.absolute())
