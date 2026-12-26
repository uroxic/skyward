"""Shared identity helpers for local Xiaomi 18 (venice) vendor_boot builds."""
import json
import tomllib

DEFAULT = "venice"
SIZE = 128 << 20


def require(ok, message):
    if not ok:
        raise ValueError(message)


def encode(row):
    return "".join(f"{k} = {json.dumps(v, ensure_ascii=False)}\n" for k, v in row.items())


def image_config(text, row):
    """Attach the local stock build identity embedded in skyward/device.toml."""
    config = tomllib.loads(text)
    require("image_base" not in config, "设备配置已含打包身份")
    require(config["device"]["model"] == row["name"].replace("小米", "Xiaomi"), "打包机型不符")
    require(row["partition"] == "vendor_boot" and "stock" not in config, "小米 18 仅使用 vendor_boot 原厂镜像")
    fields = {k: row[k] for k in ("version", "partition", "sha256")}
    return text.rstrip() + "\n\n[image_base]\n" + encode(fields)


def verify_identity(device, props, version):
    """Check the stock ramdisk identity and exact build version."""
    wanted = version.encode() if isinstance(version, str) else version
    accepted = {wanted}
    # Some China production ramdisks omit only the final "XM".
    if wanted.endswith(b"CNXM"):
        accepted.add(wanted[:-2])

    def values(name):
        prefix = name + b"="
        return {line[len(prefix):] for line in props.splitlines() if line.startswith(prefix)}

    require(values(b"ro.product.system.device") == {device.encode()}, "wrong stock phone")
    require(values(b"ro.build.version.release_or_codename") == {b"17"}, "wrong Android release")
    builds = values(b"ro.build.version.incremental")
    require(len(builds) == 1 and builds <= accepted, "wrong stock build")
    for partition in (b"system", b"vendor", b"odm"):
        require(values(b"ro." + partition + b".build.version.incremental") == builds,
                "inconsistent stock build properties")
