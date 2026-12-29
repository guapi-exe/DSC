"""Validate and package one portable card. No npm or Rust required."""
import argparse
from pathlib import Path
import json
import re
import zipfile

MAX_MODULES = 32
MAX_SOURCE = 128 * 1024

PERMISSIONS = {"clock","ai.usage","conversations.summary","stocks.quote","audio.level","system.info","storage.state"}

def modules(folder):
    """Only regular, relative modules/*.lua; never follow directory links/junctions."""
    root = Path(folder).resolve(strict=True)
    tree = root / "modules"
    if not tree.exists() and not tree.is_symlink():
        return {}
    result = {}
    size = 0
    def walk(parent, parts):
        nonlocal size
        if (parent.is_symlink() or getattr(parent, 'is_junction', lambda: False)()
                or parent.resolve(strict=True) != parent or not parent.is_dir() or len(parts) >= 6):
            raise ValueError(f"Invalid module folder: {parent}")
        for path in parent.iterdir():
            if path.is_symlink() or path.resolve(strict=True) != path:
                raise ValueError(f"Invalid module link: {path}")
            is_dir = path.is_dir()
            item = path.name if is_dir else path.stem
            if (not re.fullmatch(r'[a-z_][a-z0-9_]*',item)
                    or re.fullmatch(r'con|nul|prn|aux|com[1-9]|lpt[1-9]', item)):
                raise ValueError(f"Invalid module name: {path}")
            if is_dir:
                walk(path, parts+[item])
                continue
            name = '.'.join(parts+[item])
            if (len(name)>80 or len(result)>=MAX_MODULES or path.suffix!='.lua'
                    or not path.is_file() or name in result):
                raise ValueError(f"Invalid module file or too many modules: {path}")
            size += path.stat().st_size
            if size > MAX_SOURCE:
                raise ValueError("Lua modules exceed 128 KiB")
            data = path.read_bytes()
            data.decode('utf-8')
            if b'\0' in data or data.startswith(b'\x1b') or not data.strip():
                raise ValueError(f"Expected Lua source: {path}")
            result[name] = data
    walk(tree, [])
    return dict(sorted(result.items()))

def bundle(source, parts):
    """Generate the exact same legacy text chunk as the installed app."""
    if not parts:
        return source
    loader = Path(__file__).resolve().parents[1]/'protocol'/'card-loader.lua'
    chunk = bytearray(loader.read_bytes().replace(b'\r\n',b'\n').rstrip()+b'\n')
    for name, data in sorted(parts.items()):
        text = data.replace(b'\r\n',b'\n')
        chunk.extend(f'register("{name}", function(...) -- {len(text)}\n'.encode())
        chunk.extend(text+b'\nend)\n')
    chunk.extend(b'register = nil\n-- card.lua\n'+source.replace(b'\r\n',b'\n'))
    if len(chunk)>MAX_SOURCE or len(source)+sum(map(len,parts.values()))>MAX_SOURCE:
        raise ValueError("Combined Lua chunk exceeds 128 KiB")
    return bytes(chunk)

def validate(folder):
    folder = Path(folder).resolve(strict=True)
    for name in ("manifest.json", "card.lua"):
        path = folder/name
        if path.is_symlink() or not path.is_file() or path.resolve().parent != folder:
            raise ValueError(f"Expected regular file: {name}")
    if (folder/"manifest.json").stat().st_size>16384 or (folder/"card.lua").stat().st_size>MAX_SOURCE:
        raise ValueError("Manifest/source exceeds size limit")
    raw = (folder/"manifest.json").read_bytes()
    source = (folder/"card.lua").read_bytes()
    if len(raw)>16384 or len(source)>131072:
        raise ValueError("Manifest/source exceeds size limit")
    m = json.loads(raw)
    source.decode("utf-8")
    if m.get("schemaVersion") != 1 or not re.fullmatch(r"[a-z][a-z0-9-]{1,47}",m.get("id","")):
        raise ValueError("Invalid schemaVersion or card id")
    if m.get("entry")!="card.lua" or not isinstance(m.get("refreshMs"),int) or not 33<=m["refreshMs"]<=86400000:
        raise ValueError("Invalid entry or refreshMs")
    p = m.get("permissions")
    if not isinstance(p,list) or any(not isinstance(x,str) or x not in PERMISSIONS for x in p) or len(p)!=len(set(p)):
        raise ValueError("Unknown or duplicate permission")
    if not source.strip() or b'\0' in source or source.startswith(b'\x1b'):
        raise ValueError("Empty Lua source")
    return m, raw, source

def add_ui(parts):
    """Use a project-local ui.lua when supplied; otherwise embed the public SDK."""
    if 'ui' in parts:
        return parts
    if len(parts) >= MAX_MODULES:
        raise ValueError('No free module slot for the DSC UI library')
    library = Path(__file__).resolve().parents[1]/'protocol'/'card-ui.lua'
    return dict(sorted({**parts, 'ui': library.read_bytes().replace(b'\r\n', b'\n')}.items()))


def package(folder, target, legacy=False, with_ui=False):
    m, raw, source = validate(folder)
    parts = modules(folder)
    if with_ui:
        parts = add_ui(parts)
    combined = bundle(source, parts)
    files = {"manifest.json": raw, "card.lua": combined if legacy else source}
    if not legacy:
        files.update(("modules/"+name.replace('.', '/')+".lua", text) for name,text in parts.items())
    target = Path(target)
    target.parent.mkdir(parents=True,exist_ok=True)
    with zipfile.ZipFile(target,"w",compression=zipfile.ZIP_DEFLATED) as archive:
        for name,blob in files.items():
            entry=zipfile.ZipInfo(name, (2026,1,1,0,0,0))
            entry.compress_type=zipfile.ZIP_DEFLATED
            entry.external_attr=0o100644<<16
            archive.writestr(entry,blob)
    return {"id":m["id"],"path":str(target.resolve()),"bytes":target.stat().st_size}

if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder",type=Path)
    parser.add_argument("--output",type=Path,required=True)
    parser.add_argument("--legacy",action="store_true",help="Produce a two-file ZIP for older DSC clients")
    parser.add_argument("--with-ui",action="store_true",help="Include DSC UI as modules/ui.lua unless the card provides its own")
    args=parser.parse_args()
    print(json.dumps(package(args.folder,args.output,args.legacy,args.with_ui),ensure_ascii=False,indent=2))
