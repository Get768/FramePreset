from io import BytesIO
import hashlib
import stat
import struct
import unittest
from unittest.mock import patch
from zipfile import ZipFile, ZipInfo

import portable_archive as p

def bundle(*extra, executable=p.X64_EXECUTABLE, defaults=p.GAME_DEFAULTS):
    out = BytesIO()
    with ZipFile(out, 'w') as archive:
        if executable is not None:
            archive.writestr(executable, b"fixture, not an exe")
        if defaults is not None:
            archive.writestr(defaults, b"fake config")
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
                with patch.object(p, "X64_EXECUTABLE_SIZE", 19):
                    self.assertEqual(p.verify_portable_release(raw), p.ArchiveSummary(3, 30))

    def test_rejects_bad_windows_paths(self):
        for name in ("../escape", "/absolute", "C:/file", "dir/COM¹.txt",
                     "dir/aux .txt", "win/../x", "dir/file:stream", "dir/file.",
                     "dir\\x", "dir//x", p.X64_EXECUTABLE.upper(),
                     p.X64_EXECUTABLE+"/child"):
            with self.subTest(name=name), ZipFile(bundle(name)) as archive:
                with self.assertRaises(ValueError):
                    p._inspect(archive)

    def test_rejects_link(self):
        entry = ZipInfo("windows/link")
        entry.create_system = 3
        entry.external_attr = (stat.S_IFLNK | 0o777) << 16
        with ZipFile(bundle(entry)) as archive, self.assertRaises(ValueError):
            p._inspect(archive)

    def test_exact_x64_layout_not_a_different_architecture_or_leaf(self):
        for executable, defaults, size in [
            (p.X64_EXECUTABLE.replace("x86_64", "i686"), p.GAME_DEFAULTS, 19),
            (p.X64_EXECUTABLE.replace("x86_64", "aarch64"), p.GAME_DEFAULTS, 19),
            (p.X64_EXECUTABLE, None, 19),
            ("other/supertuxkart.exe", p.GAME_DEFAULTS, 19),
            (p.X64_EXECUTABLE.upper(), p.GAME_DEFAULTS, 19),
            (p.X64_EXECUTABLE, p.GAME_DEFAULTS, 23),
        ]:
            with self.subTest(executable=executable, defaults=defaults, size=size):
                with ZipFile(bundle(executable=executable, defaults=defaults)) as archive:
                    with patch.object(p, "X64_EXECUTABLE_SIZE", size):
                        with self.assertRaisesRegex(ValueError, "exact Windows x64 release layout"):
                            p._inspect(archive)


    def test_selected_image_rejects_bad_headers_alternate_architecture_and_byte_drift(self):
        blob = bytearray(256)
        blob[:2] = b"MZ"
        struct.pack_into("<I", blob, 60, 128)
        blob[128:134] = b"PE\0\0\x64\x86"
        blob[152:154] = b"\x0b\x02"
        valid = bytes(blob)
        with patch.object(p, "X64_EXECUTABLE_SIZE", len(blob)):
            with patch.object(p, "X64_EXECUTABLE_SHA256", hashlib.sha256(valid).hexdigest()):
                p.verify_x64_executable(BytesIO(valid))
                for offset, value, reason in [
                    (0, 0, "invalid Windows image header"),
                    (60, 1, "invalid Windows image header"),
                    (132, 0x4c, "not a Windows AMD64"),
                    (152, 0x0b, "Windows x64 image digest mismatch"),
                ]:
                    changed = bytearray(valid)
                    changed[offset] = value
                    if offset == 152:
                        changed[-1] = 4
                    with self.subTest(offset=offset):
                        with self.assertRaisesRegex(ValueError, reason):
                            p.verify_x64_executable(BytesIO(changed))
                with self.assertRaisesRegex(ValueError, "image size mismatch"):
                    p.verify_x64_executable(BytesIO(valid[:-1]))
