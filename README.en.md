# Skyward Recovery

[简体中文](README.md) · **English**　|　[Changes vs upstream](changes.md) · [Supported devices](#supported-devices) · [Build locally](#build-locally) · [lineflash guide](docs/lineflash.md)

A community recovery for the Xiaomi 18 running Chinese firmware. Even when Android will not boot, you can install a compatible ROM from USB or a computer, inspect partitions and export logs. Access to encrypted internal storage depends on the device and OS version.

## Supported devices

This project supports only the Xiaomi 18 (`venice`), with target partition `vendor_boot`.

| Model | Codename | Target | lineflash build baseline |
| --- | --- | --- | --- |
| Xiaomi 18 | `venice` | `vendor_boot` | OS4.0.8.0.XEQCNXM |

The lineflash overlay in this repository is built from stock `OS4.0.8.0.XEQCNXM`, but `lineflash/flash_skyward.bat` reads the phone's existing `vendor_boot` and only updates the Skyward overlay, so it does not restrict the phone's current firmware version (a Xiaomi 18 with a 128 MiB `vendor_boot` v4 layout is still required). See the Chinese [device notes](docs/xiaomi-devices.md) and [lineflash guide](docs/lineflash.md).

> [!IMPORTANT]
> **Match the phone and partition**. The Xiaomi 18 has no separate `recovery` partition; Skyward lives in the recovery fragment of `vendor_boot`. Re-fetch and re-check an image for a first flash or when the stock `vendor_boot` layout changes. With "Flash Skyward again" on, installing an OS update or flashable zip inside Skyward re-applies its overlay to the stock recovery fragment and rebuilds the container and local AVB footer before reboot; unknown layouts are refused. The entries changed by the overlay are listed explicitly in `skyward/overlay.manifest`; the Settings page can also manually patch slot A or B's `vendor_boot`, cleaning an existing Skyward overlay before applying the current one.

## Before installing

- You need an unlocked bootloader, backups of important data, the correct stock image and a working way to restore it.
- A lineflash package updates only the Skyward overlay inside the phone's existing `vendor_boot`; it is not a HyperOS OTA. Do not sideload it as a system update. Verify the model, partition layout and current slot before writing; if unsure, do not flash or switch slots.
- A passing local build or integrity check is not a hardware test. When reporting issues, include the model, full firmware version, partition, steps and redacted logs.
- The in-device Skyward updater now reads a local `.img` file instead of downloading over the network. On the Xiaomi 18 it only replaces the Skyward overlay inside the existing `vendor_boot` and keeps the stock parts, rather than flashing the whole `vendor_boot` (whole-image flashing stays on the Install page).

## Features at a glance

![Skyward Recovery](assets/hero.jpg)

| Page | What it does |
| --- | --- |
| Install | Install compatible full A/B packages, scripted ZIPs or partition images from local storage, USB or ADB sideload |
| Backup and restore | Back up and restore a system, apps and personal files, subject to device and decryption support |
| Files and connectivity | Browse files, use the terminal, transfer files over USB and export logs |
| Dual boot | Install a compatible second system and inspect how it shares the phone's partitions |

<p align="center">
  <img src="assets/home.png" width="30%" alt="Home">
  <img src="assets/settings-dark.png" width="30%" alt="Settings in dark mode">
  <img src="assets/time-zone.png" width="30%" alt="Time zone">
</p>

<details>
<summary>Feature gallery and usage notes</summary>

## Features

### Dual boot

![One phone holds two systems](slides/en/out/01-dual-boot.png)

![A switch rewrites only two partitions](slides/en/out/02-dual-boot-partitions.png)

How a second system is packaged and started is in
[How dual boot works](#how-dual-boot-works).

### Decryption

![Decrypt data with the screen lock](slides/en/out/03-decrypt.png)

### Installing

![Four kinds of packages from three places](slides/en/out/04-install.png)

Install scripts get `7za` and `zstd`, which ROMs with a super image compressed by
zstd use to flash it, an `unzip` whose `-p` streams the image as it reads it,
and `avbctl` and `resetprop`, to turn off verified boot's checks and to read and
set properties. A minimal BusyBox is shipped too, providing only applets the
stock recovery and Skyward lack (`awk`, `bzip2`/`xz` family, `wget`, `poweroff`,
`halt`, `fdisk`, `less`, `hexdump`, `ping`, `tftp`, `start-stop-daemon`), and
only when the stock ramdisk has no command of the same name.

The Install page's "Block reboot/shutdown commands" switch is on by default:
while an install script runs, `reboot`, `poweroff`, `halt`, `shutdown`,
`setprop sys.powerctl`, `resetprop sys.powerctl` and direct `reboot(2)` calls
are refused, and the original commands are restored afterwards. On the Xiaomi
18, installing an OS update or flashable zip re-applies Skyward's recovery
overlay to the new stock `vendor_boot` before reboot; the Settings page's
vendor_boot section can also patch slot A or B manually.

A partition image is told by what it holds. Images of boot, init_boot,
vendor_boot, recovery, dtbo, vbmeta and of a whole super each go to their own
partition. One that holds an erofs, ext4 or f2fs filesystem goes to any logical
partition the running slot has in super, which is first made as large as the
image, as fastbootd makes it. An image that tells nothing of itself goes to the
partition its file is named after, as `modem.img` goes to modem, where the phone
has that partition in both slots or as a logical one in super. The name is read
up to its first dot and without a slot's suffix, so `system_a.sparse.img` is
named after system. An image adb sideload sends has no file name: where what it
holds does not tell its partition, the page lists every partition it can go to,
and it goes to the one you choose. The page shows the room each partition has
for the image, and a partition the image does not fit in can't be chosen. An
image in the sparse format is expanded as it is written. While a system update
waits to be merged, super and the logical partitions in it are not flashed.

### Online system updates and local Skyward image updates

![System update page](slides/en/out/05-updates.png)

System updates can still be downloaded online. **Skyward update** now reads a local `.img` file chosen from internal storage or a USB drive: after checking it is a Skyward image for this phone, the Xiaomi 18 only replaces the Skyward overlay inside the existing `vendor_boot` (cleaning the old Skyward overlay first and keeping the stock base). It never flashes the whole `vendor_boot`; whole-image flashing remains on the Install page.

### Backup and restore

![Back up the system, apps, photos and IMEI](slides/en/out/06-backup.png)

### File manager

![Manage the phone's files in Skyward](slides/en/out/07-files.png)

### Terminal

![Run a root shell right on the phone](slides/en/out/08-terminal.png)

### Connecting a computer

![Move files and flash partitions over USB](slides/en/out/09-computer.png)

### Wiping data

![Every choice says what it wipes](slides/en/out/10-wipe.png)

### Replacing the stock recovery

![Skyward does what the system asks](slides/en/out/11-requests.png)

### Search

![Type a few letters to find a feature](slides/en/out/12-search.png)

### Advanced

![When something breaks, fix it here first](slides/en/out/13-tools.png)

### About phone

![Check battery health and charge cycles](slides/en/out/14-specs.png)

### Other features

- Reboot to system, recovery, fastboot, bootloader or EDL, and switch slots
- On Xiaomi 18, automatically re-apply the `vendor_boot` recovery
  overlay after installs; manually patch slot A or B's `vendor_boot` from
  Settings, cleaning an old Skyward overlay and maintaining
  `skyward/overlay.manifest` dynamically
- Update Skyward itself from a local `.img` file instead of the network; on the
  Xiaomi 18 only the Skyward overlay inside the existing `vendor_boot`
  is replaced
- The `lineflash/` folder provides a fastboot batch script (`flash_skyward.bat`)
  with only Skyward overlay files rather than a full `vendor_boot`: it asks for
  active / A / B / both slots by number (or `--slot active|a|b|both`), forces
  old Skyward slots through `replace()` and stock slots through `apply()`,
  preserves the stock `vendor_boot` parts, and flashes them back; it prints
  timestamped logs to the shell and by default writes
  `lineflash/flash_skyward.log` (`--log` / `--no-log`), and by default keeps
  each processed slot's before/after images in `lineflash/bak` (`--keep` /
  `--no-keep`); whole-image `vendor_boot` flashing stays on the Install page.
  See the Chinese [lineflash guide](docs/lineflash.md)
- Block install-script reboot/shutdown commands from the Install page (on by default)
- Light and dark themes
- 15 languages: 简体中文, 繁體中文, English, Türkçe, Русский, Українська, Español,
  Português (Brasil), Bahasa Indonesia, Tiếng Việt, Deutsch, Français, Italiano,
  Polski and 日本語. Skyward starts in the system's language where it speaks it,
  and in English otherwise

### Without a system

![Skyward starts even without a system](slides/en/out/15-no-system.png)

</details>

<details>
<summary>Dual-boot layout and package format</summary>

## How dual boot works

Skyward installs a second system beside the one in the phone's own partitions,
whether that is HyperOS or a custom ROM, and switches between them from **Dual boot**
on its home page. The second system's root is a file in the data partition that the
filesystem may neither move nor delete, read and written through the partition
itself; the boot images of both systems are kept in another such file. A switch
writes only the boot and init_boot partitions of the slot that starts next, and
keeps each step on /metadata first, so a switch cut off by a loss of power is
finished when Skyward next starts. vendor_boot, dtbo, recovery, vbmeta, the firmware
and super stay as they are, and the second system starts with the installed
system's vendor_boot and dtbo.

Before anything else writes the boot partitions, Skyward puts the installed system's
boot images back: an install, a slot switch, fastboot, a factory reset, and a backup
or restore of the boot partitions. The second system waits while a system update is
still to be merged, and backups of the data partition leave it out.

A second system installs from a zip on the Install page, as any other package does:

| File | What it holds |
| --- | --- |
| `system.toml` | `id`, `name`, `version` and `filesystem`; `init`, the program the root starts with, `/sbin/init` unless given; `minimum`, the least room the root takes, in bytes |
| `boot.img` | The kernel the bootloader starts |
| `rootfs.img` | The root filesystem's image, of the `filesystem` named |
| `init_boot.img` | Only for a system with a first ramdisk of its own |

A system without an init_boot image of its own starts from one Skyward makes. Its
program loads the installed system's first-stage kernel modules the way that
system's first stage loads them, with their soft dependencies and the settings the
kernel command line gives them, finds the root in the data partition, mounts it and
starts `init` there. If anything stops it, it brings Skyward up, as a failed start
of the installed system ends in the recovery: it leaves the reason in misc, unpacks
the ramdisk of the slot's recovery partition over its own, as the kernel unpacks it
when the bootloader starts the recovery, and hands over to Skyward's first program,
so Skyward comes up however the bootloader treats a restart. Skyward shows why, and
the second system still starts next until the user switches on Dual boot. A start
that stops moving restarts into the recovery instead, and a phone restarted before
the hand-over finds the same request in misc at its next start, which brings
Skyward up before anything else. Where Skyward comes up neither way, the phone stays
where it stopped, and never starts the same again and again. A system with a first
ramdisk of its own finds Skyward's program at `/skyward/map`, which lays the root
out as a block device and prints its node. Each switch to the second system writes
its init_boot image with the program of the Skyward that switches, so an updated
Skyward starts it with the new program.

A running system switches by writing `boot-recovery` with
`--switch_system=installed`, or `--switch_system=` and the second system's `id`, to
misc, and restarting into recovery. Where the bootloader starts the slot again, as
some bootloaders do with a USB cable connected, Skyward's program finds the request in misc
at the next start and brings Skyward up before anything else.

</details>

## Build locally

Use Linux or WSL with Python 3.11+, the pinned [Rust toolchain](rust-toolchain.toml), Android NDK r29, cargo-ndk 4.1.2 and the lz4 CLI. Xiaomi 18 images also need the Python lz4 module. This example uses a local `OS4.0.8.0.XEQCNXM` stock image. Run it from the repository root.

### Build the phone-side `vendor_boot` image

Build the phone programs and packer first, then build and verify the image from the local stock `vendor_boot`; the output path must be unused.

```sh
cargo ndk -t arm64-v8a --platform 30 build --locked --release -p skyward
cargo build --locked --release -p skyward-pack
RUSTFLAGS="-C target-feature=+crt-static" cargo ndk -t arm64-v8a --platform 30 \
  build --locked --release -p skyward-system-init --target-dir target/system-init
mkdir -p tools
cp target/aarch64-linux-android/release/skyward target/release/skyward-pack tools/
cp target/system-init/aarch64-linux-android/release/system-init tools/

python3 scripts/build_local_vendor_boot.py \
  --version OS4.0.8.0.XEQCNXM \
  --stock stock/vendor_boot.img \
  --out out/venice/vendor_boot.img
```

The stock image's version must match `--version`; only `venice` is supported. The script builds and offline-verifies the image from the local stock `vendor_boot`.

### Generate the phone-side lineflash overlay directory

`lineflash/overlay/` can be generated from the repository sources without extracting files from a full `vendor_boot` image:

```sh
python3 scripts/build_lineflash_overlay.py \
  --version OS4.0.8.0.XEQCNXM \
  --stock stock/vendor_boot.img
```

The script reads `tools/skyward`, `tools/system-init`, `resources/fonts/`, `crates/skyward-pack/src/task_profiles.json`, `crates/skyward-pack/src/mtp.rc`, `resources/busybox/busybox`, `devices/venice.toml` and the local stock image identity, then writes `lineflash/overlay/`. `lineflash/flash_skyward.bat` and `lineflash/bin/` are maintained and uploaded directly in the repository; they are not generated by Python. See the [lineflash guide](docs/lineflash.md).

<details>
<summary>Testing, previews and translations</summary>

Tests and lints run on the computer; what runs only on the phone is linted for it:

```sh
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo ndk -t arm64-v8a --platform 30 clippy --locked --workspace --all-targets -- -D warnings
```

The tests whose names start with `on_the_phone` make filesystems, mount them and
set encryption keys, which only a phone does. With a phone in Skyward attached over
adb, its data partition open, `cargo ndk` pushes each test program to the phone and
runs it there, one test at a time:

```sh
cargo ndk -t arm64-v8a --platform 30 test -p skyward -p skyward-block -p skyward-files -p skyward-install -p skyward-mtp -p skyward-vab on_the_phone -- --test-threads=1
```

`skyward-preview` draws the pages on the computer, as PNG files, without a phone:
each page whole, as a long screenshot shows it, in the states it can be in, and the
screen at moments of touches and motion. `--lang` picks the language by a locale
such as `en` or `zh-TW`:

```sh
cargo run --release -p skyward-preview -- target/preview --lang en
```

### Translations

Each language's texts are one file in `crates/skyward-ui/locales`, named by its
locale: `tr.toml`, `pt-BR.toml`. `en.toml` is the reference, with a comment on
where each text shows. The build reads every file and stops on a text that is
missing, or that names a value in braces the English text does not.

To correct a translation, change its text in the language's file. To check how it
looks, draw the pages in that language with `skyward-preview --lang`. With each
page, it says which texts did not fit their place: `cut short in` for a text that
ends in an ellipsis, `set at 80% in` for a label set smaller to fit its key, button
or slider, `past the edge in` for a text that runs off the screen, and `overlap in`
for two texts that run into each other.

</details>

## Credits

This volunteer fork builds on Kirk Lin’s Rust recovery ([`kirklin/skyward`](https://github.com/kirklin/skyward)), the build and device adaptation work in [`yujianwudi/skyward`](https://github.com/yujianwudi/skyward), and a reference from `miyangyang/Skyward-madrid`. Thank you to these projects and everyone who tests builds and reports issues. This is not an official Xiaomi distribution.

## License

[AGPL-3.0-or-later](LICENSE)
