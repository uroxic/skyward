//! Skyward's recovery in a Xiaomi 18 series `vendor_boot`: the recovery
//! fragment inside the vendor boot image, holding stock recovery's ramdisk
//! with Skyward's files laid over it.
//!
//! A system update writes a new stock `vendor_boot`. Rather than putting an
//! old whole image back, this module takes the Skyward overlay out of the
//! running image before the install and lays it over the new stock recovery
//! fragment afterwards, rebuilding the vendor boot container and its local
//! AVB footer the way `scripts/build-madrid.py` does on a computer.

use crate::image;
use anyhow::{bail, ensure, Context, Result};
use sha2::{Digest, Sha256};
use skyward_bootimg::{lz4_legacy_hc, Entry, Ramdisk};
use skyward_config::ramdisk as paths;
use skyward_vab::Slot;
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{Cursor, Read};
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};

/// The partition that holds the recovery on these phones.
const PARTITION: &str = "vendor_boot";
/// The size of the vendor boot partition every Xiaomi 18 series build uses.
pub const SIZE: usize = 128 << 20;
const PAGE: usize = 4096;
const FOOTER_LEN: usize = 64;
const HEADER_SIZE: usize = 2128;
const AVB_HEADER_LEN: usize = 256;
const TABLE_SIZE: usize = 324;
const ENTRY_SIZE: usize = 108;
const TABLE_NUM: usize = 3;
const RECOVERY_FRAGMENT: u32 = 2;
/// The properties build-madrid.py leaves out of a Skyward prop.default so
/// package checks use the installed system's build, not the recovery's base.
const DROP_PROPS: [&[u8]; 3] =
    [b"ro.build.version.release", b"ro.build.version.security_patch", b"ro.vendor.build.security_patch"];
const SERVICE_RECOVERY: &[u8] = b"service recovery /system/bin/recovery";
const INIT_RC: &str = "system/etc/init/hw/init.rc";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    pub digest: [u8; 32],
    pub skyward: bool,
}

/// The files and links Skyward lays over a stock recovery ramdisk.
#[derive(Clone)]
pub struct Overlay {
    codename: String,
    files: BTreeMap<String, Entry>,
    links: Vec<(String, Vec<u8>)>,
    busybox: Option<Entry>,
    busybox_links: Vec<String>,
    manifest: Option<OverlayManifest>,
}

/// An explicit list of the paths a Skyward overlay added to or replaced in
/// vendor_boot, as recorded in `skyward/overlay.manifest`.
#[derive(Clone)]
struct OverlayManifest {
    entries: Vec<ManifestEntry>,
}

#[derive(Clone)]
struct ManifestEntry {
    path: String,
    replaced: bool,
}

impl OverlayManifest {
    fn parse(data: &[u8]) -> Result<OverlayManifest> {
        let text = std::str::from_utf8(data).context("Skyward overlay manifest is not UTF-8")?;
        let mut lines = text.lines();
        ensure!(lines.next() == Some("skyward-overlay-v1"), "unsupported Skyward overlay manifest");
        let mut entries = Vec::new();
        for line in lines {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (kind, path) = line.split_once(' ').context("Skyward overlay manifest line has no path")?;
            let replaced = match kind {
                "add" => false,
                "replace" => true,
                _ => bail!("unknown Skyward overlay manifest entry: {kind}"),
            };
            ensure!(
                !path.is_empty()
                    && !path.starts_with('/')
                    && !path.ends_with('/')
                    && !path.split('/').any(|part| part.is_empty() || part == "." || part == ".."),
                "bad path in Skyward overlay manifest: {path:?}"
            );
            entries.push(ManifestEntry { path: path.to_string(), replaced });
        }
        Ok(OverlayManifest { entries })
    }
}

/// A parsed vendor boot image, borrowed from the image it was read of.
struct Parts<'a> {
    header: &'a [u8],
    dtb: &'a [u8],
    bootconfig: &'a [u8],
    table: &'a [u8],
    frames: Vec<&'a [u8]>,
    recovery: usize,
    vbmeta: &'a [u8],
    desc: usize,
}

/// This recovery's overlay, held from the current slot's `vendor_boot`
/// before an install, and what each slot's partition held then, slot A first.
pub struct VendorKept {
    dir: PathBuf,
    overlay: Overlay,
    before: [Held; 2],
}

impl Overlay {
    /// Read Skyward's overlay out of a Skyward vendor boot image.
    pub fn from_vendor_boot(image: &[u8]) -> Result<Overlay> {
        let parts = parse(image)?;
        let rd = Ramdisk::decode(parts.frames[parts.recovery]).context("decode Skyward recovery ramdisk")?;
        Self::from_entries(&rd)
    }

    fn from_entries(rd: &Ramdisk) -> Result<Overlay> {
        let config_entry = rd.find(paths::CONFIG).context("the vendor_boot does not hold Skyward")?;
        let config = std::str::from_utf8(&config_entry.data).context("Skyward's device configuration is not UTF-8")?;
        let codename = skyward_config::codename(config).context("read Skyward's device configuration")?;
        let manifest = rd
            .find(paths::OVERLAY)
            .map(|entry| OverlayManifest::parse(&entry.data))
            .transpose()?;
        let mut files = BTreeMap::new();
        for name in [
            paths::RECOVERY,
            paths::SYSTEM_INIT,
            paths::CONFIG,
            paths::FONT,
            paths::MONO,
            paths::MONO_LICENSE,
            paths::TASK_PROFILES,
            paths::MTP_RC,
        ] {
            let entry = rd.find(name).with_context(|| format!("Skyward vendor_boot has no {name}"))?;
            files.insert(name.to_string(), entry.clone());
        }
        let mut links = Vec::new();
        for name in paths::COMMANDS {
            let target = rd
                .find(name)
                .filter(|e| e.mode & 0o170000 == 0o120000 && !e.data.is_empty())
                .map(|e| e.data.clone())
                .unwrap_or_else(|| b"recovery".to_vec());
            links.push((name.to_string(), target));
        }
        let busybox = rd.find(paths::BUSYBOX).cloned();
        let mut busybox_links = Vec::new();
        if busybox.is_some() {
            for entry in &rd.entries {
                if entry.name.starts_with("system/bin/")
                    && entry.mode & 0o170000 == 0o120000
                    && entry.data.as_slice() == b"busybox"
                {
                    busybox_links.push(entry.name.clone());
                }
            }
        }
        Ok(Overlay { codename, files, links, busybox, busybox_links, manifest })
    }

    /// Lay this overlay over the recovery ramdisk of a new stock vendor boot
    /// image, rebuilding the image and its local AVB footer.
    pub fn apply(&self, stock: &[u8]) -> Result<Vec<u8>> {
        self.apply_inner(stock, false)
    }

    /// Lay this overlay over a vendor boot that already holds Skyward:
    /// remove what the old overlay added, check that replaced stock paths
    /// this overlay will write, then apply this overlay over the remaining
    /// stock-like ramdisk as [`Overlay::apply`] does.
    pub fn replace(&self, existing: &[u8]) -> Result<Vec<u8>> {
        self.apply_inner(existing, true)
    }

    fn apply_inner(&self, base: &[u8], replace: bool) -> Result<Vec<u8>> {
        let parts = parse(base)?;
        let mut rd = Ramdisk::decode(parts.frames[parts.recovery]).context("decode recovery ramdisk")?;
        let old = if replace {
            ensure!(rd.find(paths::CONFIG).is_some(), "the vendor_boot does not hold Skyward");
            Some(Overlay::from_entries(&rd).context("read the existing Skyward overlay")?)
        } else {
            ensure!(rd.find(paths::CONFIG).is_none(), "the vendor_boot already holds Skyward");
            None
        };
        let init = rd.find(INIT_RC).with_context(|| format!("the recovery ramdisk has no {INIT_RC}"))?;
        ensure!(
            init.data.windows(SERVICE_RECOVERY.len()).any(|w| w == SERVICE_RECOVERY),
            "the recovery init does not start the expected recovery service"
        );
        let props = rd.find(paths::PROP_DEFAULT).with_context(|| format!("the recovery ramdisk has no {}", paths::PROP_DEFAULT))?;
        check_codename(&props.data, &self.codename)?;
        let filtered = drop_props(&props.data);
        if let Some(old) = &old {
            strip_old_overlay(&mut rd, old, self)?;
        }
        ensure!(rd.find(paths::CONFIG).is_none(), "the old Skyward overlay was not fully removed");
        let before = fingerprints(&rd);
        rd.replace(paths::PROP_DEFAULT, filtered)?;

        let recovery = self.files.get(paths::RECOVERY).with_context(|| format!("the overlay has no {}", paths::RECOVERY))?;
        ensure!(rd.find(paths::RECOVERY).is_some(), "the recovery ramdisk has no {}", paths::RECOVERY);
        ensure_entry(&mut rd, paths::RECOVERY, 0o100755, recovery.data.clone())?;
        for (name, mode) in [
            (paths::SYSTEM_INIT, 0o100755),
            (paths::CONFIG, 0o100644),
            (paths::FONT, 0o100644),
            (paths::MONO, 0o100644),
            (paths::MONO_LICENSE, 0o100644),
            (paths::MTP_RC, 0o100644),
        ] {
            let entry = self.files.get(name).with_context(|| format!("the overlay has no {name}"))?;
            ensure_entry(&mut rd, name, mode, entry.data.clone())?;
        }
        if rd.find(paths::TASK_PROFILES).is_none() {
            let entry = self.files.get(paths::TASK_PROFILES).with_context(|| format!("the overlay has no {}", paths::TASK_PROFILES))?;
            ensure_entry(&mut rd, paths::TASK_PROFILES, 0o100644, entry.data.clone())?;
        }
        for (name, target) in &self.links {
            ensure_entry(&mut rd, name, 0o120777, target.clone())?;
        }
        if let Some(busybox) = self.busybox.as_ref().filter(|_| rd.find(paths::BUSYBOX).is_none()) {
            ensure_entry(&mut rd, paths::BUSYBOX, 0o100755, busybox.data.clone())?;
            for name in &self.busybox_links {
                if rd.find(name).is_none() {
                    ensure_entry(&mut rd, name, 0o120777, b"busybox".to_vec())?;
                }
            }
        }
        write_manifest(&mut rd, &before)?;

        let archive = rd.archive().context("pack the recovery ramdisk")?;
        let fragment = lz4_legacy_hc(&archive);
        rebuild(&parts, fragment)
    }
}

/// The mode and content digest of every ramdisk entry, for telling which
/// entries an overlay step actually changed when it writes its manifest.
type Snapshot = BTreeMap<String, (u32, [u8; 32])>;

fn fingerprints(rd: &Ramdisk) -> Snapshot {
    rd.entries
        .iter()
        .map(|entry| {
            let digest: [u8; 32] = Sha256::digest(&entry.data).into();
            (entry.name.clone(), (entry.mode, digest))
        })
        .collect()
}

/// Write a manifest naming every entry that differs from `before`, so the
/// manifest always matches what this overlay actually added or replaced.
fn write_manifest(rd: &mut Ramdisk, before: &Snapshot) -> Result<()> {
    let mut changes: Vec<(String, bool)> = Vec::new();
    for entry in &rd.entries {
        if entry.name == paths::OVERLAY {
            continue;
        }
        let digest: [u8; 32] = Sha256::digest(&entry.data).into();
        let unchanged = before
            .get(&entry.name)
            .is_some_and(|(mode, old)| *mode == entry.mode && *old == digest);
        if !unchanged {
            changes.push((entry.name.clone(), before.contains_key(&entry.name)));
        }
    }
    changes.push((paths::OVERLAY.to_string(), before.contains_key(paths::OVERLAY)));
    changes.sort_by(|a, b| a.0.cmp(&b.0));
    let mut text = String::from("skyward-overlay-v1\n");
    for (path, replaced) in &changes {
        text.push_str(if *replaced { "replace " } else { "add " });
        text.push_str(path);
        text.push('\n');
    }
    ensure_entry(rd, paths::OVERLAY, 0o100644, text.into_bytes())
}

/// Take out what the old Skyward overlay added so `apply` sees a stock-like
/// ramdisk again. Paths the old manifest marks `add` are removed; for one it
/// marks `replace`, the new overlay must write that path itself, otherwise
/// the original stock content cannot be restored and the patch is refused.
/// Without a manifest an older Skyward is cleaned by its known paths and
/// its `skyward/` namespace. Everything outside the old overlay stays as it
/// is, and old replaced placeholders the new overlay owns are left for it to
/// overwrite.
fn strip_old_overlay(rd: &mut Ramdisk, old: &Overlay, new: &Overlay) -> Result<()> {
    let mut new_owned: HashSet<String> = new.files.keys().cloned().collect();
    new_owned.extend(new.links.iter().map(|(name, _)| name.clone()));
    new_owned.insert(paths::PROP_DEFAULT.to_string());
    new_owned.insert(paths::OVERLAY.to_string());
    if new.busybox.is_some() {
        new_owned.insert(paths::BUSYBOX.to_string());
    }
    new_owned.extend(new.busybox_links.iter().cloned());
    if let Some(manifest) = &old.manifest {
        for entry in &manifest.entries {
            if entry.replaced {
                if !new_owned.contains(&entry.path) {
                    bail!("the old Skyward overlay replaced {}, which this overlay cannot restore", entry.path);
                }
            } else {
                rd.entries.retain(|rd_entry| rd_entry.name != entry.path);
            }
        }
    } else {
        let known = [
            paths::SYSTEM_INIT,
            paths::CONFIG,
            paths::FONT,
            paths::MONO,
            paths::MONO_LICENSE,
            paths::TASK_PROFILES,
            paths::MTP_RC,
            paths::BUSYBOX,
            paths::OVERLAY,
        ];
        rd.entries.retain(|entry| {
            let name = entry.name.as_str();
            if known.contains(&name) {
                return false;
            }
            if entry.mode & 0o170000 == 0o120000
                && name.starts_with("system/bin/")
                && (entry.data.as_slice() == b"recovery" || entry.data.as_slice() == b"busybox")
            {
                return false;
            }
            true
        });
    }
    // The skyward/ namespace belongs to Skyward alone; clear any leftovers
    // even if an old manifest did not list them.
    rd.entries.retain(|entry| entry.name != "skyward" && !entry.name.starts_with("skyward/"));
    Ok(())
}

impl VendorKept {
    /// Hold this recovery out of the vendor_boot partitions among the links
    /// in `dir`, before an install; none when the partition of `current` does
    /// not hold Skyward.
    pub fn hold(dir: &Path, current: Slot) -> Result<Option<VendorKept>> {
        let (a, image_a) = read(&image::device(dir, PARTITION, Slot::A))?;
        let (b, image_b) = read(&image::device(dir, PARTITION, Slot::B))?;
        let (held, image) = match current {
            Slot::A => (a, &image_a),
            Slot::B => (b, &image_b),
        };
        if !held.skyward {
            return Ok(None);
        }
        let overlay = Overlay::from_vendor_boot(image).context("read this Skyward's overlay from vendor_boot")?;
        Ok(Some(VendorKept { dir: dir.to_path_buf(), overlay, before: [a, b] }))
    }

    /// The slots whose vendor_boot gets Skyward after an install, by what
    /// each holds before and after it and what starts next: the slot that
    /// starts next, unless it already holds Skyward; and any other the
    /// install wrote over with something that is not Skyward.
    pub fn wanted(&self, next: Slot) -> Result<Vec<Slot>> {
        let (a, _) = read(&image::device(&self.dir, PARTITION, Slot::A))?;
        let (b, _) = read(&image::device(&self.dir, PARTITION, Slot::B))?;
        Ok(wanted_slots(self.before, [a, b], next))
    }

    /// Patch and write Skyward back into the vendor_boot partitions of the
    /// `slots`, reading each back after; `progress` hears the bytes so far,
    /// of all.
    pub fn write(&self, slots: &[Slot], progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        let total = slots.len() as u64 * 2 * SIZE as u64;
        for (index, &slot) in slots.iter().enumerate() {
            let device = image::device(&self.dir, PARTITION, slot);
            let (_, stock) = read(&device)?;
            let patched = self.overlay.apply(&stock).with_context(|| format!("patch {}", device.display()))?;
            ensure!(patched.len() == SIZE, "the patched vendor_boot is {} bytes, not {SIZE}", patched.len());
            write_partition(&device, &patched, index as u64 * 2 * SIZE as u64, total, progress)?;
        }
        Ok(())
    }
}

/// The slots whose `vendor_boot` an update from an image writes: the slot
/// that starts next, and any other slot whose `vendor_boot` holds Skyward
/// now, slot A first.
pub fn update_slots(dir: &Path, next: Slot) -> Result<Vec<Slot>> {
    let mut slots = Vec::new();
    for slot in [Slot::A, Slot::B] {
        let (held, _) = read(&image::device(dir, PARTITION, slot))?;
        if slot == next || held.skyward {
            slots.push(slot);
        }
    }
    Ok(slots)
}

/// Update the `vendor_boot` of `slots` with the Skyward overlay from the
/// vendor_boot `image`, checking it is Skyward for `codename` and that each
/// slot's stock parts stay as they are; a slot that already holds Skyward
/// has its old overlay replaced, as [`Overlay::replace`] does. `progress`
/// hears the bytes written and read back so far, of all.
pub fn update_from_image(
    dir: &Path,
    image: &[u8],
    codename: &str,
    slots: &[Slot],
    progress: &mut dyn FnMut(u64, u64),
) -> Result<()> {
    let overlay = Overlay::from_vendor_boot(image).context("read Skyward's overlay from the image")?;
    ensure!(
        overlay.codename == codename,
        "the image is Skyward for {}, not for {codename}",
        overlay.codename
    );
    let total = slots.len() as u64 * 2 * SIZE as u64;
    for (index, &slot) in slots.iter().enumerate() {
        let device = image::device(dir, PARTITION, slot);
        let (held, existing) = read(&device)?;
        let patched = if held.skyward {
            overlay.replace(&existing).with_context(|| format!("update Skyward in {}", device.display()))?
        } else {
            overlay.apply(&existing).with_context(|| format!("patch {}", device.display()))?
        };
        ensure!(patched.len() == SIZE, "the patched vendor_boot is {} bytes, not {SIZE}", patched.len());
        let base = index as u64 * 2 * SIZE as u64;
        write_partition(&device, &patched, base, total, progress)?;
    }
    Ok(())
}

/// Patch `target`'s vendor_boot with the overlay of the Skyward in `current`'s
/// vendor_boot, reading it back. A target that already holds Skyward is
/// overwritten with `current`'s Skyward; only the log records that.
pub fn patch_slot(dir: &Path, current: Slot, target: Slot) -> Result<()> {
    let source = image::device(dir, PARTITION, current);
    let (held, image) = read(&source)?;
    ensure!(held.skyward, "the current slot's vendor_boot does not hold Skyward");
    let device = image::device(dir, PARTITION, target);
    let (target_held, existing) = read(&device)?;
    let overlay = Overlay::from_vendor_boot(&image).context("read Skyward's overlay from vendor_boot")?;
    let patched = if target_held.skyward {
        let _ = skyward_sys::kmsg(&format!(
            "vendor_boot: slot {} already holds Skyward, replacing it with the running Skyward",
            target.letter()
        ));
        overlay.replace(&existing).with_context(|| format!("replace Skyward in {}", device.display()))?
    } else {
        overlay.apply(&existing).with_context(|| format!("patch {}", device.display()))?
    };
    ensure!(patched.len() == SIZE, "the patched vendor_boot is {} bytes, not {SIZE}", patched.len());
    let total = 2 * SIZE as u64;
    write_partition(&device, &patched, 0, total, &mut |_, _| {})?;
    Ok(())
}

/// The slots that get Skyward back, as `keep::restore` does for a recovery
/// partition.
pub fn wanted_slots(before: [Held; 2], after: [Held; 2], next: Slot) -> Vec<Slot> {
    [Slot::A, Slot::B]
        .into_iter()
        .filter(|&slot| {
            let k = slot.number() as usize;
            match slot == next {
                true => !after[k].skyward,
                false => after[k].digest != before[k].digest && !after[k].skyward,
            }
        })
        .collect()
}

/// Whether the whole vendor_boot partition at `path` holds a Skyward vendor
/// boot image, and its digest.
fn read(path: &Path) -> Result<(Held, Vec<u8>)> {
    let mut file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    image::drop_cache(&file).with_context(|| format!("drop the cached pages of {}", path.display()))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).with_context(|| format!("read {}", path.display()))?;
    let skyward = is_skyward(&bytes).with_context(|| format!("look into {}", path.display()))?;
    Ok((Held { digest: Sha256::digest(&bytes).into(), skyward }, bytes))
}

/// Whether `image` is a vendor_boot that holds Skyward.
pub fn is_skyward(image: &[u8]) -> Result<bool> {
    let Ok(parts) = parse(image) else { return Ok(false) };
    let Ok(rd) = Ramdisk::decode(parts.frames[parts.recovery]) else { return Ok(false) };
    Ok(rd.find(paths::CONFIG).is_some())
}

fn write_partition(device: &Path, image: &[u8], base: u64, total: u64, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
    use std::os::unix::fs::FileTypeExt;
    // vendor_boot is marked read-only where the system is written; let it be
    // written while the patched image goes in.
    const BLKROSET: u64 = 0x125d;
    let file = File::open(device).with_context(|| format!("open {}", device.display()))?;
    if file.metadata().with_context(|| format!("stat {}", device.display()))?.file_type().is_block_device() {
        let mut writable: libc::c_int = 0;
        if unsafe { libc::ioctl(file.as_raw_fd(), BLKROSET as _, &mut writable) } != 0 {
            return Err(std::io::Error::last_os_error()).with_context(|| format!("let {} be written", device.display()));
        }
    }
    let devices = [device.to_path_buf()];
    let mut cursor = Cursor::new(image);
    image::flash(&mut cursor, image.len() as u64, &devices, &mut |done, _| progress(base + done, total))
}

fn parse(image: &[u8]) -> Result<Parts<'_>> {
    ensure!(image.len() == SIZE, "vendor_boot is {} bytes, not {SIZE}", image.len());
    ensure!(image.starts_with(b"VNDRBOOT"), "not a vendor_boot image");
    ensure!(read_u32_le(image, 8)? == 4, "vendor_boot is not version 4");
    ensure!(read_u32_le(image, 12)? == PAGE as u32, "vendor_boot page size is not 4096");
    let ramdisk_size = read_u32_le(image, 24)? as usize;
    let header_size = read_u32_le(image, 2096)? as usize;
    let dtb_size = read_u32_le(image, 2100)? as usize;
    let table_size = read_u32_le(image, 2112)? as usize;
    let table_num = read_u32_le(image, 2116)? as usize;
    let entry_size = read_u32_le(image, 2120)? as usize;
    let bootconfig_size = read_u32_le(image, 2124)? as usize;
    ensure!(
        header_size == HEADER_SIZE && dtb_size > 0 && bootconfig_size > 0 && table_size == TABLE_SIZE && table_num == TABLE_NUM && entry_size == ENTRY_SIZE,
        "unsupported vendor_boot layout"
    );
    let r = align(header_size);
    let d = align(r.checked_add(ramdisk_size).context("vendor_boot ramdisk size overflows")?);
    let t = align(d.checked_add(dtb_size).context("vendor_boot dtb size overflows")?);
    let b = align(t.checked_add(table_size).context("vendor_boot table size overflows")?);
    let body_len = align(b.checked_add(bootconfig_size).context("vendor_boot bootconfig size overflows")?);
    ensure!(body_len + FOOTER_LEN <= SIZE, "vendor_boot sections run past the partition");

    let footer_at = SIZE - FOOTER_LEN;
    ensure!(&image[footer_at..footer_at + 4] == b"AVBf".as_slice(), "no AVB footer in the stock vendor_boot");
    let footer_major = read_u32_be(image, footer_at + 4)?;
    let footer_minor = read_u32_be(image, footer_at + 8)?;
    let length = read_u64_be(image, footer_at + 12)? as usize;
    let vbmeta_offset = read_u64_be(image, footer_at + 20)? as usize;
    let vbmeta_size = read_u64_be(image, footer_at + 28)? as usize;
    ensure!(footer_major == 1 && footer_minor == 0, "unsupported AVB footer version");
    ensure!(length == body_len, "AVB footer image size {length} does not match the layout's {body_len}");
    ensure!(vbmeta_offset == body_len, "AVB footer vbmeta offset {vbmeta_offset} is not {body_len}");
    ensure!((256..=SIZE).contains(&vbmeta_size), "AVB footer vbmeta has an invalid size");
    ensure!(
        vbmeta_offset.checked_add(vbmeta_size).is_some_and(|end| end <= footer_at && end <= SIZE - PAGE)
            && align(vbmeta_size).checked_add(PAGE).is_some_and(|end| vbmeta_offset.checked_add(end).is_some_and(|end| end <= SIZE)),
        "vendor_boot vbmeta does not fit in the partition"
    );
    let vbmeta = &image[vbmeta_offset..vbmeta_offset + vbmeta_size];
    ensure!(image[vbmeta_offset + vbmeta_size..footer_at].iter().all(|&b| b == 0), "unexpected data after vendor_boot vbmeta");
    ensure!(vbmeta.starts_with(b"AVB0"), "vendor_boot footer does not point at a vbmeta image");
    ensure!(vbmeta[12..20].iter().all(|&b| b == 0) && read_u32_be(vbmeta, 28)? == 0, "unexpected signed vendor_boot vbmeta");
    let descriptors_offset = read_u64_be(vbmeta, 96)? as usize;
    let desc = AVB_HEADER_LEN.checked_add(descriptors_offset).context("vendor_boot vbmeta descriptor offset overflows")?;
    ensure!(desc.checked_add(208).is_some_and(|end| end <= vbmeta.len()), "vendor_boot vbmeta has no hash descriptor");
    ensure!(read_u64_be(vbmeta, desc)? == 2, "vendor_boot vbmeta's first descriptor is not a hash descriptor");
    ensure!(read_u64_be(vbmeta, desc + 8)? == 192, "unexpected vendor_boot hash descriptor size");
    ensure!(read_u64_be(vbmeta, desc + 16)? == body_len as u64, "vendor_boot hash descriptor does not cover the image");
    ensure!(trim_nul(&vbmeta[desc + 24..desc + 56]) == b"sha256".as_slice(), "vendor_boot hash descriptor is not SHA-256");
    ensure!(
        read_u32_be(vbmeta, desc + 56)? == 11
            && read_u32_be(vbmeta, desc + 60)? == 32
            && read_u32_be(vbmeta, desc + 64)? == 32,
        "unexpected vendor_boot hash descriptor fields"
    );
    ensure!(&vbmeta[desc + 132..desc + 143] == b"vendor_boot".as_slice(), "vendor_boot hash descriptor names another partition");
    let salt = &vbmeta[desc + 143..desc + 175];
    let digest = &vbmeta[desc + 175..desc + 207];
    let computed = Sha256::new().chain_update(salt).chain_update(&image[..body_len]).finalize();
    ensure!(&computed[..] == digest, "vendor_boot local AVB digest mismatch");

    let table = &image[t..t + table_size];
    let expected = [(1u32, &b""[..]), (2u32, &b"recovery"[..]), (0u32, &b"16K"[..])];
    let mut frames = Vec::with_capacity(table_num);
    let mut recovery = None;
    let mut covered = 0usize;
    for (i, &(expected_kind, expected_name)) in expected.iter().enumerate() {
        let at = i * entry_size;
        let len = read_u32_le(table, at)? as usize;
        let off = read_u32_le(table, at + 4)? as usize;
        let kind = read_u32_le(table, at + 8)?;
        let raw_name = &table[at + 12..at + 44];
        let name = &raw_name[..raw_name.iter().position(|&b| b == 0).unwrap_or(raw_name.len())];
        ensure!(len > 0 && off == covered && off.checked_add(len).is_some_and(|end| end <= ramdisk_size), "invalid vendor_boot fragment bounds");
        ensure!(kind == expected_kind && name == expected_name, "unexpected vendor_boot fragment table");
        if kind == RECOVERY_FRAGMENT {
            recovery = Some(i);
        }
        frames.push(&image[r + off..r + off + len]);
        covered += len;
    }
    ensure!(covered == ramdisk_size, "vendor_boot fragment table does not cover the ramdisk");
    let recovery = recovery.context("vendor_boot has no recovery fragment")?;
    Ok(Parts {
        header: &image[..HEADER_SIZE],
        dtb: &image[d..d + dtb_size],
        bootconfig: &image[b..b + bootconfig_size],
        table,
        frames,
        recovery,
        vbmeta,
        desc,
    })
}

fn rebuild(parts: &Parts<'_>, recovery: Vec<u8>) -> Result<Vec<u8>> {
    let mut frames: Vec<Vec<u8>> = parts.frames.iter().map(|f| f.to_vec()).collect();
    frames[parts.recovery] = recovery;
    let mut table = parts.table.to_vec();
    let mut total = 0usize;
    for (i, frame) in frames.iter().enumerate() {
        let len = u32::try_from(frame.len()).context("vendor_boot fragment is too large")?;
        let off = u32::try_from(total).context("vendor_boot ramdisk is too large")?;
        write_u32_le(&mut table, i * ENTRY_SIZE, len);
        write_u32_le(&mut table, i * ENTRY_SIZE + 4, off);
        total = total.checked_add(frame.len()).context("vendor_boot ramdisk size overflows")?;
    }
    let mut header = parts.header.to_vec();
    write_u32_le(&mut header, 24, u32::try_from(total).context("vendor_boot ramdisk is too large")?);
    let ramdisk: Vec<u8> = frames.concat();

    let mut body = Vec::new();
    append_padded(&mut body, &header);
    append_padded(&mut body, &ramdisk);
    append_padded(&mut body, parts.dtb);
    append_padded(&mut body, &table);
    append_padded(&mut body, parts.bootconfig);
    body.resize(align(body.len()), 0);
    let length = body.len();
    let vbmeta_offset = align(length);
    ensure!(
        align(parts.vbmeta.len()).checked_add(PAGE).is_some_and(|end| vbmeta_offset.checked_add(end).is_some_and(|end| end <= SIZE)),
        "the patched vendor_boot does not fit in {SIZE} bytes"
    );

    let mut vbmeta = parts.vbmeta.to_vec();
    let desc = parts.desc;
    write_u64_be(&mut vbmeta, desc + 16, length as u64);
    let salt = vbmeta[desc + 143..desc + 175].to_vec();
    let digest = Sha256::new().chain_update(&salt).chain_update(&body).finalize();
    vbmeta[desc + 175..desc + 207].copy_from_slice(&digest);

    let mut out = Vec::with_capacity(SIZE);
    out.extend_from_slice(&body);
    out.resize(vbmeta_offset, 0);
    out.extend_from_slice(&vbmeta);
    ensure!(out.len() <= SIZE - FOOTER_LEN, "the patched vendor_boot leaves no room for its AVB footer");
    out.resize(SIZE - FOOTER_LEN, 0);
    out.extend_from_slice(b"AVBf");
    out.extend_from_slice(&1u32.to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&(length as u64).to_be_bytes());
    out.extend_from_slice(&(vbmeta_offset as u64).to_be_bytes());
    out.extend_from_slice(&(vbmeta.len() as u64).to_be_bytes());
    out.resize(SIZE, 0);
    Ok(out)
}

fn append_padded(out: &mut Vec<u8>, blob: &[u8]) {
    out.resize(align(out.len()), 0);
    out.extend_from_slice(blob);
}

fn align(n: usize) -> usize {
    n.next_multiple_of(PAGE)
}

fn ensure_entry(rd: &mut Ramdisk, name: &str, mode: u32, data: Vec<u8>) -> Result<()> {
    if let Some(entry) = rd.entries.iter_mut().find(|e| e.name == name) {
        let kind = entry.mode & 0o170000;
        ensure!(kind == 0o100000 || kind == 0o120000, "{name} in the stock recovery ramdisk is neither a file nor a link");
        entry.mode = mode;
        entry.data = data;
        return Ok(());
    }
    let parts: Vec<&str> = name.split('/').collect();
    let mut parent = String::new();
    for part in &parts[..parts.len().saturating_sub(1)] {
        if !parent.is_empty() {
            parent.push('/');
        }
        parent.push_str(part);
        match rd.entries.iter().find(|e| e.name == parent) {
            Some(e) if e.mode & 0o170000 == 0o040000 => {}
            Some(_) => bail!("{parent} in the stock recovery ramdisk is not a directory"),
            None => rd.entries.push(Entry {
                name: parent.clone(),
                mode: 0o040755,
                uid: 0,
                gid: 0,
                mtime: 0,
                nlink: 2,
                dev: (0, 0),
                rdev: (0, 0),
                data: Vec::new(),
            }),
        }
    }
    rd.entries.push(Entry { name: name.to_string(), mode, uid: 0, gid: 0, mtime: 0, nlink: 1, dev: (0, 0), rdev: (0, 0), data });
    Ok(())
}

fn check_codename(props: &[u8], expected: &str) -> Result<()> {
    let prefix = b"ro.product.system.device=";
    let mut found: Vec<&[u8]> = Vec::new();
    for line in props.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Some(value) = line.strip_prefix(prefix) {
            found.push(value);
        }
    }
    ensure!(found.len() == 1 && found[0] == expected.as_bytes(), "the stock vendor_boot is not for {expected}");
    Ok(())
}

fn drop_props(props: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(props.len());
    for line in props.split_inclusive(|&b| b == b'\n') {
        let key = line.split(|&b| b == b'=').next().unwrap_or(line);
        if !DROP_PROPS.contains(&key) {
            out.extend_from_slice(line);
        }
    }
    out
}

fn trim_nul(bytes: &[u8]) -> &[u8] {
    &bytes[..bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len())]
}

fn read_u32_le(bytes: &[u8], at: usize) -> Result<u32> {
    let raw = bytes.get(at..at + 4).with_context(|| format!("read u32 at {at}"))?;
    Ok(u32::from_le_bytes(raw.try_into().unwrap()))
}

fn read_u32_be(bytes: &[u8], at: usize) -> Result<u32> {
    let raw = bytes.get(at..at + 4).with_context(|| format!("read u32 at {at}"))?;
    Ok(u32::from_be_bytes(raw.try_into().unwrap()))
}

fn read_u64_be(bytes: &[u8], at: usize) -> Result<u64> {
    let raw = bytes.get(at..at + 8).with_context(|| format!("read u64 at {at}"))?;
    Ok(u64::from_be_bytes(raw.try_into().unwrap()))
}

fn write_u32_le(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_u64_be(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;
    use skyward_bootimg::lz4_legacy;
    use std::io::Write;

    const SALT: [u8; 32] = [0x5a; 32];
    const CODENAME: &str = "venice";

    fn check(ok: bool, what: &str) {
        assert!(ok, "{what}");
    }

    fn cpio_bytes(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, mode, data) in entries {
            let mut b = cpio::NewcBuilder::new(name).mode(*mode).write(out, data.len() as u32);
            b.write_all(data).unwrap();
            out = b.finish().unwrap();
        }
        cpio::newc::trailer(out).unwrap()
    }

    fn put_u32_le(bytes: &mut [u8], at: usize, v: u32) {
        write_u32_le(bytes, at, v);
    }

    fn put_u32_be(bytes: &mut [u8], at: usize, v: u32) {
        bytes[at..at + 4].copy_from_slice(&v.to_be_bytes());
    }

    /// A valid vendor_boot image of the exact layout the Xiaomi 18 builder
    /// makes, with the given recovery cpio entries.
    fn vendor_boot(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let recovery_fragment = lz4_legacy(&cpio_bytes(entries));
        let frames = [b"platform-fragment".as_slice(), &recovery_fragment, b"16k-fragment".as_slice()];
        let total: usize = frames.iter().map(|f| f.len()).sum();
        let r = align(HEADER_SIZE);
        let d = align(r + total);
        let dtb = b"device-tree";
        let t = align(d + dtb.len());
        let table_size = TABLE_SIZE;
        let b = align(t + table_size);
        let bootconfig = b"androidboot.test=1";
        let length = align(b + bootconfig.len());
        let mut image = vec![0u8; SIZE];
        image[..8].copy_from_slice(b"VNDRBOOT");
        put_u32_le(&mut image, 8, 4);
        put_u32_le(&mut image, 12, PAGE as u32);
        put_u32_le(&mut image, 24, total as u32);
        put_u32_le(&mut image, 2096, HEADER_SIZE as u32);
        put_u32_le(&mut image, 2100, dtb.len() as u32);
        put_u32_le(&mut image, 2112, table_size as u32);
        put_u32_le(&mut image, 2116, TABLE_NUM as u32);
        put_u32_le(&mut image, 2120, ENTRY_SIZE as u32);
        put_u32_le(&mut image, 2124, bootconfig.len() as u32);
        let mut off = 0usize;
        let names = ["", "recovery", "16K"];
        let kinds = [1u32, 2u32, 0u32];
        for (i, frame) in frames.iter().enumerate() {
            image[r + off..r + off + frame.len()].copy_from_slice(frame);
            let at = t + i * ENTRY_SIZE;
            put_u32_le(&mut image, at, frame.len() as u32);
            put_u32_le(&mut image, at + 4, off as u32);
            put_u32_le(&mut image, at + 8, kinds[i]);
            image[at + 12..at + 12 + names[i].len()].copy_from_slice(names[i].as_bytes());
            off += frame.len();
        }
        image[d..d + dtb.len()].copy_from_slice(dtb);
        image[b..b + bootconfig.len()].copy_from_slice(bootconfig);

        let vbmeta_offset = align(length);
        let mut vbmeta = vec![0u8; 640];
        let aux = (vbmeta.len() - AVB_HEADER_LEN) as u32;
        vbmeta[..4].copy_from_slice(b"AVB0");
        put_u32_be(&mut vbmeta, 4, 1);
        put_u32_be(&mut vbmeta, 8, 0);
        put_u32_be(&mut vbmeta, 20, aux);
        put_u32_be(&mut vbmeta, 28, 0);
        write_u64_be(&mut vbmeta, 96, 0);
        write_u64_be(&mut vbmeta, 104, 208);
        write_u64_be(&mut vbmeta, 112, 7);
        let desc = AVB_HEADER_LEN;
        write_u64_be(&mut vbmeta, desc, 2);
        write_u64_be(&mut vbmeta, desc + 8, 192);
        write_u64_be(&mut vbmeta, desc + 16, length as u64);
        vbmeta[desc + 24..desc + 30].copy_from_slice(b"sha256");
        put_u32_be(&mut vbmeta, desc + 56, 11);
        put_u32_be(&mut vbmeta, desc + 60, 32);
        put_u32_be(&mut vbmeta, desc + 64, 32);
        vbmeta[desc + 132..desc + 143].copy_from_slice(b"vendor_boot");
        vbmeta[desc + 143..desc + 175].copy_from_slice(&SALT);
        let digest = Sha256::new().chain_update(SALT).chain_update(&image[..length]).finalize();
        vbmeta[desc + 175..desc + 207].copy_from_slice(&digest);
        image[vbmeta_offset..vbmeta_offset + vbmeta.len()].copy_from_slice(&vbmeta);
        let footer_at = SIZE - FOOTER_LEN;
        image[footer_at..footer_at + 4].copy_from_slice(b"AVBf");
        image[footer_at + 4..footer_at + 8].copy_from_slice(&1u32.to_be_bytes());
        image[footer_at + 8..footer_at + 12].copy_from_slice(&0u32.to_be_bytes());
        image[footer_at + 12..footer_at + 20].copy_from_slice(&(length as u64).to_be_bytes());
        image[footer_at + 20..footer_at + 28].copy_from_slice(&(vbmeta_offset as u64).to_be_bytes());
        image[footer_at + 28..footer_at + 36].copy_from_slice(&(vbmeta.len() as u64).to_be_bytes());
        image
    }

    fn props() -> Vec<u8> {
        b"ro.product.system.device=venice\nro.build.version.release=17\nro.build.version.incremental=NEW\nro.build.version.security_patch=2026-12-01\nro.vendor.build.security_patch=2026-12-01\nro.secure=1\n".to_vec()
    }

    fn overlay_entries() -> Vec<(&'static str, u32, Vec<u8>)> {
        let config = format!("[device]\ncodename = \"{CODENAME}\"\n");
        vec![
            ("system/etc/init/hw/init.rc", 0o100644, b"service recovery /system/bin/recovery\n".to_vec()),
            (paths::PROP_DEFAULT, 0o100644, props()),
            ("system/bin/recovery", 0o100644, b"skyward binary".to_vec()),
            ("stock-only", 0o100644, b"keep me".to_vec()),
            (paths::SYSTEM_INIT, 0o100755, b"skyward init".to_vec()),
            (paths::CONFIG, 0o100644, config.into_bytes()),
            (paths::FONT, 0o100644, b"font".to_vec()),
            (paths::MONO, 0o100644, b"mono".to_vec()),
            (paths::MONO_LICENSE, 0o100644, b"license".to_vec()),
            (paths::TASK_PROFILES, 0o100644, b"profiles".to_vec()),
            (paths::MTP_RC, 0o100644, b"mtp".to_vec()),
            (paths::BUSYBOX, 0o100755, b"busybox binary".to_vec()),
        ]
    }

    fn make(entries: &[(&str, u32, Vec<u8>)]) -> Vec<u8> {
        let refs: Vec<(&str, u32, &[u8])> = entries.iter().map(|(n, m, d)| (*n, *m, d.as_slice())).collect();
        vendor_boot(&refs)
    }

    fn manifest_lines(lines: &[&str]) -> Vec<u8> {
        let mut text = String::from("skyward-overlay-v1\n");
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
        text.into_bytes()
    }

    fn entries_of(image: &[u8]) -> BTreeMap<String, (u32, Vec<u8>)> {
        let parts = parse(image).unwrap();
        let rd = Ramdisk::decode(parts.frames[parts.recovery]).unwrap();
        rd.entries.into_iter().map(|e| (e.name, (e.mode, e.data))).collect()
    }

    #[test]
    fn overlay_keeps_skyward_but_uses_the_new_stocks_other_files_and_props() {
        let old: Vec<(&str, u32, Vec<u8>)> = overlay_entries();
        let mut old_entries = old.clone();
        old_entries.push(("system/bin/7za", 0o120777, b"recovery".to_vec()));
        old_entries.push(("system/bin/awk", 0o120777, b"busybox".to_vec()));
        old_entries.push(("system/bin/wget", 0o120777, b"busybox".to_vec()));
        old_entries.push(("system/bin/recovery-helper", 0o100644, b"old helper".to_vec()));
        let old = make(&old_entries);
        check(is_skyward(&old).unwrap(), "the old image is Skyward");

        let overlay = Overlay::from_vendor_boot(&old).unwrap();
        let mut new_entries: Vec<(&str, u32, Vec<u8>)> = vec![
            ("system/etc/init/hw/init.rc", 0o100644, b"service recovery /system/bin/recovery\nnew line\n".to_vec()),
            (paths::PROP_DEFAULT, 0o100644, props()),
            ("system/bin/recovery", 0o100644, b"new stock recovery".to_vec()),
            ("new-stock-only", 0o100644, b"new".to_vec()),
        ];
        // New stock already ships its own task_profiles; ours must not replace it.
        new_entries.push((paths::TASK_PROFILES, 0o100644, b"new stock profiles".to_vec()));
        let new = make(&new_entries);
        check(!is_skyward(&new).unwrap(), "the new image is stock");
        let patched = overlay.apply(&new).unwrap();
        check(is_skyward(&patched).unwrap(), "the patched image is Skyward");
        let got = entries_of(&patched);
        check(got["new-stock-only"].1.as_slice() == b"new", "the new stock's own file stayed");
        check(got[paths::RECOVERY].0 == 0o100755 && got[paths::RECOVERY].1.as_slice() == b"skyward binary", "the overlay's recovery binary went in");
        check(got[paths::TASK_PROFILES].1.as_slice() == b"new stock profiles", "new stock profiles stayed");
        check(got["system/bin/7za"].0 == 0o120777 && got["system/bin/7za"].1.as_slice() == b"recovery", "the helper link is there");
        check(got[paths::BUSYBOX].0 == 0o100755 && got[paths::BUSYBOX].1.as_slice() == b"busybox binary", "busybox binary went in");
        check(got["system/bin/awk"].0 == 0o120777 && got["system/bin/awk"].1.as_slice() == b"busybox", "awk links to busybox");
        check(got["system/bin/wget"].0 == 0o120777 && got["system/bin/wget"].1.as_slice() == b"busybox", "wget links to busybox");
        check(!got.contains_key("system/bin/recovery-helper"), "old stock-only helper is not carried over");
        let new_props = String::from_utf8(got[paths::PROP_DEFAULT].1.clone()).unwrap();
        check(!new_props.contains("ro.build.version.release"), "the version property was dropped");
        check(!new_props.contains("security_patch"), "the patch properties were dropped");
        check(new_props.contains("ro.product.system.device=venice"), "the device property stayed");
        check(new_props.contains("ro.build.version.incremental=NEW"), "the new build property stayed");
        let parts = parse(&patched).unwrap();
        check(
            parts.frames[0] == b"platform-fragment".as_slice()
                && parts.dtb == b"device-tree".as_slice()
                && parts.bootconfig == b"androidboot.test=1".as_slice(),
            "stock non-recovery parts stayed",
        );
        check(parts.frames.len() == 3 && parts.frames[2] == b"16k-fragment".as_slice(), "the stock 16K fragment stayed");
        check(parts.vbmeta[112..120].to_vec() == vec![0, 0, 0, 0, 0, 0, 0, 7], "the rollback index stayed");
    }

    #[test]
    fn busybox_does_not_replace_an_applet_the_new_stock_has() {
        let mut old_entries = overlay_entries();
        old_entries.push(("system/bin/awk", 0o120777, b"busybox".to_vec()));
        old_entries.push(("system/bin/wget", 0o120777, b"busybox".to_vec()));
        let old = make(&old_entries);
        let overlay = Overlay::from_vendor_boot(&old).unwrap();
        let mut new_entries = overlay_entries();
        new_entries.retain(|(name, _, _)| *name != paths::BUSYBOX && *name != paths::CONFIG);
        new_entries.push(("system/bin/awk", 0o100644, b"new stock awk".to_vec()));
        let new = make(&new_entries);
        let patched = overlay.apply(&new).unwrap();
        let got = entries_of(&patched);
        check(got["system/bin/awk"].0 == 0o100644 && got["system/bin/awk"].1.as_slice() == b"new stock awk", "stock awk stayed");
        check(got["system/bin/wget"].0 == 0o120777 && got["system/bin/wget"].1.as_slice() == b"busybox", "missing wget linked");
        check(got[paths::BUSYBOX].1.as_slice() == b"busybox binary", "busybox added");
    }

    #[test]
    fn a_wrong_device_or_unknown_layout_is_refused() {
        let old = make(&overlay_entries());
        let overlay = Overlay::from_vendor_boot(&old).unwrap();
        let mut wrong = overlay_entries();
        wrong[1].2 = b"ro.product.system.device=other\n".to_vec();
        let wrong = make(&wrong);
        check(overlay.apply(&wrong).is_err(), "another phone's vendor_boot is refused");
        let mut bad_layout = old.clone();
        put_u32_le(&mut bad_layout, 2116, 2);
        check(parse(&bad_layout).is_err(), "an unsupported fragment count is refused");
    }

    #[test]
    fn wanted_slots_match_the_recovery_partition_rule() {
        let a = Held { digest: [1; 32], skyward: true };
        let other = Held { digest: [3; 32], skyward: false };
        let stock = Held { digest: [4; 32], skyward: false };
        check(wanted_slots([a, other], [a, stock], Slot::B) == [Slot::B], "a system update to slot B");
        check(wanted_slots([a, other], [a, other], Slot::B) == [Slot::B], "slot B already held another build");
        check(wanted_slots([a, other], [a, other], Slot::A).is_empty(), "a package that left vendor_boot alone");
        check(wanted_slots([a, other], [stock, other], Slot::A) == [Slot::A], "an overwritten current slot");
        check(wanted_slots([a, other], [stock, stock], Slot::A) == [Slot::A, Slot::B], "both overwritten");
    }

    #[test]
    fn manual_patch_writes_a_stock_slot_and_overwrites_a_skyward_slot() {
        let dir = tempfile::tempdir().unwrap();
        let mut first_entries = overlay_entries();
        first_entries.push(("system/bin/awk", 0o120777, b"busybox".to_vec()));
        first_entries.push(("system/bin/wget", 0o120777, b"busybox".to_vec()));
        let first = make(&first_entries);
        let mut stock_entries = overlay_entries();
        stock_entries.retain(|(name, _, _)| *name != paths::CONFIG && *name != paths::BUSYBOX);
        let stock = make(&stock_entries);
        std::fs::write(dir.path().join("vendor_boot_a"), &first).unwrap();
        std::fs::write(dir.path().join("vendor_boot_b"), &stock).unwrap();
        patch_slot(dir.path(), Slot::A, Slot::B).unwrap();
        let patched = std::fs::read(dir.path().join("vendor_boot_b")).unwrap();
        check(is_skyward(&patched).unwrap(), "slot B now holds Skyward");
        let got = entries_of(&patched);
        check(got[paths::RECOVERY].1 == b"skyward binary", "with the current Skyward binary");
        check(got["system/bin/awk"].1 == b"busybox", "with the busybox applet link");

        // A newer Skyward on slot A overwrites the Skyward slot B already
        // holds, BusyBox and task profiles included, and clears leftovers
        // an older Skyward overlay left in B.
        let mut stale_entries = first_entries.clone();
        stale_entries.push(("skyward/old-extra", 0o100644, b"old stale file".to_vec()));
        stale_entries.push(("system/etc/old-branch.conf", 0o100644, b"old branch config".to_vec()));
        stale_entries.push(("system/bin/oldtool", 0o120777, b"recovery".to_vec()));
        stale_entries.push(("system/bin/oldapplet", 0o120777, b"busybox".to_vec()));
        stale_entries.push((
            paths::OVERLAY,
            0o100644,
            manifest_lines(&[
                "add skyward/old-extra",
                "add system/etc/old-branch.conf",
                "add system/bin/oldtool",
                "add system/bin/oldapplet",
                "add system/bin/busybox",
                "add system/etc/task_profiles.json",
                "add system/etc/init/skyward-mtp.rc",
                "add skyward/overlay.manifest",
                "replace prop.default",
                "replace system/bin/recovery",
            ]),
        ));
        std::fs::write(dir.path().join("vendor_boot_b"), make(&stale_entries)).unwrap();
        let stale = entries_of(&std::fs::read(dir.path().join("vendor_boot_b")).unwrap());
        for old in ["skyward/old-extra", "system/etc/old-branch.conf", "system/bin/oldtool", "system/bin/oldapplet"] {
            check(stale.contains_key(old), "the old Skyward overlay had its leftover");
        }

        let mut newer_entries = overlay_entries();
        for (name, _, data) in &mut newer_entries {
            match *name {
                name if name == paths::RECOVERY => *data = b"newer skyward binary".to_vec(),
                name if name == paths::BUSYBOX => *data = b"newer busybox".to_vec(),
                name if name == paths::TASK_PROFILES => *data = b"newer profiles".to_vec(),
                _ => {}
            }
        }
        newer_entries.push(("system/bin/awk", 0o120777, b"busybox".to_vec()));
        newer_entries.push(("system/bin/wget", 0o120777, b"busybox".to_vec()));
        newer_entries.push(("system/bin/fdisk", 0o120777, b"busybox".to_vec()));
        let newer_manifest = manifest_lines(&["add skyward/overlay.manifest"]);
        newer_entries.push((paths::OVERLAY, 0o100644, newer_manifest.clone()));
        std::fs::write(dir.path().join("vendor_boot_a"), make(&newer_entries)).unwrap();
        patch_slot(dir.path(), Slot::A, Slot::B).unwrap();
        let overwritten = std::fs::read(dir.path().join("vendor_boot_b")).unwrap();
        let got = entries_of(&overwritten);
        check(got[paths::RECOVERY].1 == b"newer skyward binary", "B has the newer Skyward binary");
        check(got[paths::BUSYBOX].1 == b"newer busybox", "B has the newer BusyBox");
        check(got[paths::TASK_PROFILES].1 == b"newer profiles", "B has the newer task profiles");
        let manifest = String::from_utf8(got[paths::OVERLAY].1.clone()).unwrap();
        let lines: Vec<&str> = manifest.lines().collect();
        check(lines.first() == Some(&"skyward-overlay-v1"), "the written manifest has a header");
        for line in [
            "replace prop.default",
            "replace system/bin/recovery",
            "add system/bin/busybox",
            "add system/bin/fdisk",
            "add system/bin/7za",
            "add skyward/device.toml",
            "add skyward/overlay.manifest",
        ] {
            check(lines.contains(&line), "the written manifest lists an actual change");
        }
        for applet in ["awk", "wget", "fdisk"] {
            let name = format!("system/bin/{applet}");
            check(got.get(&name).is_some_and(|(_, data)| data == b"busybox"), "B has the newer busybox link");
        }
        for old in ["skyward/old-extra", "system/etc/old-branch.conf", "system/bin/oldtool", "system/bin/oldapplet"] {
            check(!got.contains_key(old), "the old overlay's manifest entry is gone");
            check(!lines.iter().any(|line| line.contains(old)), "the old leftover is not in the new manifest");
        }
        check(got.contains_key("stock-only"), "a file outside Skyward's overlay stays");
        let overlay = Overlay::from_vendor_boot(&std::fs::read(dir.path().join("vendor_boot_a")).unwrap()).unwrap();
        check(overlay.apply(&overwritten).is_err(), "automatic apply still refuses a slot already holding Skyward");

        patch_slot(dir.path(), Slot::A, Slot::A).unwrap();
        let current = std::fs::read(dir.path().join("vendor_boot_a")).unwrap();
        check(entries_of(&current)[paths::RECOVERY].1 == b"newer skyward binary", "patching the current slot succeeds");

        let no_skyward = tempfile::tempdir().unwrap();
        std::fs::write(no_skyward.path().join("vendor_boot_a"), make(&stock_entries)).unwrap();
        std::fs::write(no_skyward.path().join("vendor_boot_b"), make(&stock_entries)).unwrap();
        check(patch_slot(no_skyward.path(), Slot::A, Slot::B).is_err(), "a current slot without Skyward cannot patch");
    }

    #[test]
    fn replace_cleans_old_overlay_then_applies_while_keeping_preserved_stock_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut stock_entries: Vec<(&str, u32, Vec<u8>)> = overlay_entries()
            .into_iter()
            .filter(|(name, _, _)| {
                !matches!(
                    *name,
                    paths::SYSTEM_INIT | paths::CONFIG | paths::FONT | paths::MONO | paths::MONO_LICENSE | paths::MTP_RC
                )
            })
            .collect();
        for (name, _, data) in &mut stock_entries {
            match *name {
                name if name == paths::RECOVERY => *data = b"stock recovery".to_vec(),
                name if name == paths::TASK_PROFILES => *data = b"stock newer profiles".to_vec(),
                name if name == paths::BUSYBOX => *data = b"stock busybox".to_vec(),
                _ => {}
            }
        }
        let stock = make(&stock_entries);
        let old_source = make(&overlay_entries());
        let old_overlay = Overlay::from_vendor_boot(&old_source).unwrap();
        let old_target = old_overlay.apply(&stock).unwrap();
        let old_manifest = String::from_utf8(entries_of(&old_target)[paths::OVERLAY].1.clone()).unwrap();
        check(
            !old_manifest.lines().any(|line| line.contains(paths::TASK_PROFILES) || line.contains(paths::BUSYBOX)),
            "apply's manifest omits stock files it preserved",
        );
        let old_got = entries_of(&old_target);
        check(old_got[paths::TASK_PROFILES].1 == b"stock newer profiles", "apply kept the stock task profiles");
        check(old_got[paths::BUSYBOX].1 == b"stock busybox", "apply kept the stock busybox");

        let mut newer_entries = overlay_entries();
        for (name, _, data) in &mut newer_entries {
            match *name {
                name if name == paths::RECOVERY => *data = b"newer skyward binary".to_vec(),
                name if name == paths::BUSYBOX => *data = b"newer busybox".to_vec(),
                name if name == paths::TASK_PROFILES => *data = b"newer profiles".to_vec(),
                _ => {}
            }
        }
        std::fs::write(dir.path().join("vendor_boot_a"), make(&newer_entries)).unwrap();
        std::fs::write(dir.path().join("vendor_boot_b"), &old_target).unwrap();
        patch_slot(dir.path(), Slot::A, Slot::B).unwrap();
        let got = entries_of(&std::fs::read(dir.path().join("vendor_boot_b")).unwrap());
        check(got[paths::RECOVERY].1 == b"newer skyward binary", "the new overlay was applied");
        check(got[paths::TASK_PROFILES].1 == b"stock newer profiles", "the stock task profiles stay");
        check(got[paths::BUSYBOX].1 == b"stock busybox", "the stock busybox stays");
        let manifest = String::from_utf8(got[paths::OVERLAY].1.clone()).unwrap();
        check(
            !manifest.lines().any(|line| line.contains(paths::TASK_PROFILES) || line.contains(paths::BUSYBOX)),
            "the new manifest does not claim the preserved stock files",
        );
        check(manifest.lines().any(|line| line == "replace system/bin/recovery"), "the manifest lists replaced recovery");
        check(manifest.lines().any(|line| line == "add skyward/overlay.manifest"), "the manifest lists itself");
    }

    #[test]
    fn local_image_update_overlays_next_and_skyward_slots() {
        let dir = tempfile::tempdir().unwrap();
        let mut stock_entries: Vec<(&str, u32, Vec<u8>)> = overlay_entries()
            .into_iter()
            .filter(|(name, _, _)| {
                !matches!(
                    *name,
                    paths::CONFIG | paths::SYSTEM_INIT | paths::FONT | paths::MONO | paths::MONO_LICENSE | paths::BUSYBOX | paths::TASK_PROFILES | paths::MTP_RC
                )
            })
            .collect();
        for (name, _, data) in &mut stock_entries {
            if *name == paths::RECOVERY {
                *data = b"stock recovery".to_vec();
            }
        }
        let stock = make(&stock_entries);
        let old = make(&overlay_entries());
        let mut newer_entries = overlay_entries();
        for (name, _, data) in &mut newer_entries {
            if *name == paths::RECOVERY {
                *data = b"newer skyward binary".to_vec();
            }
        }
        let source = make(&newer_entries);
        std::fs::write(dir.path().join("vendor_boot_a"), &stock).unwrap();
        std::fs::write(dir.path().join("vendor_boot_b"), &old).unwrap();
        let slots = update_slots(dir.path(), Slot::A).unwrap();
        check(slots == [Slot::A, Slot::B], "next stock slot and the slot already holding Skyward");
        let mut told = Vec::new();
        update_from_image(dir.path(), &source, CODENAME, &slots, &mut |done, total| told.push((done, total))).unwrap();
        let total = slots.len() as u64 * 2 * SIZE as u64;
        check(told.last() == Some(&(total, total)), "written and read back");
        for slot in [Slot::A, Slot::B] {
            let device = dir.path().join(format!("vendor_boot{}", slot.suffix()));
            let got = entries_of(&std::fs::read(&device).unwrap());
            check(got[paths::RECOVERY].1 == b"newer skyward binary", "the new Skyward binary is in the slot");
        }
        let before = std::fs::read(dir.path().join("vendor_boot_a")).unwrap();
        let error = update_from_image(dir.path(), &source, "other", &[Slot::A], &mut |_, _| {}).unwrap_err();
        check(format!("{error:#}").contains("not for other"), "the image must be Skyward for this phone");
        check(std::fs::read(dir.path().join("vendor_boot_a")).unwrap() == before, "nothing was written for the wrong phone");
    }

    #[test]
    fn old_manifest_replaced_path_the_new_overlay_does_not_restore_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("vendor_boot_a"), make(&overlay_entries())).unwrap();
        let mut old_entries = overlay_entries();
        old_entries.push(("system/etc/old-stock.conf", 0o100644, b"old branch replacement".to_vec()));
        old_entries.push((
            paths::OVERLAY,
            0o100644,
            manifest_lines(&["replace system/etc/old-stock.conf", "add skyward/overlay.manifest"]),
        ));
        std::fs::write(dir.path().join("vendor_boot_b"), make(&old_entries)).unwrap();
        let error = patch_slot(dir.path(), Slot::A, Slot::B).unwrap_err();
        check(format!("{error:#}").contains("cannot restore"), "a replaced stock path outside the new overlay is refused");
    }

    #[test]
    fn round_trip_compression_is_legacy_lz4() {
        let old = make(&overlay_entries());
        let parts = parse(&old).unwrap();
        check(parts.frames[parts.recovery].starts_with(&0x184c2102u32.to_le_bytes()), "legacy lz4 framing");
    }
}
