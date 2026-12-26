# 本地构建辅助脚本

这些脚本不计入自动构建流程，供本地调试、检查原厂/修补后的 `vendor_boot` 和搭建 Android 编译环境参考。

## 从本地原厂 `vendor_boot` 构建小米 18 镜像

当原厂镜像不在 `ci/devices.toml` / `ci/beta.toml` 固定清单中时，使用：

```bash
python3 scripts/build_local_vendor_boot.py \
  --device venice --track stable --version OS4.0.8.0.XEQCNXM \
  --stock stock/vendor_boot.img \
  --out out/venice/skyward-venice-OS4.0.8.0.XEQCNXM-vendor_boot.img
```

脚本仍会调用仓库原有的 `build-madrid.py` 与 `verify-madrid.py`，用本地镜像实际的 SHA-256、版本号和机型身份做校验，不修改 CI 清单。需要 `tools/skyward`、`tools/system-init`、`tools/skyward-pack` 和 Python `lz4` 模块。

生成的 recovery ramdisk 会写入 `skyward/overlay.manifest`，显式列出本次构建相对原厂新增或替换的全部路径，供运行中手动 patch 清理其他 Skyward 分支的残留；`verify-madrid.py` 会校验清单与实际变更条目一致。运行中把 overlay 铺到原厂或旧 Skyward 上时，manifest 也会按本次实际新增/替换的条目重新生成，不会把原厂保留的 `task_profiles.json`、BusyBox 误记为 overlay 改动。

## 生成 `lineflash/overlay`

`lineflash/overlay/` 可直接从仓库源文件生成，不需要从完整 `vendor_boot` 镜像提取：

```bash
python3 scripts/build_lineflash_overlay.py
```

脚本默认读取 `tools/skyward`、`tools/system-init`、`resources/fonts/`、`crates/skyward-pack/src/task_profiles.json`、`crates/skyward-pack/src/mtp.rc`、`resources/busybox/busybox`、`devices/venice.toml` 和 `vendor_boot.img` 的身份信息（计算 `image_base` 哈希），写入 `lineflash/overlay/`。可用 `--device`、`--track`、`--version`、`--stock`、`--out`、`--binary`、`--system-init` 覆盖默认值。

## 检查 `vendor_boot` 镜像

```bash
python3 scripts/inspect_vb.py vendor_boot.img out/venice/skyward-venice-OS4.0.8.0.XEQCNXM-vendor_boot.img
```

输出的字段包括：

- fragment 表布局与大小；
- AVB footer / vbmeta / descriptor、本地 hash 是否匹配；
- `flags` 与 `rollback_index`；
- recovery fragment 的 cpio 条目数、`prop.default` 版本属性；
- 是否包含 `skyward/device.toml`（即 `has skyward`）。

## 解压 Android NDK

WSL/Linux 缺少 `unzip`，或 `zipfile` 解压后符号链接变成文本时：

```bash
python3 scripts/extract_ndk.py --zip ~/android-ndk-r29-linux.zip --dest ~
python3 scripts/fix_ndk_symlinks.py --zip ~/android-ndk-r29-linux.zip --dest ~
```

第二个脚本会根据 zip 的 symlink 属性恢复 `clang -> clang-21` 等链接，否则 NDK 编译器会报 `Exec format error`。
