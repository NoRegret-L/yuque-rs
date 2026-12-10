import hashlib
import pathlib
import tempfile
import unittest
import zipfile

from scoop_manifest import manifest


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
            with self.assertRaises(ValueError):
                manifest(archive, "v0.1.0-preview", "NoRegret-L/yuque-rs")

    def test_rejects_wrong_archive_layout(self):
        with tempfile.TemporaryDirectory() as directory:
            archive = pathlib.Path(directory) / "bad.zip"
            with zipfile.ZipFile(archive, "w") as package:
                package.writestr("nested/yuque.exe", b"fixture")
            with self.assertRaises(ValueError):
                manifest(archive, "v0.1.0", "NoRegret-L/yuque-rs")
