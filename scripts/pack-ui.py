#!/usr/bin/env python3
"""Packs ui/ into an interface update package (read by src-tauri/src/uiota.rs).

Usage: pack-ui.py <app version> <rev> <out.zip>
Leaves out ui/dev and ui/test. Same input, same bytes: file dates are fixed.
"""
import json
import pathlib
import sys
import zipfile

SKIP = {"dev", "test"}
# already compressed: storing them opens faster
STORED = {".webp", ".png", ".jpg", ".woff2"}


def main() -> None:
    version, rev, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]
    if rev < 1:
        sys.exit("rev starts at 1")
    ui = pathlib.Path(__file__).resolve().parent.parent / "ui"
    files = sorted(p for p in ui.rglob("*") if p.is_file() and p.relative_to(ui).parts[0] not in SKIP)
    with zipfile.ZipFile(out, "w") as z:
        def add(name: str, data: bytes, method: int) -> None:
            info = zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0))
            info.compress_type = method
            info.external_attr = 0o644 << 16
            z.writestr(info, data)

        add("ui-package.json", json.dumps({"app": version, "rev": rev}).encode(), zipfile.ZIP_DEFLATED)
        for p in files:
            method = zipfile.ZIP_STORED if p.suffix in STORED else zipfile.ZIP_DEFLATED
            add(p.relative_to(ui).as_posix(), p.read_bytes(), method)
    print(f"{out}: {len(files)} files, {pathlib.Path(out).stat().st_size / 1e6:.1f} MB")


if __name__ == "__main__":
    main()
