# `lineflash/` 线刷更新说明

`lineflash/` 提供 Windows 下的 fastboot 线刷脚本：它读取手机现有的 `vendor_boot`，把 Skyward overlay 应用进去后再写回，**不会整份刷入原厂基底或完整 `vendor_boot`**，并保留目标槽位原厂平台、DTB、16K、bootconfig、AVB salt 等部分。

整份 `vendor_boot` 镜像的刷写仍可使用 Skyward Install 页面或卡刷包流程。

## 目录内容

```text
lineflash/
  flash_skyward.bat       Windows 批处理入口（内嵌 PowerShell/C# 逻辑，仓库直接维护并上传）
  overlay/                Skyward overlay 文件（不含完整 vendor_boot）
    system/bin/recovery
    skyward/system-init
    skyward/device.toml
    skyward/MiSansVF.ttf
    skyward/KirkMono-Regular.ttf
    skyward/KirkMono-OFL.txt
    system/etc/task_profiles.json
    system/etc/init/skyward-mtp.rc
    system/bin/busybox
    skyward/overlay.manifest
  bin/                    随附的 fastboot/ADB 等第三方工具（默认调用 bin\fastboot.exe）
```

- `flash_skyward.bat` 和 `bin/` 是仓库中直接维护并上传的文件，**不能也不需要由 Python 生成**。
- 只有 `overlay/` 由 `scripts/build_lineflash_overlay.py` 生成。

运行后还会生成（均已加入 `.gitignore`，不要提交）：

- `bak/vendor_boot_a.before.img`、`bak/vendor_boot_a.after.img`
- `bak/vendor_boot_b.before.img`、`bak/vendor_boot_b.after.img`（按实际处理的槽位生成/更新）
- `flash_skyward.log`（默认日志文件）

`lineflash/bin/` 中的第三方工具遵循各自的许可证（见其中 `NOTICE.txt`、`LICENSE` 等），不属于 Skyward 的 AGPL 许可范围。

## 构建基线与使用前提

- 随仓库提供的 `lineflash/overlay/` 基于原厂 **`OS4.0.8.0.XEQCNXM`** 构建，`skyward/device.toml` 的 `[image_base]` 记录该构建版本与原厂镜像 SHA-256。
- 线刷脚本**不限制手机当前底包版本**：它从手机现有 `vendor_boot` 读取并保留原厂部分，只替换 Skyward overlay。发布线刷版本时也应写明“基于 4.0.8.0 构建”，而不是限定只能用于某个底包。
- Windows 10/11，自带 Windows PowerShell 5.1+；脚本内嵌 C# 处理二进制，不需要 Python。
- 手机已解锁，连接电脑并进入 fastboot / fastbootd。
- 设备的 bootloader 或 fastbootd 支持 `fetch vendor_boot`（Android 12+ 的 `fastboot fetch` 协议；部分 bootloader 不实现读取分区）。
- 仅适用于小米 18（`venice`）128 MiB、`vendor_boot` v4 布局。
- overlay 的 codename 必须与目标手机 `vendor_boot` 的 `ro.product.system.device` 一致，必须为 `venice`（小米 18）。

`fetch` 不可用时脚本会报错停止，不会写入分区。

## 使用方法

双击 `lineflash\flash_skyward.bat`，或在命令行运行：

```bat
cd lineflash
flash_skyward.bat
```

脚本会先确认 fastboot 设备连接，然后显示交互菜单：

```text
1. Active slot (a/b)
2. Slot A
3. Slot B
4. Both slots
```

输入数字 `1`~`4` 选择目标。选 `1` 时通过 `fastboot getvar current-slot` 识别 active 槽位。

非交互参数：

```bat
flash_skyward.bat --slot active
flash_skyward.bat --slot a
flash_skyward.bat --slot b
flash_skyward.bat --slot both
flash_skyward.bat --slot a --slot b
flash_skyward.bat --serial <序列号>
flash_skyward.bat --fastboot <fastboot路径>
flash_skyward.bat --overlay <overlay目录>
flash_skyward.bat --keep <备份目录>
flash_skyward.bat --no-keep
flash_skyward.bat --log <日志文件>
flash_skyward.bat --no-log
flash_skyward.bat --dry-run
flash_skyward.bat --help
```

- 默认每个处理槽位的前后镜像保存在 `lineflash/bak/`；`--keep <目录>` 指定其他位置，`--no-keep` 使用临时目录并清理。
- `--dry-run` 只读取、校验、修补并记录日志，不刷写手机；未显式指定 `--keep` 时使用临时目录，不覆盖 `bak/`。
- 默认日志写入 `lineflash/flash_skyward.log`（每次运行覆盖），同时打印到 shell；`--log <路径>` 可改位置，`--no-log` 不写文件。

## 处理逻辑

对每个选中的槽位：

1. 通过 `fastboot fetch vendor_boot_<slot>` 读取现有 `vendor_boot`（尝试 `--slot` 形式的回退调用）。
2. 如果槽位已有 Skyward overlay：按设备内 `Overlay::replace()` 逻辑清理旧 `skyward/overlay.manifest` 的 `add` 残留、校验旧 `replace` 路径是否由新 overlay 覆盖。
3. 如果槽位是原厂 stock：按设备内 `Overlay::apply()` 逻辑保留原厂已有的 `task_profiles.json`、BusyBox 和其他 stock 文件，补齐缺失的 Skyward overlay。
4. 校验目标 `vendor_boot` 布局、本地 AVB digest、recovery init 服务和 codename。
5. 写入固定 Skyward 文件、命令链接、条件添加 `task_profiles.json`/BusyBox，按实际改动动态生成新的 `skyward/overlay.manifest`。
6. 用 LZ4 legacy 重新压缩 recovery fragment，重建 vendor_boot 和本地 AVB footer，保留目标原厂平台/DTB/16K/bootconfig/AVB salt/rollback。
7. 通过 `fastboot flash vendor_boot_<slot>` 写回修补后的完整 `vendor_boot` 镜像。

脚本**不会自动跳过 stock 槽位**；选中哪个槽位就强制处理哪个槽位（stock 走 apply，旧 Skyward 走 replace）。

## 重新生成 overlay

`lineflash/overlay/` 可直接从仓库源文件生成：

```bash
python3 scripts/build_lineflash_overlay.py
```

脚本默认读取 `tools/skyward`、`tools/system-init`、`resources/fonts/`、`crates/skyward-pack/src/task_profiles.json`、`crates/skyward-pack/src/mtp.rc`、`resources/busybox/busybox`、`devices/venice.toml` 和 `stock/vendor_boot.img` 的 SHA-256 身份，生成全部 overlay 文件；这些本地工具和原厂镜像不随仓库提交。

参数示例：

```bash
python3 scripts/build_lineflash_overlay.py \
  --device venice \
  --version OS4.0.8.0.XEQCNXM \
  --stock stock/vendor_boot.img \
  --binary tools/skyward \
  --system-init tools/system-init \
  --out lineflash/overlay
```

注意：

- `--device` 只接受 `venice`；`--version` 默认 `OS4.0.8.0.XEQCNXM`，原厂镜像版本属性须与之匹配。
- 同一机型不同底包版本通常只需要更新 `skyward/device.toml` 的 `[image_base]`（版本/原厂哈希）；其他 overlay 文件来自当前 Skyward 源码构建和资源。
- 更新 Skyward 二进制、字体、BusyBox 或设备配置后，应重新运行该脚本刷新 `lineflash/overlay/`。
- `flash_skyward.bat` 和 `bin/` 不由该脚本生成，也不会被该脚本覆盖。
