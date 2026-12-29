"""Normalize native onedir bundles for the no-symlink DSC release format."""
from pathlib import Path
import hashlib
import shutil
import stat
import tempfile
import zipfile


def payload(root):
    """Expand only internal file/directory aliases. Bound directory fan-out."""
    root = Path(root).resolve(strict=True)
    seen = set()
    total = entries = 0

    def walk(real, prefix, ancestors):
        nonlocal total, entries
        if real in ancestors or len(ancestors) > 64:
            raise ValueError('Circular or excessively nested runtime directory')
        for entry in sorted(real.iterdir()):
            entries += 1
            name = prefix + entry.name
            if (entries > 16000 or any(c in name for c in (':', '\\', '\0')) or
                    entry.name.endswith(('.', ' ')) or name.casefold() in seen or
                    entry.name.lower() in ('host.crt','board.crt','peer.sha256','server.sha256','streaming-devices.json') or
                    entry.suffix.lower() in ('.log', '.key', '.pfx', '.p12')):
                raise ValueError('Unexpected entry in native sender: '+name)
            seen.add(name.casefold())
            resolved = entry.resolve(strict=True)
            if not resolved.is_relative_to(root):
                raise ValueError('Native sender link points outside bundle: '+name)
            info = resolved.stat()
            if stat.S_ISDIR(info.st_mode):
                yield from walk(resolved, name+'/', ancestors | {real})
            elif stat.S_ISREG(info.st_mode):
                total += info.st_size
                if total > 512*1024*1024:
                    raise ValueError('Expanded runtime exceeds the release size limit')
                yield name, resolved
            else:
                raise ValueError('Unexpected runtime file type: '+name)
    yield from walk(root, '', set())


def normalize(bundle, target):
    # Build for the same architecture and OS as the destination, never importing a
    # helper from PATH. The input may contain PyInstaller's native library links.
    files = list(payload(bundle))
    target.mkdir(exist_ok=False)
    for name, source in files:
        out = target/name
        out.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, out)


def seal_permissions(folder):
    """Set release modes only on the newly assembled, link-free staging tree."""
    for path in (folder, *folder.rglob('*')):
        info = path.lstat()
        if stat.S_ISDIR(info.st_mode):
            path.chmod(0o755)
        elif stat.S_ISREG(info.st_mode) and info.st_nlink == 1:
            path.chmod(0o755 if info.st_mode & 0o111 else 0o644)
        else:
            raise ValueError('Unexpected link or special file in native sender')


def bundle_archive(folder, target):
    files = list(payload(folder))
    if target.exists() or target.resolve().is_relative_to(folder.resolve()):
        raise ValueError('Use a new archive location outside the bundle')
    target.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target.parent) as directory:
        temporary = Path(directory)/'sender.zip'
        with zipfile.ZipFile(temporary, 'x', zipfile.ZIP_DEFLATED, compresslevel=5) as out:
            for name, source in files:
                out.write(source, name)
        with zipfile.ZipFile(temporary) as test:
            if test.testzip() or temporary.stat().st_size > 512*1024*1024:
                raise ValueError('Invalid or oversized runtime archive')
        with temporary.open('rb') as src, target.open('xb') as dest:
            shutil.copyfileobj(src, dest)
    checksum = hashlib.sha256()
    with target.open('rb') as f:
        while chunk := f.read(1024*1024):
            checksum.update(chunk)
    return checksum.hexdigest()
