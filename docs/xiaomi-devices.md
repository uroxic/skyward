# 小米 18 的构建与验证

基于 Kirk Lin 的 Skyward 官方代码，沿用 [`yujianwudi/skyward`](https://github.com/yujianwudi/skyward) 分支的构建与设备适配工作基础，并参考 miyangyang / Skyward-madrid 的经验。本分支**只支持小米 18（`venice`）**，在设备配置和打包工具之外，还包含小米 18 `vendor_boot` overlay 自动/手动更新、显式 overlay manifest、安装脚本重启/关机拦截、本地镜像更新、最小 BusyBox，以及 `lineflash/` fastboot 线刷脚本；完整差异见 [`changes.md`](../changes.md) 与 [`changes.json`](../changes.json)。

## 设备与版本

- 机型：小米 18（`venice`），小米国行版，Android 17。
- 目标分区：`vendor_boot`，128 MiB，vendor_boot v4；没有独立 `recovery` 分区。
- 随仓库提供的 `lineflash/overlay/` 基于原厂 `OS4.0.8.0.XEQCNXM` 本地镜像构建，生成的 `skyward/device.toml` 记录该构建的版本与原厂镜像 SHA-256。
- `lineflash/flash_skyward.bat` 只读取手机现有的 `vendor_boot` 并更新 Skyward overlay，**不限制手机当前底包版本**；仍需满足小米 18、128 MiB `vendor_boot` v4 布局、codename 为 `venice` 等前提。详见[线刷更新说明](lineflash.md)。
- 小米 18 没有独立 recovery；首次刷入和底包布局变化后需重新核对镜像。开启安装页的「自动重新刷入 Skyward」后，Skyward 会在系统更新或刷机包写入原厂 `vendor_boot` 后、重启前解出 recovery fragment，叠加 Skyward overlay，重建 `vendor_boot` 容器和本地 AVB footer；布局不认识、设备不符或放不下时拒绝修补并提示。显式改动清单记录在 `skyward/overlay.manifest`；Settings 页可手动修补槽位 A/B 的 `vendor_boot`，电脑端可使用 `lineflash/`。Skyward 自身更新读取本地 `.img` 文件，不再联网下载。

## 构建

需要 Linux 或 WSL、Python 3.11+、Python `lz4` 模块、仓库指定的 Rust 工具链、Android NDK r29 与 cargo-ndk 4.1.2。先编译 `skyward`、`skyward-pack` 和静态 `system-init` 到本地 `tools/`，然后使用本地原厂 `vendor_boot.img` 生成本地镜像。以下命令均在仓库根目录执行，输出路径必须为空：

```bash
python3 scripts/build_local_vendor_boot.py \
  --version OS4.0.8.0.XEQCNXM \
  --stock stock/vendor_boot.img \
  --out out/venice/vendor_boot.img
```

`--device` 只接受 `venice`，默认版本为 `OS4.0.8.0.XEQCNXM`；原厂镜像的 `ro.build.version.incremental` 必须与该版本一致（允许部分国行 ramdisk 省略末尾 `XM`）。脚本使用本地镜像实际计算出的 SHA-256 写入嵌入配置，不依赖外部清单或网络。

生成手机端线刷所用的 overlay 目录：

```bash
python3 scripts/build_lineflash_overlay.py \
  --version OS4.0.8.0.XEQCNXM \
  --stock stock/vendor_boot.img
```

该脚本只生成 `lineflash/overlay/`；`lineflash/flash_skyward.bat` 与 `lineflash/bin/` 是仓库中直接维护并随源码上传的文件，不由 Python 生成。更新 Skyward 二进制、字体、BusyBox 或设备配置后，应重新运行脚本刷新 overlay。

## 验证

- 用 `python3 scripts/inspect_vb.py <image>` 检查分区布局、AVB、版本属性和 Skyward overlay。
- `build_local_vendor_boot.py` 生成镜像后会自动调用 `verify_vendor_boot.py` 检查原厂部分保留、overlay manifest 与实际变更一致、二进制/配置/字体/辅助程序以及本地 AVB 摘要。
- 运行 Rust 测试、Clippy 和真实设备测试；离线检查通过不等于厂商签名或真机验证。实机需按版本复测启动、主屏触控、按键、息屏唤醒、数据解锁、无线网络、重启和原厂回退。系统更新未结束或槽位状态不明确时，先停止实机刷写。
