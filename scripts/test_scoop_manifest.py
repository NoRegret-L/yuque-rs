import hashlib
import pathlib
import tempfile
import unittest
import zipfile

from scoop_manifest import manifest
from preview_tag import preview_tag


class ManifestTests(unittest.TestCase):
    def test_release_manifest(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "yuque-x86_64-pc-windows-msvc.zip"
            with zipfile.ZipFile(archive, "w") as package:
                package.writestr("yuque.exe", b"fixture")
            result = manifest(archive, "v0.1.0", "NoRegret-L/yuque-rs")
            self.assertEqual(result["version"], "0.1.0")
            self.assertEqual(result["bin"], "yuque.exe")
            self.assertEqual(
                result["architecture"]["64bit"]["hash"],
                hashlib.sha256(archive.read_bytes()).hexdigest(),
            )
            preview = manifest(archive, "v0.1.0-preview.26", "NoRegret-L/yuque-rs")
            self.assertNotIn("autoupdate", preview)
            self.assertEqual(preview["version"], "0.1.0-preview.26")
            with self.assertRaises(ValueError):
                manifest(archive, "v0.1.0-preview", "NoRegret-L/yuque-rs")

    def test_rejects_wrong_archive_layout(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "bad.zip"
            with zipfile.ZipFile(archive, "w") as package:
                package.writestr("nested/yuque.exe", b"fixture")
            with self.assertRaises(ValueError):
                manifest(archive, "v0.1.0", "NoRegret-L/yuque-rs")

    def test_preview_tag_monotonic(self):
        self.assertEqual(preview_tag("0.1.0", 26, "0.1.0-preview.3"), "v0.1.0-preview.26")
        self.assertEqual(preview_tag("0.1.0", 26, "0.1.0-preview.26"), "v0.1.0-preview.26")
        for current in ("0.1.0", "0.1.0-preview.27", "0.2.0"):
            with self.assertRaises(ValueError):
                preview_tag("0.1.0", 26, current)
