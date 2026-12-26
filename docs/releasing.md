# 发布检查（手动）

本项目只保留本地手动构建和手动发布；版本、标签和 GitHub Release 由维护者在确认测试通过后手动创建，不使用自动构建或自动发布流程。

## 后续线刷版本

- 发布时在发行说明中写明：随包的线刷 overlay 基于 **`OS4.0.8.0.XEQCNXM`** 构建。
- 不在发行说明中限定底包版本。`lineflash/flash_skyward.bat` 读取手机现有 `vendor_boot` 并只更新 Skyward overlay，**不限制手机当前底包版本**；只需满足小米 18、128 MiB `vendor_boot` v4 布局、codename 为 `venice` 等前提。
- 版本号与 Git 标签由维护者在发布时确认，不要自动修改版本号，也不要在未确认前推送标签或创建 Release。

## 手动发布前检查

- [ ] 编译 `skyward`、`skyward-pack` 和静态 `system-init`，刷新 `scripts/build_lineflash_overlay.py` 的输出。
- [ ] 如需附带完整镜像，把原厂镜像放在 `stock/vendor_boot.img`，运行 `scripts/build_local_vendor_boot.py --version OS4.0.8.0.XEQCNXM --stock stock/vendor_boot.img --out <输出路径>`，并确认 `verify_vendor_boot.py` 通过。
- [ ] 运行 `cargo test --locked --workspace`、`cargo clippy --locked --workspace --all-targets -- -D warnings` 以及必要的真机测试。
- [ ] 核对 `lineflash/flash_skyward.bat` 与 `lineflash/bin/` 已包含在提交中；它们不是 Python 生成物。检查 `lineflash/` 不含完整原厂 `vendor_boot.img`、`lineflash/bak/` 或 `lineflash/flash_skyward.log`。
- [ ] 核对 `.gitignore` 已排除本地 `out/`、`tools/`、`target/`、`stock/`、根目录残留镜像和线刷日志/备份。
- [ ] 核对 [`changes.md`](../changes.md) 与 [`changes.json`](../changes.json) 已反映相对上游基准的差异；清理文档中的本机路径、测试输出摘要和临时结果，发行说明只保留构建基线、实际改动、已知限制和校验方法。
- [ ] 由维护者确认后，再手动创建 GitHub Release、填写发行说明并上传所需附件。

## 已知限制

- 线刷脚本依赖设备支持 `fastboot fetch vendor_boot`；不支持的 bootloader/fastbootd 会停止而不写入。
- 自动回写只适用于可识别的小米 18 `vendor_boot` v4 布局；布局变化、设备不符或空间不足时会拒绝修补。
- 实机验证范围需在发行说明中如实写明，不把离线构建或完整性校验当作真机测试结果。
