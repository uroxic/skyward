#!/usr/bin/env python3
"""Generate lineflash/overlay/ from Skyward source inputs without a vendor_boot image.

The folder mirrors the recovery ramdisk paths of Skyward's overlay: the Skyward
binary, system-init, device configuration, fonts, task profiles, MTP rc, BusyBox
and the explicit overlay manifest. The Xiaomi 18 lineflash script applies this
overlay to a phone's existing vendor_boot with the same logic as Overlay::replace
or Overlay::apply.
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

FILES = {
    "system/bin/recovery": "binary",
    "skyward/system-init": "system-init",
    "skyward/device.toml": "config",
    "skyward/MiSansVF.ttf": "font",
    "skyward/KirkMono-Regular.ttf": "mono",
    "skyward/KirkMono-OFL.txt": "mono-license",
    "system/etc/task_profiles.json": "task-profiles",
    "system/etc/init/skyward-mtp.rc": "mtp-rc",
    "system/bin/busybox": "busybox",
}


def manifest_bytes(applets):
    lines = [
        "skyward-overlay-v1",
        "replace prop.default",
        "replace system/bin/recovery",
        "replace system/bin/unzip",
        "add skyward",
        "add skyward/system-init",
        "add skyward/device.toml",
        "add skyward/MiSansVF.ttf",
        "add skyward/KirkMono-Regular.ttf",
        "add skyward/KirkMono-OFL.txt",
        "add system/etc/task_profiles.json",
        "add system/etc/init/skyward-mtp.rc",
        "add system/bin/7za",
        "add system/bin/avbctl",
        "add system/bin/resetprop",
        "add system/bin/zstd",
        "add system/bin/busybox",
    ]
    lines.extend("add system/bin/" + applet for applet in applets)
    lines.append("add skyward/overlay.manifest")
    return ("\n".join(lines) + "\n").encode("utf-8")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--device", choices=("venice",), default="venice", help="device codename (only venice / 小米 18 is supported)")
    ap.add_argument("--track", choices=("stable", "beta"), default="stable")
    ap.add_argument("--version", default="OS4.0.8.0.XEQCNXM", help="full official version matching the stock image")
    ap.add_argument("--stock", type=Path, default=ROOT / "vendor_boot.img")
    ap.add_argument("--out", type=Path, default=ROOT / "lineflash" / "overlay")
    ap.add_argument("--binary", type=Path, default=ROOT / "tools" / "skyward")
    ap.add_argument("--system-init", type=Path, default=ROOT / "tools" / "system-init")
    args = ap.parse_args()

    config = ROOT / "devices" / f"{args.device}.toml"
    stock = args.stock.resolve()
    binary = args.binary.resolve()
    system_init = args.system_init.resolve()
    out = args.out.resolve() if args.out else ROOT / "lineflash" / "overlay"

    for p in (config, stock, binary, system_init):
        if not p.is_file():
            sys.exit(f"missing {p}")
    data = stock.read_bytes()
    if len(data) != 128 * MW or data[:8] != b"VNDRBOOT":
        sys.exit(f"{stock} is not a 128 MiB Xiaomi 18 vendor_boot image")
    cfg_text = config.read_text(encoding="utf-8")
    cfg = tomllib.loads(cfg_text)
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

    # Share the build script's applet and manifest names so the overlay cannot
    # drift from what build-madrid.py puts in a vendor_boot image.
    sys.path.insert(0, str(SCRIPTS))
    import firmware_catalog as catalog
    packer = runpy.run_path(str(SCRIPTS / "build-madrid.py"))
    applets = packer["BUSYBOX_APPLETS"]
    image_config = catalog.image_config

    cfg_bytes = image_config(cfg_text, row).encode("utf-8")
    sources = {
        "binary": binary.read_bytes(),
        "system-init": system_init.read_bytes(),
        "config": cfg_bytes,
        "font": (ROOT / "resources/fonts/MiSansVF.ttf").read_bytes(),
        "mono": (ROOT / "resources/fonts/KirkMono-Regular.ttf").read_bytes(),
        "mono-license": (ROOT / "resources/fonts/KirkMono-OFL.txt").read_bytes(),
        "task-profiles": (ROOT / "crates/skyward-pack/src/task_profiles.json").read_bytes(),
        "mtp-rc": (ROOT / "crates/skyward-pack/src/mtp.rc").read_bytes(),
        "busybox": (ROOT / "resources/busybox/busybox").read_bytes(),
    }
    for key in ("binary", "system-init", "busybox"):
        program = sources[key]
        if program[:6] != b"\x7fELF\x02\x01" or program[18:20] != b"\xb7\x00":
            sys.exit(f"expected ARM64 ELF for {key}: {args.binary if key == 'binary' else args.system_init if key == 'system-init' else 'resources/busybox/busybox'}")

    out.mkdir(parents=True, exist_ok=True)
    for name, source_key in FILES.items():
        path = out / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(sources[source_key])
        print("wrote", path.relative_to(ROOT) if path.is_relative_to(ROOT) else path)
    manifest_path = out / "skyward/overlay.manifest"
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_bytes(manifest_bytes(applets))
    print("wrote", manifest_path.relative_to(ROOT) if manifest_path.is_relative_to(ROOT) else manifest_path)
    print(f"lineflash overlay for {args.device} {args.version} ({len(applets)} BusyBox applets)")


if __name__ == "__main__":
    main()
