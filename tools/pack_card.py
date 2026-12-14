"""Validate and package one portable card. No npm or Rust required."""
import argparse
from pathlib import Path
import json
import re
import zipfile

PERMISSIONS = {"clock","ai.usage","conversations.summary","stocks.quote","audio.level","system.info","storage.state"}

def validate(folder):
    folder = Path(folder).resolve(strict=True)
    for name in ("manifest.json", "card.lua"):
        path = folder/name
        if path.is_symlink() or not path.is_file() or path.resolve().parent != folder:
            raise ValueError(f"Expected regular file: {name}")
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
    if not source.strip():
        raise ValueError("Empty Lua source")
    return m, raw, source

def package(folder, target):
    m, raw, source = validate(folder)
    target = Path(target)
    target.parent.mkdir(parents=True,exist_ok=True)
    with zipfile.ZipFile(target,"w",compression=zipfile.ZIP_DEFLATED) as archive:
        for name,blob in (("manifest.json",raw),("card.lua",source)):
            entry=zipfile.ZipInfo(name, (2026,1,1,0,0,0))
            entry.compress_type=zipfile.ZIP_DEFLATED
            entry.external_attr=0o100644<<16
            archive.writestr(entry,blob)
    return {"id":m["id"],"path":str(target.resolve()),"bytes":target.stat().st_size}

if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder",type=Path)
    parser.add_argument("--output",type=Path,required=True)
    args=parser.parse_args()
    print(json.dumps(package(args.folder,args.output),ensure_ascii=False,indent=2))
