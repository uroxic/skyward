#!/usr/bin/env python3
"""Inspect Xiaomi 18 vendor_boot dumps: layout, AVB, rollback index and overlay.

Usage (from the repository root, with Python lz4 installed):
    python3 scripts/inspect_vb.py stock/vendor_boot.img [more.img ...]
"""
import argparse
import hashlib
import runpy
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ALIGN = lambda n: (n + 4095) & ~4095


def inspect(path, packer):
    img = Path(path).read_bytes()
    print(f"== {path} ==")
    print("size", len(img), "magic", img[:8])
    if len(img) != 128 << 20 or img[:8] != b"VNDRBOOT":
        print("not a 128 MiB Xiaomi 18 vendor_boot image")
        return
    rsize, = struct.unpack_from("<I", img, 24)
    hsize, dsize = struct.unpack_from("<II", img, 2096)
    tsize, tnum, tes, bcfg = struct.unpack_from("<IIII", img, 2112)
    r = ALIGN(hsize)
    d = ALIGN(r + rsize)
    t = ALIGN(d + dsize)
    print("hsize,dsize,tsize,tnum,tes,bcfg", hsize, dsize, tsize, tnum, tes, bcfg)

    magic, major, minor, length, off, vsize = struct.unpack_from(">4sIIQQQ", img, len(img) - 64)
    print("footer", magic, major, minor, length, off, vsize)
    meta = img[off:off + vsize]
    alg, = struct.unpack_from(">I", meta, 28)
    flags, = struct.unpack_from(">I", meta, 120)
    rollback, = struct.unpack_from(">Q", meta, 112)
    desc = 256 + struct.unpack_from(">Q", meta, 96)[0]
    covered, = struct.unpack_from(">Q", meta, desc + 16)
    salt = meta[desc + 143:desc + 175]
    digest = meta[desc + 175:desc + 207]
    local_ok = hashlib.sha256(salt + img[:covered]).digest() == digest
    print(f"alg={alg} (0=NONE) flags=0x{flags:08x} rollback_index={rollback} local_hash_ok={local_ok}")

    frames = []
    names = []
    recovery = None
    for i in range(tnum):
        n, pos, typ = struct.unpack_from("<III", img, t + i * tes)
        nm = img[t + i * tes + 12:t + i * tes + 44].split(b"\0")[0]
        frames.append(img[r + pos:r + pos + n])
        names.append((typ, nm, n, pos))
        if typ == 2:
            recovery = frames[-1]
    print("fragments", names)

    if recovery is None:
        print("no recovery fragment")
        return
    cpio = packer["parse"](packer["unframe"](recovery))
    files = {name.decode(): (h["mode"], body) for h, name, body in cpio}
    print("entry count", len(files))
    props = files.get("prop.default", (0, b""))[1].decode("utf-8", "replace")
    for line in props.splitlines():
        if any(k in line for k in ("ro.product.system.device", "ro.build.version.incremental",
                                   "ro.build.version.release", "ro.build.version.security_patch",
                                   "ro.build.date")):
            print("PROP", line)
    print("has skyward:", "skyward/device.toml" in files)
    print("recovery fragment bytes:", len(recovery))
    print("body len:", length, "free before footer pages:", len(img) - length - 8192)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("images", nargs="+", type=Path)
    args = parser.parse_args()
    sys.path.insert(0, str(ROOT / "scripts"))
    packer = runpy.run_path(str(ROOT / "scripts/build_vendor_boot.py"))
    for image in args.images:
        inspect(image, packer)


if __name__ == "__main__":
    main()
