"""Build the deployable Lua entry for each modular built-in, without changing its permissions."""
import argparse
from pathlib import Path
from pack_card import add_ui, bundle, modules

ROOT = Path(__file__).resolve().parents[1]


def build(check=False):
    for folder in sorted((ROOT / 'card-sources').iterdir()):
        if not folder.is_dir():
            continue
        target = ROOT / 'cards' / folder.name / 'card.lua'
        if not (target.parent / 'manifest.json').is_file():
            raise ValueError(f'No built-in manifest for {folder.name}')
        entry = (folder / 'card.lua').read_bytes()
        parts = modules(folder)
        if b'require("ui")' in entry and 'ui' not in parts:
            parts = add_ui(parts)
        data = bundle(entry, parts)
        if target.is_file() and data == target.read_bytes().replace(b'\r\n', b'\n'):
            continue
        if check:
            raise SystemExit(f'Stale built-in {folder.name}. Run python tools/build_builtin_modules.py')
        tmp = target.with_suffix('.lua.new')
        tmp.write_bytes(data)
        tmp.replace(target)
        print(f'{folder.name}: {len(data)} bytes')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true')
    build(parser.parse_args().check)
