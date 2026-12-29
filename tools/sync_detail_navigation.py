"""Inline AI usage's navigation into each independently distributable Lua card."""
import argparse
from pathlib import Path
from build_builtin_modules import build

CARDS = Path(__file__).resolve().parents[1] / "cards"
BEGIN = "-- BEGIN shared detail navigation (tools/sync_detail_navigation.py)"
END = "-- END shared detail navigation"


def sync(check):
    reference = (CARDS / "ai-usage/card.lua").read_text(encoding="utf-8")
    block = reference[reference.index(BEGIN):reference.index(END) + len(END)]
    for name in ("clock", "calendar", "system", "notes", "printers", "pc-monitor", "music"):
        file = CARDS / name / "card.lua"
        module = CARDS.parent / "card-sources" / name / "modules/navigation.lua"
        if module.is_file():
            file = module
        source = file.read_text(encoding="utf-8")
        if BEGIN in source:
            start = source.index(BEGIN)
            end = source.index(END, start) + len(END)
            updated = source[:start] + block + source[end:]
        else:
            updated = block + "\n" + source
        if updated != source:
            if check:
                raise SystemExit(f"Navigation differs in {name}")
            file.write_text(updated, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("--check", action="store_true")
    check = args.parse_args().check
    sync(check)
    build(check)
