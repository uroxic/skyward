# 本地构建与检查脚本

这些脚本供本地构建、检查 `vendor_boot` 和搭建 Android 编译环境使用。

## 从本地原厂 `vendor_boot` 构建小米 18 镜像

需要 Linux 或 WSL、Python 3.11+、Python `lz4` 模块，以及按仓库工具链编译好的 `tools/skyward` 和 `tools/system-init`。原厂镜像版本必须与 `--version` 一致；`--device` 只接受 `venice`：

```bash
python3 scripts/build_local_vendor_boot.py \
  --version OS4.0.8.0.XEQCNXM \
  --stock stock/vendor_boot.img \
  --out out/venice/vendor_boot.img
```

该入口计算本地原厂镜像的 SHA-256，写入嵌入的 `skyward/device.toml`，然后调用：

- `build_vendor_boot.py`：向 recovery fragment 注入 Skyward 二进制、配置、字体、任务配置、MTP 配置、命令链接、BusyBox 和 `skyward/overlay.manifest`，重建 `vendor_boot` 和本地 AVB footer。
- `verify_vendor_boot.py`：检查原厂部分保留、overlay manifest 与实际变更条目一致、二进制/配置/字体/辅助程序和本地 AVB 摘要。
- `vendor_boot_common.py`：本地构建与校验共用的身份和配置辅助函数。

构建和校验不依赖外部清单或网络。原厂镜像与本地输出文件不随仓库提交。

## 生成 `lineflash/overlay`

`lineflash/overlay/` 可直接从仓库源文件生成，不需要从完整 `vendor_boot` 镜像中提取 overlay 文件：

```bash
python3 scripts/build_lineflash_overlay.py \
  --version OS4.0.8.0.XEQCNXM \
  --stock stock/vendor_boot.img
```

脚本默认读取 `tools/skyward`、`tools/system-init`、`resources/fonts/`、`crates/skyward-pack/src/task_profiles.json`、`crates/skyward-pack/src/mtp.rc`、`resources/busybox/busybox`、`devices/venice.toml` 和本地 `stock/vendor_boot.img` 的身份信息，写入 `lineflash/overlay/`。可用 `--device`（仅 `venice`）、`--version`、`--stock`、`--out`、`--binary`、`--system-init` 覆盖默认值。

`lineflash/flash_skyward.bat` 与 `lineflash/bin/` 是仓库中直接维护并上传的文件，不由 Python 生成；本脚本只更新 `lineflash/overlay/`。

## 检查 `vendor_boot` 镜像

```bash
python3 scripts/inspect_vb.py stock/vendor_boot.img out/venice/vendor_boot.img
```

输出的字段包括：

- fragment 表布局与大小；
- AVB footer / vbmeta / descriptor、本地 hash 是否匹配；
- flags 与 rollback_index；
- recovery fragment 的 cpio 条目数与 `prop.default` 版本属性；
- 是否包含 `skyward/device.toml`（即是否含 Skyward）。

## 解压 Android NDK

WSL/Linux 缺少 `unzip`，或 `zipfile` 解压后符号链接变成文本时：

```bash
python3 scripts/extract_ndk.py --zip ~/android-ndk-r29-linux.zip --dest ~
python3 scripts/fix_ndk_symlinks.py --zip ~/android-ndk-r29-linux.zip --dest ~
```

第二个脚本会根据 zip 的 symlink 属性恢复 `clang -> clang-21` 等链接，否则 NDK 编译器会报 `Exec format error`。
