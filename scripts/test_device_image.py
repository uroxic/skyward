"""Offline contract tests for the Xiaomi 18 builder profile."""
import hashlib
from pathlib import Path
import tempfile
import unittest

import device_image as image
import firmware_catalog as catalog


class DeviceImages(unittest.TestCase):
    def test_only_xiaomi_18_profile_and_pins_resolve_without_changing_files(self):
        root = catalog.ROOT
        profiles = sorted(p.stem for p in (root / "devices").glob("*.toml"))
        self.assertEqual(profiles, ["venice"])
        stable = catalog.load(root / catalog.MANIFEST)
        beta = catalog.load(root / catalog.BETA_MANIFEST)
        self.assertEqual(set(stable), set(catalog.SUFFIXES))
        self.assertEqual(set(beta), set(catalog.VENDOR_BUILDS))
        cases = [(key, track, pin) for track, rows in (("stable", stable), ("beta", beta))
                 for key, pin in rows.items()]
        for key, track, pin in cases:
            with self.subTest(device=key, version=pin["version"]):
                path, row = image.profile(key, track, pin["version"])
                self.assertEqual(row, pin)
                original = path.read_bytes()
                with image.build_config(path, pin) as generated:
                    self.assertEqual(path, generated)
                    cfg = catalog.load(generated)
                    self.assertEqual(cfg["device"]["codename"], key)
                    self.assertNotIn("stock", cfg)
                self.assertEqual(path.read_bytes(), original)

    def test_unsupported_devices_are_rejected(self):
        for key in ("madrid", "hongkong", "songyuan", "nezha", "houji"):
            with self.subTest(device=key), self.assertRaises(ValueError):
                image.profile(key)

    def test_missing_or_wrong_build_does_not_select_another_channel(self):
        for key, track, version in [("venice", "stable", "OS4.0.100.1.XEQCNXM"),
                                    ("venice", "beta", "OS4.0.6.0.XEQCNXM"),
                                    ("venice", "stable", "OS4.0.999.0.XEQCNXM")]:
            with self.subTest(device=key, track=track), self.assertRaises(ValueError):
                image.profile(key, track, version)

    def test_different_stock_or_truncation_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "sample.img"
            data = bytes(1 << 20)
            row = dict(mib=1, sha256=hashlib.sha256(data).hexdigest())
            p.write_bytes(data)
            image.check_stock(p, row)
            for other in [b"X" + data[1:], data[:-1]]:
                p.write_bytes(other)
                with self.assertRaises(ValueError):
                    image.check_stock(p, row)


if __name__ == "__main__":
    unittest.main()
