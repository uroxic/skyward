# 与上游 `kirklin/skyward` 的区别和改动列表

本文记录本分支相对上游 [`kirklin/skyward`](https://github.com/kirklin/skyward) `main` 的实际差异，以及逐文件核对后同步合入的上游修复。本分支并非从单一上游提交直接改出，因此以文件功能和实际代码差异为准整理合并。当前分支版本号仍为 `0.6.1`，只保留对**小米 18（`venice`）**的支持，不使用 GitHub Actions，也不自动发行。

## 与上游的同步

已合入或保持等价的上游通用修复：

- **解密**：某个非机主用户没有 protector 目录时继续打开其他用户，该用户自身保持关闭状态（上游 `#85`）。
- **备份**：xattr 值含换行时以十六进制保存并还原，避免恢复失败（上游 `#112`）。
- **界面字体**：修复字形轮廓栅格化覆盖到上一行的问题（上游 `#115`）。
- **init 脚本解析**：支持行首 `//` 与 `/* ... */` 注释（上游 `#116`）。
- **命令行**：`/system/bin/recovery` 带子命令或 `--help` 时按 CLI 执行，不再误启动 recovery 服务（上游 `#125`）。
- **安装分区占用**：loop 设备挂载的库 bundle 也计入使用中的分区，安装时能正确换槽（上游 `0fce28d`）。
- **模块依赖**：跨 `vendor_boot`、`vendor_dlkm`、`vendor`、`system_dlkm` 来源解析模块依赖；本分支的模块解析与上游 `#117` 目标一致，并保留多来源规划和卸载逻辑。
- **振动反馈**：合入上游的 Cirrus 振动框架、逐交互振动场景与音量关屏反馈；小米 18 仍使用自己的共振频率和强度配置。

上游只针对已移除机型的设备配置和专属测试不再引入：popsicle、annibale、pudding 的设备配置已删除，annibale 的专属 `resume_delay_ms` 字段不需要（本分支触控在亮屏后统一重新写入设置），pudding 的安全元件测试配置不适用。

## 1. 仅支持小米 18（`venice`）

- 只保留 `devices/venice.toml`，删除上游其他机型配置和对应历史底包记录。
- 删除小米 18 之外的所有手动/自动构建目标、底包清单和发行模板；使用说明、构建脚本、测试和界面逻辑均限定为 `venice`。
- 移除 `ci/`、GitHub Actions 工作流、自动构建矩阵、自动发行脚本和相关 CI 测试；本项目只保留本地构建与手动发布检查。
- 设备配置新增/使用的能力：
  - `touch.input_name`：按名称选择主触控设备，避免多面板或事件号顺序变化选错面板；
  - `serve_wake_locks`：在 recovery 中提供 Android `ISystemSuspend` 唤醒锁服务；
  - `stage_vndk`：按设备需要把 VNDK/APEX 映像放入内存 loop 设备，避免占用 `system_ext`；
  - `wlan.release`：退出 WLAN 前按配置恢复驱动状态；
  - 可选 service / owners、主屏分辨率匹配、ST54、NFC、触控和 WLAN 配置、振动强度与共振频率配置。

## 2. 小米 18 硬件与启动适配

- 输入：等待指定主触控面板、合并输入设备重扫、处理事件号复用，并在亮屏后重新写入触控设置。
- 显示与亮度：多面板设备按分辨率打开对应 DRM 输出；缺少独立常规亮度上限的面板回退到硬件最大亮度。
- 启动链：可选调优/诊断服务失败不再阻断必需服务；一次性启动脚本设置超时并清理进程组；按需启动/监督服务并解析跨来源模块依赖。
- 密钥与数据：启动顺序中加入唤醒锁/SystemSuspend 条件，避免缺失唤醒锁服务时阻塞 Weaver、KeyMint、Gatekeeper 或 boot control；支持 stage VNDK 库、跨分区模块和 loop bundle 占用检测。
- 无线与振动：WLAN 初始化/释放流程、MTP/服务启动、振动马达共振与强度配置接入小米 18 配置。
- 双系统/备份/UI 等公共代码保持上游最新通用修复，界面已适配小米 18 的 1120×2436 分辨率与输入配置。

## 3. `vendor_boot` overlay 与更新

- 新增 `crates/skyward-install/src/vendor_boot.rs` 与 `skyward-bootimg` 的 LZ4 legacy HC 支持：
  - 从小米 18 的 `vendor_boot` recovery fragment 中提取/应用 Skyward overlay；
  - 保留原厂非 recovery 片段、平台/16K 片段、DTB、bootconfig、AVB 属性、salt 和 rollback index；
  - 使用 `Overlay::apply()` 处理原厂 stock 槽位，`Overlay::replace()` 清理旧 manifest 中的残留后重新应用；
  - 重建本地 AVB footer 的 SHA-256 digest，不伪造成厂商签名。
- `skyward/overlay.manifest` 显式记录本次实际 `add` / `replace` 的路径，运行中按前后 ramdisk 差异动态重建；旧 manifest 的 `replace` 路径若新 overlay 不再覆盖则拒绝修补。manifest 不记录内容哈希。
- 安装流程通过 `VendorKept::hold()` 在安装前保存当前 overlay 与槽位摘要，安装结束后按下一启动槽位和摘要变化自动回写；已包含 Skyward 的槽位不会被自动重复覆盖。
- Settings 页新增 vendor_boot 手动修补槽位 A/B：原厂槽位走 `apply()`，已有 Skyward 槽位先清理再按 `apply()` 规则覆盖，并记录 kmsg 日志；手动 patch 永远不跳过目标槽位。
- 安装脚本结束前拒绝重启/关机相关命令：`BlockedPower` 临时替换 `/sbin`、`/system/bin` 下的 `reboot`、`poweroff`、`halt`、`shutdown`、`setprop`，拒绝 `setprop sys.powerctl` 与 `resetprop sys.powerctl`，并在 AArch64/ARM 子进程用 seccomp 阻止直接 `reboot(2)`；脚本结束后恢复原命令。
- 最小静态 BusyBox 只补充原厂和 Skyward 都缺少的 17 个 applet，且不覆盖原厂同名命令；构建与运行时 overlay 提取、替换均保留原厂已有文件。

## 4. 本地镜像更新与安装

- 「Skyward 更新」从联网检查/下载 GitHub Release 改为选择本地 `.img` 文件（内部存储或 U 盘）。
- 独立 recovery 设备逻辑保留为通用底层代码，但当前项目只提供小米 18：本地更新只提取来源 `vendor_boot` 的 Skyward overlay，应用到下次启动槽位和其他已含 Skyward 的 `vendor_boot` 槽位，不整份写入来源镜像。
- 更新页显示准备/写入进度、失败时区分未写入与部分写入，并提示重启到 recovery；整份 `vendor_boot` 刷写仍在 Install 页。
- Install 页「自动重新刷入 Skyward」与「拦截重启/关机指令」均接入持久设置，后者默认开启。
- Skyward 的 ADB 默认值对小米 18 首次启动保持关闭，已有显式设置时遵循设置。

## 5. `lineflash/` 线刷工具

- 提供 `lineflash/flash_skyward.bat`（内嵌 PowerShell/C#，不依赖 Python）与 `lineflash/bin/` 第三方 fastboot/ADB 工具；这两部分及 `flash_skyward.bat` 都是仓库直接维护并上传的源文件，不由脚本生成。
- `lineflash/overlay/` 只包含 Skyward overlay 文件，不含完整 `vendor_boot`；由 `scripts/build_lineflash_overlay.py` 从仓库源文件生成，是唯一由 Python 生成的线刷目录。
- 交互菜单与命令行支持处理 active / slot A / slot B / 双槽位；强制处理所选槽位：stock 走 apply，已有 Skyward 走 replace。
- 读取手机现有 `vendor_boot` 后只 patch overlay 并写回，保留目标槽位原厂部分；**线刷脚本不限制手机当前底包版本**。当前随仓库提供的 overlay 基于原厂 `OS4.0.8.0.XEQCNXM` 构建。
- 默认把每个处理槽位的前后镜像保存到 `lineflash/bak/`（被 `.gitignore` 排除），同时在 shell 和默认 `lineflash/flash_skyward.log` 输出带时间戳日志；支持 `--dry-run`、`--keep`/`--no-keep`、`--log`/`--no-log`、`--serial`、`--fastboot`、`--overlay`。
- 处理前校验小米 18（`venice`）codename、128 MiB `vendor_boot` v4 布局、本地 AVB 摘要、recovery init 服务和 fragment 表；不满足时停止而不写入。

## 6. 本地构建与文档

- 本地脚本：
  - `scripts/build_local_vendor_boot.py`：从本地原厂 `stock/vendor_boot.img` 计算构建身份，生成并校验完整镜像，不依赖网络或外部清单；
  - `scripts/build_vendor_boot.py`：从小米 18 原厂镜像重建 overlay 与 AVB；
  - `scripts/verify_vendor_boot.py`：离线检查布局、原厂部分保留、程序/配置/字体/辅助程序、overlay manifest 与 AVB 摘要；
  - `scripts/build_lineflash_overlay.py`：只生成 `lineflash/overlay/`；
  - `scripts/inspect_vb.py`：检查分区布局、AVB、属性与 Skyward overlay。
- 当前版本默认本地构建基线为 `OS4.0.8.0.XEQCNXM`，可通过 `--version` 指定与本地原厂镜像一致的完整版本。
- 文档已整理为只描述小米 18、当前支持范围、构建基线与线刷/本地构建方式，不包含本机测试结果或构建产物哈希；`docs/releasing.md` 为手动发布检查清单；GitHub Release 和标签仅由维护者确认后手动创建。
- 删除 GitHub Actions 自动构建/草稿发行、底包渠道清单和在线抓取 OTA 脚本；`lineflash/`、`out/`、`tools/`、`target/`、日志与备份不提交到仓库。
