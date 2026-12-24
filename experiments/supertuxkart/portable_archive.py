"""Read-only admission for the official SuperTuxKart 1.5 Windows archive."""
from dataclasses import dataclass
import hashlib
import re
import stat
import struct
from zipfile import ZipFile

RELEASE_URL = (
    "https://github.com/supertuxkart/stk-code/releases/download/1.5/"
    "SuperTuxKart-1.5-win.zip"
)
RELEASE_SIZE = 922_430_727
RELEASE_SHA256 = "9df7e2d67e8562127a3bb633030f1bd4ee77fa9e7f0ae110897473025af8acdc"
RELEASE_ROOT = "SuperTuxKart-1.5-win"
X64_EXECUTABLE = RELEASE_ROOT + "/stk-code/build-x86_64/bin/supertuxkart.exe"
GAME_DEFAULTS = RELEASE_ROOT + "/stk-code/data/stk_config.xml"
X64_EXECUTABLE_SIZE = 14_807_148
X64_EXECUTABLE_SHA256 = "cbbc2e03a79c669c02878a7345e46094657a7a8c4f4fd97496f909a0bcd5a650"
_RESERVED = re.compile(r"(?:CON|PRN|AUX|NUL|COM[1-9¹²³]|LPT[1-9¹²³])", re.I)

@dataclass(frozen=True)
class ArchiveSummary:
    members: int
    uncompressed_bytes: int

def _parts(name: str) -> tuple[str, ...]:
    parts = tuple(name.rstrip("/").split("/"))
    if not name or len(name.encode("utf-16-le")) > 360 or any(
        not part or part in {".", ".."} or part.endswith((".", " "))
        or _RESERVED.fullmatch(part.split(".")[0].rstrip(" "))
        or any(ord(c) < 32 or c in '\\:<>"|?*\x7f' for c in part)
        for part in parts
    ):
        raise ValueError("unsafe Windows archive path")
    return tuple(part.casefold() for part in parts)

def _inspect(z: ZipFile) -> ArchiveSummary:
    nodes = {}
    total = 0
    expected_entries = {}
    files = z.infolist()
    if not 1 <= len(files) <= 24_000:
        raise ValueError("archive member budget exceeded")
    for item in files:
        path = _parts(item.orig_filename)
        kind = stat.S_IFMT(item.external_attr >> 16)
        directory = item.is_dir()
        if path in nodes or kind not in {0, stat.S_IFDIR if directory else stat.S_IFREG}:
            raise ValueError("duplicate or nonordinary archive member")
        if item.flag_bits & 1 or (directory and item.file_size) or item.file_size > 512 * 1024**2:
            raise ValueError("unexpected archive member metadata")
        nodes[path] = directory
        if not directory and item.filename in (X64_EXECUTABLE, GAME_DEFAULTS):
            expected_entries[item.filename] = item.file_size
        total += item.file_size
        if total > 4 * 1024**3:
            raise ValueError("archive expansion budget exceeded")
    if any(prefix in nodes and not nodes[prefix]
           for path in nodes for i in range(1, len(path)) for prefix in (path[:i],)):
        raise ValueError("file used as a parent")
    if (expected_entries.get(X64_EXECUTABLE) != X64_EXECUTABLE_SIZE
            or not expected_entries.get(GAME_DEFAULTS)):
        raise ValueError("archive lacks the exact Windows x64 release layout")
    return ArchiveSummary(len(files), total)

def verify_portable_release(source) -> ArchiveSummary:
    """Check caller-owned open archive bytes; do not extract or execute."""
    source.seek(0, 2)
    if source.tell() != RELEASE_SIZE:
        raise ValueError("release size mismatch")
    source.seek(0)
    digest = hashlib.sha256()
    remaining = RELEASE_SIZE
    while remaining:
        block = source.read(min(1024**2, remaining))
        if not block:
            raise ValueError("archive truncated during verification")
        digest.update(block)
        remaining -= len(block)
    if source.read(1) or digest.hexdigest() != RELEASE_SHA256:
        raise ValueError("release digest mismatch")
    source.seek(0)
    with ZipFile(source) as archive:
        return _inspect(archive)


def verify_x64_executable(source) -> None:
    """Verify bytes of a caller-owned staged image. Do not locate or launch it."""
    source.seek(0, 2)
    if source.tell() != X64_EXECUTABLE_SIZE:
        raise ValueError("Windows x64 image size mismatch")
    source.seek(0)
    dos = source.read(64)
    if len(dos) != 64 or dos[:2] != b"MZ":
        raise ValueError("invalid Windows image header")
    pe = struct.unpack_from("<I", dos, 60)[0]
    if pe < 64 or pe > X64_EXECUTABLE_SIZE - 26:
        raise ValueError("invalid Windows image header")
    source.seek(pe)
    header = source.read(26)
    if (len(header) != 26 or header[:6] != b"PE\0\0\x64\x86"
            or header[24:26] != b"\x0b\x02"):
        raise ValueError("not a Windows AMD64 PE32+ image")
    source.seek(0)
    digest = hashlib.sha256()
    remaining = X64_EXECUTABLE_SIZE
    while remaining:
        block = source.read(min(1024**2, remaining))
        if not block:
            raise ValueError("Windows x64 image truncated during verification")
        digest.update(block)
        remaining -= len(block)
    if source.read(1) or digest.hexdigest() != X64_EXECUTABLE_SHA256:
        raise ValueError("Windows x64 image digest mismatch")
