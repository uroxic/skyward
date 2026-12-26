#!/usr/bin/env python3
"""Select the exact stock vendor_boot, then pack and validate a Xiaomi 18 image.

Only Xiaomi 18 (venice) is supported. It has no standalone recovery partition:
the image is built from the matching stock vendor_boot and the checked-in
firmware pin.
"""
import argparse
from contextlib import contextmanager
import hashlib
from pathlib import Path
import subprocess
import sys
import tempfile

import firmware_catalog as catalog
from firmware_catalog import ROOT, require


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True)


def profile(device, track="stable", version=""):
    require(device in catalog.SUFFIXES, "only Xiaomi 18 (venice) is supported")
    path = ROOT / "devices" / f"{device}.toml"
    cfg = catalog.load(path)
    require(cfg["device"]["codename"] == device, "device profile mismatch")
    stable = catalog.load(ROOT / catalog.MANIFEST)[device]
    row = catalog.resolve(ROOT, device, track, version)
    catalog.validate_pin(device, track, row, stable)
    require(row["name"].replace("小米", "Xiaomi") == cfg["device"]["model"], "model mismatch")
    require(row["partition"] == "vendor_boot" and "stock" not in cfg, "vendor_boot profile expected")
    return path, row


@contextmanager
def build_config(path, row):
    """Yield the device profile; the selected vendor_boot pin is passed to the builder."""
    yield path


def check_stock(path, row):
    require(path.stat().st_size == row["mib"] << 20, "incorrect stock length")
    with path.open("rb") as data:
        require(hashlib.file_digest(data, "sha256").hexdigest() == row["sha256"], "incorrect stock digest")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("step", choices=("info", "fetch", "pack"))
    parser.add_argument("--device", required=True)
    parser.add_argument("--track", choices=catalog.LABELS, default="stable")
    parser.add_argument("--firmware", default="")
    parser.add_argument("--tools", type=Path, default=Path("tools"))
    parser.add_argument("--stock", type=Path, default=Path("stock/stock.img"))
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    path, row = profile(args.device, args.track, args.firmware)
    tools, stock = args.tools.resolve(), args.stock.resolve()
    if args.step == "info":
        print(f"partition={row['partition']}\nversion={row['version']}\nsha256={row['sha256']}")
        return
    pin = ["--device", args.device, "--track", args.track, "--firmware", row["version"]]
    with build_config(path, row) as config:
        if args.step == "fetch":
            require(not stock.exists(), "stock file already exists")
            run(sys.executable, "scripts/fetch_madrid.py", *pin, "--out", stock)
            check_stock(stock, row)
            return
        if not args.out or args.out.exists():
            parser.error("pack requires a new --out path")
        check_stock(stock, row)
        out = args.out.resolve()
        out.parent.mkdir(parents=True, exist_ok=True)
        programs = ["--binary", tools / "skyward", "--system-init", tools / "system-init"]
        with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
            image = Path(tmp) / out.name
            run(sys.executable, "scripts/build-madrid.py", *pin, "--stock", stock, *programs, "--out", image)
            run(sys.executable, "scripts/verify-madrid.py", *pin, "--stock", stock, *programs, "--image", image)
            # No partially built image is exposed, and no existing file is replaced.
            out.hardlink_to(image)


if __name__ == "__main__":
    main()
