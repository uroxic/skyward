#!/usr/bin/env python3
"""Build and verify a Xiaomi 18 vendor_boot image from a local stock image.

The stock image supplies its exact partition SHA-256 and must match the
requested full build version. No CI manifest or network request is involved.
"""
import argparse
import hashlib
import runpy
import sys
import tomllib
from pathlib import Path

from vendor_boot_common import DEFAULT, SIZE

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--device", choices=("venice",), default=DEFAULT, help="device codename (only Xiaomi 18)")
    ap.add_argument("--version", default="OS4.0.8.0.XEQCNXM",
                    help="full stock build version matching stock/vendor_boot.img")
    ap.add_argument("--stock", type=Path, default=ROOT / "stock" / "vendor_boot.img")
    ap.add_argument("--out", type=Path, default=None)
    ap.add_argument("--binary", type=Path, default=ROOT / "tools" / "skyward")
    ap.add_argument("--system-init", type=Path, default=ROOT / "tools" / "system-init")
    args = ap.parse_args()

    config = ROOT / "devices" / f"{args.device}.toml"
    stock = args.stock.resolve()
    binary = args.binary.resolve()
    system_init = args.system_init.resolve()
    out = args.out.resolve() if args.out else ROOT / "out" / args.device / f"skyward-{args.device}-{args.version}-vendor_boot.img"

    for path in (config, stock, binary, system_init):
        if not path.is_file():
            sys.exit(f"missing {path}")
    if out.exists():
        sys.exit(f"refusing to overwrite {out}")
    data = stock.read_bytes()
    if len(data) != SIZE or data[:8] != b"VNDRBOOT":
        sys.exit(f"{stock} is not a 128 MiB Xiaomi 18 vendor_boot image")

    cfg = tomllib.loads(config.read_text(encoding="utf-8"))
    if cfg["device"]["codename"] != args.device or cfg["device"]["model"] != "Xiaomi 18":
        sys.exit("device configuration is not Xiaomi 18 (venice)")

    out.parent.mkdir(parents=True, exist_ok=True)
    print("stock sha256:", hashlib.sha256(data).hexdigest())
    sys.argv = [
        "build_vendor_boot.py",
        "--device", args.device,
        "--version", args.version,
        "--stock", str(stock),
        "--binary", str(binary),
        "--system-init", str(system_init),
        "--out", str(out),
    ]
    runpy.run_path(str(SCRIPTS / "build_vendor_boot.py"), run_name="__main__")

    sys.argv = [
        "verify_vendor_boot.py",
        "--device", args.device,
        "--version", args.version,
        "--stock", str(stock),
        "--image", str(out),
        "--binary", str(binary),
        "--system-init", str(system_init),
    ]
    runpy.run_path(str(SCRIPTS / "verify_vendor_boot.py"), run_name="__main__")


if __name__ == "__main__":
    main()
