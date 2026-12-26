# Skyward 更新记录

本文整理本分支相对上游 Skyward 增加的全部改动。面向 Xiaomi 18 系列（`vendor_boot` 机型）的 recovery overlay、安装脚本支持以及设置页修补功能都在这里说明。

## 1. Xiaomi 18 `vendor_boot` 支持

- 新增 `crates/skyward-install/src/vendor_boot.rs`：
  - 从当前槽位的 `vendor_boot` recovery fragment 中提取 Skyward overlay，包括 recovery 二进制、`system-init`、设备配置、字体、任务配置、MTP 配置、命令链接和 BusyBox。
  - 对原厂 `vendor_boot` 应用 overlay：保留原厂非 recovery fragment、平台 fragment、16K fragment、bootconfig、dtb、AVB properties、salt 和 rollback index。
  - 在 `skyward-bootimg` 中新增 LZ4 legacy HC level 12 压缩（`lz4_legacy_hc`），使移动端重新打包的 recovery fragment 与 `scripts/build-madrid.py` 的压缩行为一致。
  - OTA 或安装脚本结束前自动回写 Skyward：
    - `VendorKept::hold()` 在安装前从当前槽位的 `vendor_boot` 保存 overlay 和两个槽位安装前的摘要。
    - 安装完成后，仅在开启「自动重新刷入 Skyward」且设备使用 `recovery` 分区或 `vendor_boot` recovery 时执行回写。
    - 下一启动槽位如果已被写成非 Skyward，则重新写入 Skyward；另一个槽位只有在 `vendor_boot` 摘要发生变化且当前不含 Skyward 时才会回写。
    - 已包含 Skyward 的槽位不会被自动覆盖。
  - `patch_slot()` 支持手动把当前运行 Skyward 的 overlay 写入指定槽位 A 或 B，写入后重新读取分区校验。
- Install 页增加「自动重新刷入 Skyward」开关；仅对带独立 `recovery` 分区或 `vendor_boot` recovery fragment 的设备显示。
- 自动回写只针对结构可识别的 Xiaomi 18 `vendor_boot`（v4、128 MiB、固定 header/table 布局、本地 AVB footer）；未知布局会拒绝修补并保留原镜像。

## 2. 最小 BusyBox 支持

- 新增静态 ARM64 BusyBox 1.36.1 裸二进制资源：`resources/busybox/busybox`、`busybox.config`、`LICENSE`、`README.md`。
- 只编入原厂 recovery ramdisk 和 Skyward 自身命令都缺少的 17 个 applet：
  `awk`、`bzip2`、`bunzip2`、`bzcat`、`unxz`、`xzcat`、`unlzma`、`lzcat`、`wget`、`poweroff`、`halt`、`fdisk`、`less`、`hexdump`、`ping`、`tftp`、`start-stop-daemon`。
- 构建镜像时只在原厂 ramdisk 没有同名命令时才添加 applet 链接，避免覆盖原厂或 Skyward 已有命令。
- 运行时 overlay 提取、自动回写、手动 patch 和镜像校验都会保留 BusyBox 二进制和 applet 链接；原厂已有同名 applet 时不会被替换。

## 3. 安装脚本重启/关机拦截

- Install 页新增「拦截重启/关机指令」开关，**默认开启**，并写入持久设置。
- 已确认 ROM 安装脚本确实可以通过 shell 命令重启/关机，因此默认拦截；协议层的 `reboot_now` / `enable_reboot` 仍保持原有忽略/记录行为。
- 拦截方式：
  - `BlockedPower` 在脚本运行期间临时替换 `/sbin` 和 `/system/bin` 下的 `reboot`、`poweroff`、`halt`、`shutdown`、`setprop`，运行结束后恢复原文件/原链接。
  - `commands::refuse_power` 拒绝重启/关机命令。
  - `commands::setprop` 拒绝设置 `sys.powerctl`，其余属性转发给原厂 setprop。
  - `commands::resetprop` 拒绝设置 `sys.powerctl`。
  - 在 AArch64 和 32 位 ARM 子进程上通过 seccomp 阻止直接调用 `reboot(2)` 系统调用（返回 `EPERM`）。
- 已知边界：如果安装脚本自带自定义二进制，直接向 Android 属性服务写 `sys.powerctl` 而不经过 `setprop` / `resetprop` / `reboot(2)`，应用层无法完全拦截。

## 4. Settings 页手动修补 `vendor_boot`

- 对 `vendor_boot` recovery 设备，Settings 页新增 **vendor_boot** 区域：
  - `Patch vendor_boot (slot A)`
  - `Patch vendor_boot (slot B)`
- 点击后在后台线程读取当前运行槽位的 Skyward overlay，修补所选槽位并写回；页面显示进行中/已写入/失败状态。
- 手动 patch 永远不跳过目标槽位：
  - 目标槽位是原厂 stock：直接走 `Overlay::apply()`。
  - 目标槽位已是 Skyward：先清理旧 overlay，再按 `apply()` 规则铺设当前 Skyward，并向 kmsg 记录一条替换日志。
- 该操作与安装、擦除、文件操作等任务互斥，避免并发写分区。

## 5. 显式 overlay manifest

- Recovery ramdisk 中新增显式清单文件：`skyward/overlay.manifest`。
- 格式：

```text
skyward-overlay-v1
add <path>
replace <path>
```

  - `add`：相对原厂 ramdisk 新增的路径。
  - `replace`：原厂已有、被 Skyward overlay 替换或修改的路径。
- 构建时由 `scripts/build-madrid.py` 对比原厂 ramdisk 与最终 ramdisk 自动生成；`scripts/verify-madrid.py` 校验 manifest 与实际新增/替换集合完全一致。
- 运行时 manifest 动态维护：
  - 每次 `apply()` 后根据修改前后 ramdisk 的实际差异重新生成 manifest（内存中只做临时内容比较，**manifest 本身不记录 SHA-256**）。
  - 只记录实际被修改/新增的路径；原厂已有的 `task_profiles.json`、BusyBox 或其他被保留的文件不会被误记入 manifest。
- 手动 patch 清理旧 Skyward 时：
  - 旧 manifest 的 `add` 路径全部删除。
  - 旧 manifest 的 `replace` 路径必须由新 overlay 重新覆盖，否则因无法还原原厂原始内容而拒绝 patch。
  - 旧 `skyward/` 命名空间残留一并清理。
  - 没有 manifest 的旧版本镜像走兼容的启发式清理路径。

## 6. Skyward 自身更新改为本地镜像文件

- 「Skyward 更新」页面不再联网检查或下载 GitHub release，改为从内部存储或 U 盘选择本地 `.img` 文件；选择页只显示 `.img` 文件。
- 选择镜像前检查电量；镜像不是本机 Skyward 镜像、校验失败或布局不支持时不会写入任何内容。
- 独立 `recovery` 分区设备：
  - 读取原始 `.img`，用 `upgrade::check()` 校验 codename 和 Skyward recovery 镜像格式；
  - 沿用 `upgrade::slots()` / `upgrade::write()`，写入下次启动槽位以及其他已包含 Skyward 的槽位的 recovery 分区。
- Xiaomi 18 `vendor_boot` 设备：
  - 读取完整的 Skyward `vendor_boot` `.img`，只提取其中的 Skyward overlay；
  - 用 `vendor_boot::update_slots()` 选出下次启动槽位以及其他当前 `vendor_boot` 已包含 Skyward 的槽位；
  - 用 `vendor_boot::update_from_image()` 把 overlay 应用到这些槽位：
    - 目标是原厂 stock 时走 `Overlay::apply()`；
    - 目标已有 Skyward 时先清理旧 overlay 再走 `apply()`（与手动 patch 的 replace → apply 流程一致）；
    - 保留目标槽位 `vendor_boot` 的平台/DTB/16K/bootconfig/AVB 属性、salt 和原厂基底，**不整份写入来源 `vendor_boot`**。
- 整份 `vendor_boot` 镜像刷写仍由 Install 页的镜像/卡刷包流程负责。
- 更新页显示准备/写入进度，失败区分“未写入”与“部分写入”；完成后提示重启到 recovery。
- `updates.rs` 删除 `Task::CheckSkyward` 和 `Event::SkywardChecked`，`Task::UpdateSkyward` 改为本地路径、codename 和 `vendor_boot` 模式；移除 GitHub 在线查询、下载进度、等待网络和取消下载逻辑。
- UI 移除 `SkywardCheck`、`CheckSkyward`、`UpdateSkyward`、`StopSkywardUpdate` 等在线状态和动作，新增 `PickSkywardImage(Place)` 与本地更新流程。

## 7. 设置、界面与本地化

- `Settings::Install` / `State` 新增并持久化：
  - `keep_recovery`：自动重新刷入 Skyward；
  - `block_reboot`：拦截安装脚本重启/关机指令，默认开启；
  - `check_signature`：校验 ZIP 签名（原有）。
- 新增 `Action::PatchVendorBoot(Slot)`、`Effect::PatchVendorBoot(Slot)` 及后台 worker 事件处理。
- 新增 `Action::PickSkywardImage(Place)`、`Effect::UpdateSkyward { place, path }`、Skyward 本地更新进度和结束反馈。
- Settings 页新增手动修补区域和状态反馈；Install 页新增两个开关及说明。
- 全部 15 个语言文件（`crates/skyward-ui/locales/*.toml`）同步更新在线/本地更新、手动写回、重启拦截等文案：
  de、en、es、fr、id、it、ja、pl、pt-BR、ru、tr、uk、vi、zh-Hans、zh-Hant。

## 8. 构建脚本与资源

- `scripts/build-madrid.py`：
  - 生成 Xiaomi 18 `vendor_boot`，注入 Skyward 二进制、配置、字体、`task_profiles.json`、`skyward-mtp.rc`、命令链接、BusyBox 和 manifest。
  - 支持本地原厂 `vendor_boot` 身份校验。
- `scripts/verify-madrid.py`：
  - 校验 vendor_boot 布局、AVB footer、本地 digest、stock 内容保留、BusyBox applet、manifest 与实际变更一致。
- 本地辅助脚本一并整理到 `scripts/`：
  - `build_local_vendor_boot.py`、`inspect_vb.py`、`extract_ndk.py`、`fix_ndk_symlinks.py`、`README.md`。
- 资源：
  - `resources/busybox/busybox`（ARM64 静态，646,664 字节，SHA-256 `259cbe3784ff75cc96e56bdf144983468769baf6db18cc1ee52b3fbf9c8e9f75`）
  - `resources/busybox/busybox.config`、`LICENSE`、`README.md`

## 9. 主要修改文件

- Rust（安装/恢复）：
  - `crates/skyward-install/src/vendor_boot.rs`（新增）
  - `crates/skyward-install/src/run.rs`
  - `crates/skyward-install/src/lib.rs`
  - `crates/skyward-install/src/commands.rs`
  - `crates/skyward-install/src/commands/setprop.rs`（新增）
  - `crates/skyward-install/src/commands/resetprop.rs`
  - `crates/skyward-bootimg/src/ramdisk.rs`
  - `crates/skyward-bootimg/src/lib.rs`
  - `crates/skyward-bootimg/Cargo.toml`
- Rust（配置/界面/运行时）：
  - `crates/skyward-config/src/lib.rs`
  - `crates/skyward/src/ui.rs`
  - `crates/skyward/src/updates.rs`
  - `crates/skyward-ui/src/app/state.rs`
  - `crates/skyward-ui/src/app/prefs.rs`
  - `crates/skyward-ui/src/app/act.rs`
  - `crates/skyward-ui/src/app/mod.rs`
  - `crates/skyward-ui/src/app/skyward.rs`
  - `crates/skyward-ui/src/app/manager.rs`
  - `crates/skyward-ui/src/app/nav.rs`
  - `crates/skyward-ui/src/pages.rs`
  - `crates/skyward-ui/src/fmt.rs`
  - `crates/skyward-ui/src/settings.rs`
  - `crates/skyward-ui/locales/*.toml`
  - `crates/skyward-preview/src/main.rs`
- 脚本/资源/文档：
  - `scripts/build-madrid.py`、`scripts/verify-madrid.py`
  - `scripts/build_lineflash_overlay.py`（新增）
  - `scripts/build_local_vendor_boot.py`、`scripts/inspect_vb.py`、`scripts/README.md`
  - `scripts/extract_ndk.py`、`scripts/fix_ndk_symlinks.py`
  - `resources/busybox/*`
  - `lineflash/flash_skyward.bat`（新增）、`lineflash/overlay/*`（Skyward overlay 文件，不含完整 `vendor_boot`）
  - `README.md`、`README.en.md`、`README.zh-CN.md`、`update.md`、`.github/RELEASE_TEMPLATE.md`

## 10. 测试与验证

- Rust：
  - `cargo test --locked -p skyward-install --lib`：145 passed
  - `cargo test --locked -p skyward-ui --lib`：518 passed
  - `cargo clippy --locked -p skyward-ui -p skyward-install -p skyward -p skyward-preview --all-targets -- -D warnings` 通过
- Python：
  - `python3 -m unittest discover -s scripts -p "test_*.py"`：22 passed
  - `scripts/build_local_vendor_boot.py` 与 `scripts/verify-madrid.py` 通过
- Android：
  - `cargo ndk -t arm64-v8a --platform 30 build --locked --release -p skyward` 通过

## 11. 当前构建产物

- `tools/skyward`：Android ARM64 release 0.6.1，SHA-256 `e177f29da44276ddb11182013bcf1eda4a2f1c3ab05d0ea896902aee0f857eea`
- `out/venice/skyward-venice-OS4.0.8.0.XEQCNXM-vendor_boot.img`
  - SHA-256 `715abe1b031ef9ce3154ba04684beb5526a915e2b615e5200a9038f9fda75960`
- `out/venice/skyward-venice-OS4.0.8.0.XEQCNXM-vendor_boot.zip`
  - SHA-256 `93c15c3af17e165a023eb5cbc7fdb29a13893d13e6d9f92c467f7afc916bfad5`
- `out/venice/SHA256SUMS` 已同步更新。

## 12. 注意事项

- 当前环境无可用 `adb`，部分真机交互测试（手动 patch UI、拦截开关、本地镜像更新）未在本轮重新执行。
- `vendor_boot` 的手动 patch 来源是**当前启动槽位**的 Skyward 镜像；要获得新功能请先把最新镜像刷入当前槽位，再去 patch 另一个槽位。
- 目标槽位已被其他分支替换了不在当前 overlay 清单中的原厂文件时，manifest 无法还原该原厂内容，当前会拒绝 patch 以避免留下错误状态。
- 旧版镜像若没有 manifest，仍采用兼容的启发式清理；建议刷入带 manifest 的新镜像以获得完整清理保证。
- 本地镜像更新要求选择 `.img` 文件；独立 recovery 镜像会整份写入 recovery 分区，只有 Xiaomi 18 的 `vendor_boot` 模式才走 overlay 替换逻辑。

## 13. 线刷文件夹 `lineflash/`

- 新增 `lineflash/` 目录，不再放完整 `vendor_boot` 镜像，只放 Skyward overlay 文件和电脑线刷脚本：
  - `overlay/`：与 recovery ramdisk 路径对应的 Skyward overlay 文件，包括 `system/bin/recovery`、`skyward/system-init`、`skyward/device.toml`、字体、`system/etc/task_profiles.json`、`system/etc/init/skyward-mtp.rc`、`system/bin/busybox`、`skyward/overlay.manifest`。由 `scripts/build_lineflash_overlay.py` 直接从仓库源文件生成（`tools/skyward`、`tools/system-init`、字体、task profiles、mtp.rc、BusyBox、设备配置和本地 stock 身份），不需要从完整 `vendor_boot` 镜像提取；生成结果与用 `build-madrid.py` 构建的镜像 overlay 一致。
  - `flash_skyward.bat`：Windows 批处理入口，内嵌 PowerShell + C# 二进制处理逻辑（使用系统自带 PowerShell 5.1，不依赖 Python）。
  - `bin/`：用户提供的 fastboot/ADB/cygwin/busybox 等 Windows 工具，脚本默认调用 `bin\fastboot.exe`。
- 使用方式：手机连接到电脑的 fastboot/fastbootd（支持 `fastboot fetch vendor_boot`），双击或运行：
  ```bat
  flash_skyward.bat
  ```
  默认进入交互菜单，输入数字指定目标：
  1. 处理 active 槽位
  2. 处理 slot A
  3. 处理 slot B
  4. 同时处理两个槽位
- 也可用命令行参数：`--slot active|a|b|both`（可重复）、`--fastboot <path>`、`--serial <serial>`、`--overlay <dir>`、`--keep <dir>`、`--no-keep`、`--log <path>`、`--no-log`、`--dry-run`（只修补校验，不刷写）、`--help`。
- 默认保留每个已处理槽位本次刷写前后的镜像到 `lineflash/bak/`：`vendor_boot_a.before.img` / `vendor_boot_a.after.img`、`vendor_boot_b.before.img` / `vendor_boot_b.after.img`（只覆盖本次处理的槽位；其他槽位上次留下的文件保留）。可用 `--keep <dir>` 改目录，`--no-keep` 改用临时目录并在结束后清理；`--dry-run` 未显式指定 `--keep` 时也使用临时目录。
- 日志：脚本同时在 shell 和日志文件输出带时间戳的记录，包含完整 fastboot 命令与原始输出、选中的槽位、overlay 信息、每个槽位的 replace/apply 状态、修补后镜像路径与 SHA-256、错误信息。默认写入 `lineflash/flash_skyward.log`（每次运行覆盖），可用 `--log <path>` 改路径或 `--no-log` 关闭文件日志。
- 脚本逻辑与设备内 `Overlay::replace()` / `Overlay::apply()` 一致，并且**强制处理所选槽位**，不再跳过 stock 槽位：
  - 通过 `fastboot fetch vendor_boot_a` / `vendor_boot_b` 读取所选槽位现有 `vendor_boot`（尝试 `--slot` 回退调用）；
  - 目标已有 Skyward overlay：按 `replace()` 逻辑先清理旧 overlay 再应用新 overlay；
  - 目标是原厂 stock `vendor_boot`：按 `apply()` 逻辑保留原厂已有的 `task_profiles.json`、BusyBox 和 stock 文件，再添加缺失的 Skyward overlay 文件；
  - 从 `lineflash/overlay/` 读取 Skyward overlay 文件；目标 codename 与 overlay 不一致时拒绝；
  - 按与 Rust `replace()`/`apply()` 相同的清单清理、overlay 应用、动态 manifest 生成、LZ4 legacy 压缩和本地 AVB footer 重建逻辑修补，保留目标槽位原厂平台/DTB/16K/bootconfig/AVB 属性；
  - 修补后的完整 `vendor_boot_<slot>` 通过 `fastboot flash vendor_boot_a|b` 写回；电脑脚本不会整份复制来源 `vendor_boot`。
- 依赖：Windows 自带 PowerShell 5.1+、`lineflash/bin/fastboot.exe`（或其他支持 `fetch` 的 fastboot）。如果设备的 bootloader/fastbootd 不支持 `fetch vendor_boot`，脚本会报错并停止，不会写入分区。
- 已使用模拟 fastboot 验证交互菜单、`--slot both`、旧 Skyward 槽位 replace、stock 槽位强制 apply 及 `fastboot flash` 流程；修补结果通过 Rust `Overlay::from_vendor_boot()` 与镜像检查脚本校验。
- 整份 `vendor_boot` 镜像的刷写仍由 Skyward 的 Install 页面或卡刷包流程负责；`lineflash/` 只负责对手机现有 `vendor_boot` 做 replace overlay 更新。
