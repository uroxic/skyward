# 与上游 `kirklin/skyward` 的差异

本文以文本形式说明本分支相对上游 [`kirklin/skyward`](https://github.com/kirklin/skyward) `main` 的功能差异；逐文件的改动清单与文字说明见配套的 [`changes.json`](changes.json)。

- 对照基准：上游 `main` 提交 `0fce28de9b520be712ba27d299f92a84df6d4258`。
- 本分支版本号保持 `0.6.1`，只支持**小米 18（`venice`）**，不使用 GitHub Actions，也不自动构建或自动发布。
- `changes.json` 记录 `upstream.comparison_commit`、文件统计和 `files` 数组；每个条目包含相对上游的 `path`、`status`（`added` / `modified` / `deleted`）、`category` 与中文 `description`。
- 后续同步上游时，以 `changes.json` 的基准提交和 `files` 列表为起点，结合 `git diff <new-upstream>..HEAD` 逐文件核对；合入上游后更新基准提交、文件清单与每个文件的文字说明。

## 与上游同步的通用修复

以下上游通用修复已合入或保持等价实现：

- **解密**：某个非机主用户没有 protector 目录时继续打开其他用户，该用户自身保持关闭状态（上游 `#85`）。
- **备份**：xattr 值含换行时以十六进制保存并还原，避免恢复失败（上游 `#112`）。
- **界面字体**：修复字形轮廓栅格化覆盖到上一行的问题（上游 `#115`）。
- **init 脚本解析**：支持行首 `//` 与 `/* ... */` 注释（上游 `#116`）。
- **命令行**：`/system/bin/recovery` 带子命令或 `--help` 时按 CLI 执行，不再误启动 recovery 服务（上游 `#125`）。
- **安装分区占用**：loop 设备挂载的库 bundle 也计入使用中的分区，安装时能正确换槽（上游 `0fce28d`）。
- **模块依赖**：跨 `vendor_boot`、`vendor_dlkm`、`vendor`、`system_dlkm` 来源解析模块依赖；本分支保留多来源规划与卸载逻辑。
- **振动反馈框架**：合入上游 Cirrus 振动框架、逐交互振动场景与音量关屏反馈；小米 18 保留自己的共振频率、强度配置和普通触摸反馈路径。

上游只针对已移除机型的设备配置和专属测试不再引入：popsicle、annibale、pudding 的设备配置已删除；annibale 的专属 `resume_delay_ms` 字段不需要（本分支在亮屏后统一重新写入触控设置）；pudding 的安全元件测试配置不适用。

## 1. 刷入或更新系统后保住 Skyward recovery

小米 18 没有独立 `recovery` 分区，Skyward 位于 `vendor_boot` 的 recovery 片段：

- 新增 `crates/skyward-install/src/vendor_boot.rs` 与 `skyward-bootimg` 的 LZ4 legacy HC 支持，从原厂或已修补的 `vendor_boot` 中提取、应用和替换 Skyward overlay。
- 保留原厂非 recovery 片段、平台/16K 片段、DTB、bootconfig、AVB 属性、salt 和 rollback index，只重建本地 AVB footer 的 SHA-256 digest，不伪造成厂商签名。
- stock 槽位使用 `Overlay::apply()`；已有 Skyward 的槽位使用 `Overlay::replace()`，先按 `skyward/overlay.manifest` 清理旧 overlay，再按原厂规则应用新 overlay。
- `skyward/overlay.manifest` 显式记录本次实际 `add` / `replace` 的路径，运行中按前后 ramdisk 差异动态重建；旧 manifest 中不再被新 overlay 覆盖的 `replace` 路径会被拒绝修补。
- 安装流程通过 `VendorKept::hold()` 在安装前保存当前 overlay 与槽位摘要，安装结束后按下一启动槽位和摘要变化自动回写；已包含 Skyward 的槽位不会被自动重复覆盖。
- Settings 页新增 `vendor_boot` 手动修补槽位 A/B：原厂槽位走 `apply()`，已有 Skyward 槽位先清理再按 `apply()` 规则覆盖，并记录 kmsg 日志；手动修补不会跳过目标槽位。

## 2. 安装脚本重启/关机拦截与最小 BusyBox

- `BlockedPower` 在安装脚本结束前临时替换 `/sbin`、`/system/bin` 下的 `reboot`、`poweroff`、`halt`、`shutdown`、`setprop`，拒绝 `setprop sys.powerctl` 与 `resetprop sys.powerctl`，并在 AArch64/ARM 子进程用 seccomp 阻止直接调用 `reboot(2)`；脚本结束后恢复原命令。
- 安装页「拦截重启/关机指令」默认开启；「自动重新刷入 Skyward」也接入持久设置。
- 最小静态 BusyBox 只补充原厂和 Skyward 都缺少的 17 个 applet，且不覆盖原厂同名命令；构建与运行时 overlay 提取、替换均保留原厂已有文件。

## 3. 本地 `.img` 更新与 `lineflash/` 线刷

- 「Skyward 更新」从联网检查/下载 GitHub Release 改为选择本地 `.img` 文件（内部存储或 U 盘）。
- 本地更新只提取来源镜像中的 Skyward overlay，应用到下次启动槽位和其他已含 Skyward 的 `vendor_boot` 槽位，不整份写入来源镜像。
- 更新页显示准备/写入进度，失败时区分未写入与部分写入；整份 `vendor_boot` 镜像刷写仍在 Install 页进行。
- `lineflash/` 提供 Windows fastboot 线刷脚本 `lineflash/flash_skyward.bat`（内嵌 PowerShell/C#，不依赖 Python）和随附的 fastboot/ADB 工具。
- `lineflash/overlay/` 只包含 Skyward overlay 文件，不含完整 `vendor_boot`；由 `scripts/build_lineflash_overlay.py` 从仓库源文件生成，是唯一由 Python 生成的线刷目录。`flash_skyward.bat` 与 `lineflash/bin/` 由仓库直接维护，不由脚本生成。
- 线刷脚本支持 active / slot A / slot B / 双槽位：读取手机现有 `vendor_boot` 后只替换 Skyward overlay 并写回，保留目标槽位原厂部分，**不限制手机当前底包版本**；当前随仓库提供的 overlay 基于原厂 `OS4.0.8.0.XEQCNXM` 构建。
- 默认把每个处理槽位的前后镜像保存到 `lineflash/bak/`（被 `.gitignore` 排除），同时输出带时间戳日志到 shell 和默认 `lineflash/flash_skyward.log`；支持 `--dry-run`、`--keep`/`--no-keep`、`--log`/`--no-log`、`--serial`、`--fastboot`、`--overlay`、`--slot`。
- 处理前校验小米 18（`venice`）codename、128 MiB `vendor_boot` v4 布局、本地 AVB 摘要、recovery init 服务和 fragment 表；不满足时停止而不写入。

## 4. 小米 18 设备与硬件适配

- 只保留 `devices/venice.toml`，删除上游其他机型配置、历史底包记录以及对应的构建/发布目标；使用说明、脚本、测试和界面逻辑均限定为 `venice`。
- 设备配置新增或使用的能力：
  - `touch.input_name`：按名称选择主触控设备，避免多面板或事件号顺序变化选错面板；
  - `serve_wake_locks`：在 recovery 中提供 Android `ISystemSuspend` 唤醒锁服务；
  - `stage_vndk`：按设备需要把 VNDK/APEX 映像放入内存 loop 设备，避免占用 `system_ext`；
  - `wlan.release`：退出 WLAN 前按配置恢复驱动状态；
  - 可选 service / owners、主屏分辨率匹配、ST54、NFC、触控和 WLAN 配置、振动强度与共振频率配置。
- 输入：等待指定主触控面板、合并输入设备重扫、处理事件号复用，并在亮屏后重新写入触控设置。
- 显示与亮度：多面板设备按分辨率打开对应 DRM 输出；缺少独立常规亮度上限的面板回退到硬件最大亮度。
- 启动链：可选调优/诊断服务失败不再阻断必需服务；一次性启动脚本设置超时并清理进程组；按需启动/监督服务并解析跨来源模块依赖。
- 密钥与数据：启动顺序中加入唤醒锁/SystemSuspend 条件，避免缺失唤醒锁服务时阻塞 Weaver、KeyMint、Gatekeeper 或 boot control；支持 stage VNDK 库、跨分区模块和 loop bundle 占用检测。
- 无线与振动：WLAN 初始化/释放流程、MTP/服务启动、振动马达共振与强度配置接入小米 18 配置。
- 触摸震动反馈：开启「触摸振动」后，包括返回按钮、物理返回键、开关、按钮、列表项、确认操作、键盘与修饰键、模式锁、亮度/振动强度滑块、音量键调滑块、长按和截图在内的操作均提供反馈；关闭后普通触摸反馈静默，键盘长按连发不重复震动。
- 双系统、备份、UI 等公共代码保留上游通用实现；界面适配小米 18 的 1120×2436 分辨率与输入配置。

## 5. 构建、工具与文档

- 本地 Python 构建脚本：
  - `scripts/build_local_vendor_boot.py`：从本地原厂 `stock/vendor_boot.img` 计算构建身份，生成并校验完整镜像，不依赖网络或外部清单；
  - `scripts/vendor_boot_common.py`：共享厂商镜像布局、版本/身份与校验辅助逻辑；
  - `scripts/build_vendor_boot.py`：从小米 18 原厂镜像重建 overlay 与 AVB；
  - `scripts/verify_vendor_boot.py`：离线检查布局、原厂部分保留、程序/配置/字体/辅助程序、overlay manifest 与 AVB 摘要；
  - `scripts/build_lineflash_overlay.py`：只生成 `lineflash/overlay/`；
  - `scripts/inspect_vb.py`：检查分区布局、AVB、属性与 Skyward overlay。
- 当前默认本地构建基线为 `OS4.0.8.0.XEQCNXM`，可通过 `--version` 指定与本地原厂镜像一致的完整版本。
- 移除 `ci/`、GitHub Actions 工作流、自动构建矩阵、自动发行脚本、底包渠道清单、在线抓取 OTA 脚本以及相关 CI 测试；只保留本地构建和手动发布检查。
- 文档只描述小米 18、当前支持范围、构建基线与线刷/本地构建方式，不包含本机路径、测试统计或构建产物哈希；`changes.md` 与 `changes.json` 记录相对上游的差异，`docs/releasing.md` 为手动发布检查清单。
- `lineflash/`、`out/`、`tools/`、`target/`、`stock/`、根目录残留镜像、日志与备份不提交到仓库。

## 已知限制

- 线刷脚本依赖设备支持 `fastboot fetch vendor_boot`；不支持的 bootloader/fastbootd 会停止而不写入。
- 自动回写只适用于可识别的小米 18 `vendor_boot` v4 布局；布局变化、设备不符或空间不足时会拒绝修补。
- 完整 `vendor_boot` 镜像基于 `OS4.0.8.0.XEQCNXM` 原厂基底构建；手机当前底包不同时，应优先使用 `lineflash` 或仅通过本地 `.img` 更新 overlay。
- 离线构建与完整性校验不等同于厂商签名或真机验证；实机测试范围应在发布说明中如实写明。
