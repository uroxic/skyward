# 小米 18 的构建与验证

基于 Kirk Lin 的 Skyward 官方代码，沿用 [`yujianwudi/skyward`](https://github.com/yujianwudi/skyward) 分支的构建与设备适配工作基础，并参考 miyangyang / Skyward-madrid 的经验。本分支**只支持小米 18（`venice`）**，在设备配置和打包工具之外，还包含小米 18 `vendor_boot` overlay 自动/手动更新、显式 overlay manifest、安装脚本重启/关机拦截、本地镜像更新、最小 BusyBox，以及 `lineflash/` fastboot 线刷脚本；完整改动见[更新记录](../update.md)。

| 机型 | 正式版系统底包 | Beta 系统底包 | 镜像 |
| --- | --- | --- | --- |
| 小米 18 | OS4.0.6.0.XEQCNXM | OS4.0.100.1.XEQCNXM | `vendor_boot` · 128 MiB |

正式版、Beta 指原厂系统渠道，不代表本项目已完成实机验证。小米 18 没有独立 `recovery`；首次刷入和底包布局变化后需重新核对完整版本，不能把旧版 `vendor_boot` 整块沿用。开启安装页的「自动重新刷入 Skyward」后，Skyward 会在系统更新或刷机包写入新原厂 `vendor_boot` 后、重启前解出新 recovery fragment，叠加 Skyward overlay，重建 `vendor_boot` 容器和本地 AVB footer；布局不认识、设备不符或放不下时拒绝修补并提示。显式改动清单记录在 `skyward/overlay.manifest`；Settings 页可手动修补槽位 A/B 的 `vendor_boot`，电脑端可使用 [`lineflash/`](lineflash.md) 通过 fastboot 读取现有 `vendor_boot` 后按 replace/apply 规则更新 overlay。Skyward 自身更新改为读取本地 `.img` 文件，不再联网下载。

## 设备范围

- 小米 18（`venice`）：使用自己的触控、ST54 和 NFC 驱动配置，保留原厂非 Recovery 片段，首次无配置时默认不开 ADB。
- 运行内核的模块索引、跨目录依赖处理和输入设备重扫属于公共硬件层，仍按小米 18 的设备配置加载。

## 构建

推送到 `main` 后，**构建 Skyward Recovery** 自动读取两份当前底包清单，生成 **1 款机型的 2 份镜像**：1 份正式版、1 份 Beta。历史版本不参与自动构建，也不会保留其他机型的配置。手动运行时只可筛选小米 18 和渠道；明确选择没有记录的渠道时会停止，不会替换为另一渠道。

成功运行的「下载清单与校验值」按机型和渠道汇总下载入口，并提供 ZIP 的 `SHA256SUMS`。普通推送和手动运行只生成 7 天有效的临时产物。与工作区版本一致的 `v*` 标签同样构建这 2 份镜像，逐包复验后只生成发行草稿，由维护者决定何时公开。工作流不自动跟踪小米新底包。详见[下载说明](../README.md#获取构建包)、[发行维护指南](releasing.md)和[工作流定义](../.github/workflows/build.yml)。

在 Linux 或 WSL 中使用 Python 3.11+、lz4 命令；打包小米 18 另需 Python lz4 模块。将按官方工作流编译的 `skyward`、`system-init` 和 `skyward-pack` 放在 `tools/`。从仓库根目录执行：

```bash
python3 scripts/device_image.py info --device venice --track stable
# 已有匹配的原厂镜像时跳过 fetch，并给 pack 指定 --stock 路径。
python3 scripts/device_image.py fetch --device venice --track stable --stock stock/venice.img
python3 scripts/device_image.py pack --device venice --track stable --stock stock/venice.img --out out/venice/vendor_boot.img
```

设备参数由 `devices/venice.toml` 决定。Beta 底包须给每一步传递相同的 `--track` 和 `--firmware`：

```bash
python3 scripts/device_image.py info --device venice --track beta --firmware OS4.0.100.1.XEQCNXM
python3 scripts/device_image.py pack --device venice --track beta --firmware OS4.0.100.1.XEQCNXM --stock stock/venice-beta.img --out out/venice-beta/vendor_boot.img
```

当前记录在 `ci/devices.toml`、`ci/beta.toml`。选定版本必须符合原厂分区摘要。Beta 构建使用独立的临时配置，不覆盖仓库默认配置。离线完整性校验不是厂商签名，也不能证明设备一定能启动。

## 验证

- 运行 `cargo test --locked --workspace` 和 `python3 -m unittest discover -s scripts -p 'test_*.py'`；使用官方工作流的主机与 Android Clippy 检查。
- 离线检查原厂摘要、设备和版本、分区长度、嵌入的程序与配置、原厂属性、本地镜像摘要。`vendor_boot` 还核对其它片段、设备树和启动参数。
- 实机需按版本复测：启动、主屏触控、按键、息屏唤醒、数据解锁、无线网络、重启和原厂回退。系统更新未结束或槽位状态不明确时，先停止实机刷写。
