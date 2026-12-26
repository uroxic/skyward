# Minimal BusyBox for Skyward recovery

This directory ships a minimal, static ARM64 BusyBox used only for applets the
Xiaomi 18 stock recovery ramdisk and Skyward's own commands do not provide.

- Binary: `busybox` (ELF 64-bit ARM aarch64, statically linked, stripped)
- BusyBox source: https://busybox.net/downloads/busybox-1.36.1.tar.bz2
- License: GPLv2, see `LICENSE`
- Build config: `busybox.config`

## Applets compiled in

`awk`, `bzip2`, `bunzip2`, `bzcat`, `unxz`, `xzcat`, `unlzma`, `lzcat`,
`wget`, `poweroff`, `halt`, `fdisk`, `less`, `hexdump`, `ping`, `tftp`,
`start-stop-daemon`.

All of these are absent from the stock recovery ramdisk and from Skyward's own
commands. `build_vendor_boot.py` links them into `system/bin` only when the stock
ramdisk does not already have an entry of that name, so future stock updates
that add an applet never get shadowed by BusyBox. The mobile-side
`vendor_boot.rs` overlay preserves the BusyBox binary and links across OTA
re-patches with the same "only add when missing" rule.

## How it was built

Built in WSL/Linux with Android NDK r29:

1. Extract BusyBox 1.36.1 source.
2. Apply the one-line Android/bionic fix to `include/platform.h`: remove the
   Android `#undef HAVE_STRCHRNUL` so the static link does not emit a duplicate
   `strchrnul` symbol (bionic already provides it).
3. Create the config from `make allnoconfig` with the symbols in
   `busybox.config` (`CONFIG_STATIC=y` plus the applets above).
4. Build:

```sh
PATH="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin:$PATH" \
make -j4 CC=aarch64-linux-android30-clang AR=llvm-ar RANLIB=llvm-ranlib \
     NM=llvm-nm STRIP=llvm-strip busybox
```

The resulting `busybox` is 632 KiB and is copied here as `resources/busybox/busybox`.
