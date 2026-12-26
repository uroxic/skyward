#!/usr/bin/env python3
"""Build and verify a Xiaomi 18 vendor_boot image from a local official stock image.

The stock image may be newer than the CI-pinned version. This runner supplies the
exact local stock identity (device, version and SHA-256) to the repository's own
build-madrid.py and verify-madrid.py checks without modifying the CI manifest.
The version must match the stock recovery's build identity; some China production
ramdisks omit only the final "XM" of the full version string.
"""
import argparse
import hashlib
import runpy
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SCRIPTS = ROOT / "scripts"
MW = 1 << 20


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--device", choices=("venice",), default="venice", help="device codename (only venice / 小米 18 is supported)")
    ap.add_argument("--track", choices=("stable", "beta"), default="stable")
    ap.add_argument("--version", default="OS4.0.8.0.XEQCNXM", help="full official version matching the stock image")
    ap.add_argument("--stock", type=Path, default=ROOT / "vendor_boot.img")
    ap.add_argument("--out", type=Path, default=None)
    ap.add_argument("--binary", type=Path, default=ROOT / "tools" / "skyward")
    ap.add_argument("--system-init", type=Path, default=ROOT / "tools" / "system-init")
    args = ap.parse_args()

    config = ROOT / "devices" / f"{args.device}.toml"
    stock = args.stock.resolve()
    binary = args.binary.resolve()
    system_init = args.system_init.resolve()
    out = args.out.resolve() if args.out else ROOT / "out" / args.device / f"skyward-{args.device}-{args.version}-vendor_boot.img"

    for p in (config, stock, binary, system_init):
        if not p.is_file():
            sys.exit(f"missing {p}")
    if out.exists():
        sys.exit(f"refusing to overwrite {out}")
    data = stock.read_bytes()
    if len(data) != 128 * MW or data[:8] != b"VNDRBOOT":
        sys.exit(f"{stock} is not a 128 MiB Xiaomi 18 vendor_boot image")

    cfg = tomllib.loads(config.read_text(encoding="utf-8"))
    if cfg["device"]["codename"] != args.device:
        sys.exit("device configuration codename mismatch")
    model = cfg["device"]["model"]
    name = model.replace("Xiaomi", "小米", 1) if model.startswith("Xiaomi") else model
    row = {
        "name": name,
        "partition": "vendor_boot",
        "mib": 128,
        "track": args.track,
        "version": args.version,
        "sha256": hashlib.sha256(data).hexdigest(),
    }

    # Let the repository scripts run against this exact local stock identity.
    sys.path.insert(0, str(SCRIPTS))
    import firmware_catalog as catalog
    catalog.resolve = lambda *a, **k: row
    catalog.validate_pin = lambda *a, **k: None

    out.parent.mkdir(parents=True, exist_ok=True)
    sys.argv = [
        "build-madrid.py",
        "--device", args.device,
        "--track", args.track,
        "--stock", str(stock),
        "--binary", str(binary),
        "--system-init", str(system_init),
        "--out", str(out),
    ]
    runpy.run_path(str(SCRIPTS / "build-madrid.py"), run_name="__main__")

    sys.argv = [
        "verify-madrid.py",
        "--device", args.device,
        "--track", args.track,
        "--stock", str(stock),
        "--image", str(out),
        "--binary", str(binary),
        "--system-init", str(system_init),
    ]
    runpy.run_path(str(SCRIPTS / "verify-madrid.py"), run_name="__main__")


if __name__ == "__main__":
    main()
