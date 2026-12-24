from io import BytesIO
import hashlib
import stat
import unittest
from unittest.mock import patch
from zipfile import ZipFile, ZipInfo

import portable_archive as p

def bundle(*extra):
    out = BytesIO()
    with ZipFile(out, 'w') as archive:
        archive.writestr("windows/bin/supertuxkart.exe", b"fixture, not an exe")
        for entry in extra:
            archive.writestr(entry, b"")
    out.seek(0)
    return out

class PortableReleaseTests(unittest.TestCase):
    def test_digest_before_inspection(self):
        raw = bundle("windows/data/test.bin")
        with patch.object(p, "RELEASE_SIZE", len(raw.getvalue())):
            with self.assertRaisesRegex(ValueError, "digest mismatch"):
                p.verify_portable_release(raw)
            with patch.object(p, "RELEASE_SHA256", hashlib.sha256(raw.getvalue()).hexdigest()):
                self.assertEqual(p.verify_portable_release(raw), p.ArchiveSummary(2, 19))

    def test_rejects_bad_windows_paths(self):
        for name in ("../escape", "/absolute", "C:/file", "dir/COM¹.txt",
                     "dir/aux .txt", "win/../x", "dir/file:stream", "dir/file.",
                     "dir\\x", "dir//x", "WINDOWS/BIN/SUPERTUXKART.EXE",
                     "windows/bin/supertuxkart.exe/child"):
            with self.subTest(name=name), ZipFile(bundle(name)) as archive:
                with self.assertRaises(ValueError):
                    p._inspect(archive)

    def test_rejects_link(self):
        entry = ZipInfo("windows/link")
        entry.create_system = 3
        entry.external_attr = (stat.S_IFLNK | 0o777) << 16
        with ZipFile(bundle(entry)) as archive, self.assertRaises(ValueError):
            p._inspect(archive)
