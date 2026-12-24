"""Read-only admission for the official SuperTuxKart 1.5 Windows archive."""
from dataclasses import dataclass
import hashlib
import re
import stat
from zipfile import ZipFile

RELEASE_URL = (
    "https://github.com/supertuxkart/stk-code/releases/download/1.5/"
    "SuperTuxKart-1.5-win.zip"
)
RELEASE_SIZE = 922_430_727
RELEASE_SHA256 = "9df7e2d67e8562127a3bb633030f1bd4ee77fa9e7f0ae110897473025af8acdc"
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
        total += item.file_size
        if total > 4 * 1024**3:
            raise ValueError("archive expansion budget exceeded")
    if any(prefix in nodes and not nodes[prefix]
           for path in nodes for i in range(1, len(path)) for prefix in (path[:i],)):
        raise ValueError("file used as a parent")
    if not any(path[-1] == "supertuxkart.exe" and not directory
               for path, directory in nodes.items()):
        raise ValueError("archive has no SuperTuxKart executable")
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
