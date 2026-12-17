"""Release gates must fail closed on partial and mixed builds."""

import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest

from release import EXPECTED, check_version, verify_bundle


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name)
        digest = hashlib.sha256(b"payload").hexdigest()
        for name in EXPECTED:
            content = digest if name.endswith(".sha256") else "payload"
            (self.directory / name).write_text(content)

    def test_exact_assets_in_deterministic_order(self):
        lines = verify_bundle(self.directory).splitlines()
        self.assertEqual(len(lines), 17)
        self.assertEqual([x.split()[1] for x in lines], sorted(EXPECTED))

    def test_missing_studio(self):
        (self.directory / "tornad-studio-linux-aarch64.deb").unlink()
        with self.assertRaisesRegex(ValueError, "missing"):
            verify_bundle(self.directory)

    def test_unexpected_files(self):
        (self.directory / "debug.log").touch()
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            verify_bundle(self.directory)

    def test_empty_installer(self):
        (self.directory / "tornad-cli-installer.sh").write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "Invalid"):
            verify_bundle(self.directory)

    def test_corrupt_archive(self):
        (self.directory / "tornad-cli-x86_64-pc-windows-msvc.zip").write_bytes(b"tampered")
        with self.assertRaisesRegex(ValueError, "checksum mismatch"):
            verify_bundle(self.directory)

    def test_matching_version(self):
        check_version("v0.1.0", "0.1.0", "0.1.0", "0.1.0")
        for tag in ["v0.1.1", "v0.1.0-rc", "0.1.0", "v0.1"]:
            with self.assertRaises(ValueError):
                check_version(tag, "0.1.0", "0.1.0", "0.1.0")
        with self.assertRaises(ValueError):
            check_version("v0.1.0", "0.1.0", "0.2.0", "0.1.0")
