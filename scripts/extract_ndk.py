#!/usr/bin/env python3
"""Extract an Android NDK zip into a directory and restore executable bits.

Usage (WSL/Linux):
    python3 scripts/extract_ndk.py --zip ~/android-ndk-r29-linux.zip --dest ~
    python3 scripts/fix_ndk_symlinks.py --zip ~/android-ndk-r29-linux.zip --dest ~

Python's zipfile does not preserve symlinks, so run fix_ndk_symlinks.py afterwards
when the archive contains symlinks (as the NDK does).
"""
import argparse
import os
import stat
import zipfile
from pathlib import Path


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--zip", dest="zip_path", type=Path, default=Path("~/android-ndk-r29-linux.zip").expanduser())
    ap.add_argument("--dest", type=Path, default=Path("~").expanduser())
    args = ap.parse_args()
    zip_path = args.zip_path.expanduser().resolve()
    dest = args.dest.expanduser().resolve()
    if not zip_path.is_file():
        raise SystemExit(f"missing {zip_path}")
    dest.mkdir(parents=True, exist_ok=True)
    top = None
    with zipfile.ZipFile(zip_path) as z:
        z.extractall(dest)
        for info in z.infolist():
            parts = Path(info.filename).parts
            if parts and top is None:
                top = parts[0]
            mode = info.external_attr >> 16
            if os.name == "posix" and mode and not stat.S_ISLNK(mode):
                path = dest / info.filename
                if path.is_file():
                    path.chmod(mode & 0o777)
    ndk = dest / top if top else dest
    print("NDK_EXTRACTED", ndk)
    print("next: python3 scripts/fix_ndk_symlinks.py --zip", zip_path, "--dest", dest)


if __name__ == "__main__":
    main()
