#!/usr/bin/env python3
"""Restore the Unix symlinks an extracted NDK zip left as plain text files.

Python's zipfile writes symlink entries as small files containing their target
(for example clang -> clang-21), which then fails to execute with "Exec format
error". This recreates those symlinks from the zip's external attributes.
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
    fixed = 0
    with zipfile.ZipFile(zip_path) as z:
        for info in z.infolist():
            mode = info.external_attr >> 16
            if not stat.S_ISLNK(mode):
                continue
            target = z.read(info).decode()
            path = dest / info.filename
            if path.is_symlink() or path.exists():
                path.unlink()
            path.parent.mkdir(parents=True, exist_ok=True)
            os.symlink(target, path)
            fixed += 1
    print("fixed symlinks:", fixed)


if __name__ == "__main__":
    main()
