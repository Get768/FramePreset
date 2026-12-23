"""Assemble a release candidate offline. A successful build is not native Windows QA.

Input: a *vetted FramePreset source ZIP* and the exact official full CPython 3.15.3
Windows x64 ZIP. This tool deliberately cannot fetch files, install software, or run
either input. It will not overwrite an existing output package.
"""
from __future__ import annotations

import argparse
import hashlib
import re
import shutil
import stat
import struct
import tempfile
import zipfile
from pathlib import Path, PurePosixPath

RUNTIME_SIZE = 35_843_172
RUNTIME_SHA = "dbc2e800084e725942726e67cc8d9e65574b3c8287f3f09bb89429a8ac284307"
SOURCE = "https://www.python.org/ftp/python/3.15.3/windows-3.15.3.json"
MODULE = "aethertune"
TOP = "FramePreset-x64"
DEVICE = re.compile(r"(?:CON|PRN|AUX|NUL|COM[1-9¹²³]|LPT[1-9¹²³]|CONIN\$|CONOUT\$)", re.I)


def sha(path: Path) -> str:
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def inventory(z: zipfile.ZipFile, count: int, budget: int) -> dict[str, zipfile.ZipInfo]:
    entries = z.infolist()
    if not 0 < len(entries) <= count:
        raise ValueError("number of ZIP entries is out of bounds")
    files: dict[str, zipfile.ZipInfo] = {}
    seen: set[str] = set()
    typed: dict[str, tuple[str, bool]] = {}
    total = 0
    for entry in entries:
        name = entry.filename.rstrip("/") if entry.is_dir() else entry.filename
        parts = name.split("/")
        if any(not p or p in {".", ".."} or any(ord(c) < 32 or c in '\\:*?"<>|' for c in p)
               or p.endswith((" ", ".")) or DEVICE.fullmatch(p.split(".")[0]) for p in parts):
            raise ValueError(f"unsafe archive name: {name!r}")
        mode = stat.S_IFMT(entry.external_attr >> 16)
        if mode not in (0, stat.S_IFREG, stat.S_IFDIR) or entry.flag_bits & 1:
            raise ValueError(f"special or encrypted ZIP member: {name}")
        if (mode == stat.S_IFDIR and not entry.is_dir()) or (mode == stat.S_IFREG and entry.is_dir()):
            raise ValueError(f"ambiguous member type: {name}")
        folded = name.casefold()
        if folded in seen:
            raise ValueError(f"duplicate archive path: {name}")
        seen.add(folded)
        for depth in range(1, len(parts)+1):
            p = "/".join(parts[:depth])
            value = (p, depth != len(parts) or entry.is_dir())
            if typed.setdefault(p.casefold(), value) != value:
                raise ValueError(f"case or file/directory collision: {p}")
        if entry.is_dir():
            continue
        total += entry.file_size
        if entry.file_size > 32*1024*1024 or total > budget:
            raise ValueError("uncompressed ZIP contents exceed limit")
        files[name] = entry
    return files


def require_amd64(z: zipfile.ZipFile, entry: zipfile.ZipInfo) -> None:
    with z.open(entry) as f:
        head = f.read(4096)
    if len(head) < 64 or head[:2] != b"MZ":
        raise ValueError(f"not a PE file: {entry.filename}")
    pe, = struct.unpack_from("<I", head, 0x3c)
    if pe + 26 > len(head) or head[pe:pe+4] != b"PE\0\0" or \
       struct.unpack_from("<H", head, pe+4)[0] != 0x8664 or \
       struct.unpack_from("<H", head, pe+24)[0] != 0x20b:
        raise ValueError(f"not x64 PE32+: {entry.filename}")


def runtime_layout(z: zipfile.ZipFile) -> dict[str, zipfile.ZipInfo]:
    files = inventory(z, 18000, 256*1024*1024)
    lower = {name.casefold(): entry for name, entry in files.items()}
    for name in ("license.txt", "python.exe", "pythonw.exe", "python315.dll",
                 "lib/os.py", "lib/tkinter/__init__.py", "lib/tkinter/ttk.py"):
        if name not in lower:
            raise ValueError(f"not the expected full (non-embed) runtime: missing {name}")
    for name in ("python.exe", "pythonw.exe", "python315.dll"):
        require_amd64(z, lower[name])
    for pattern in (r"_tkinter(?:\.[\w-]+)?\.pyd", r"tcl90t?\.dll", r"(?:tcl9)?tk90t?\.dll"):
        matches = [i for name, i in lower.items() if re.fullmatch(pattern, name.rsplit("/", 1)[-1])]
        if not matches:
            raise ValueError(f"required Tcl/Tk binary not found: {pattern}")
        for i in matches:
            require_amd64(z, i)
    return files


def source_layout(z: zipfile.ZipFile) -> dict[str, zipfile.ZipInfo]:
    files = inventory(z, 1000, 32*1024*1024)
    marker = MODULE + "/__main__.py"
    prefix = [n[:-len(marker)] for n in files if n == marker or n.endswith("/" + marker)]
    if len(prefix) != 1 or prefix[0] + MODULE + "/__init__.py" not in files:
        raise ValueError("source ZIP must contain a single importable aethertune entry point")
    if any(not n.startswith(prefix[0]) for n in files):
        raise ValueError("source ZIP contains files outside its project root")
    forbidden = {".git", ".env", ".venv", "__pycache__", "build", "dist", "node_modules"}
    for n in files:
        p = PurePosixPath(n)
        if forbidden.intersection(x.casefold() for x in p.parts) or p.suffix.lower() in {
                ".exe", ".dll", ".pyd", ".pyc", ".pfx", ".pem", ".key", ".sqlite", ".sqlite3", ".log"}:
            raise ValueError(f"not a curated source-only ZIP: {n}")
    return {n[len(prefix[0]):]: f for n, f in files.items()}


def emit(f: zipfile.ZipFile, name: str, data: bytes) -> None:
    zi = zipfile.ZipInfo(f"{TOP}/{name}", date_time=(2020,1,1,0,0,0))
    zi.create_system, zi.external_attr, zi.compress_type = 3, 0o100644 << 16, zipfile.ZIP_DEFLATED
    f.writestr(zi, data)


def batch(lines: list[str]) -> bytes:
    return ("\r\n".join(lines)+"\r\n").encode("ascii")


def render(runtime: zipfile.ZipFile, source: zipfile.ZipFile, output: Path, source_hash: str) -> None:
    # Validate both ZIPs before publishing anything. Retain every runtime file, including licenses.
    runtime_files = runtime_layout(runtime)
    source_files = source_layout(source)
    base = ["@echo off", "setlocal DisableDelayedExpansion", 'set "TCL_LIBRARY="',
            'set "TK_LIBRARY="', 'set "TCLLIBPATH="', 'pushd "%~dp0app" || exit /b 2']
    finish = ['set "framepreset_exit=%errorlevel%"', "popd", "exit /b %framepreset_exit%"]
    with tempfile.TemporaryFile(dir=output.parent) as stage:
        with zipfile.ZipFile(stage, "w", allowZip64=False) as out:
            for folder, archive, roster in (("app", source, source_files), ("runtime", runtime, runtime_files)):
                for name in sorted(roster):
                    emit(out, folder+"/"+name, archive.read(roster[name]))
            emit(out, "FramePreset.cmd", batch(base+[r'"%~dp0runtime\pythonw.exe" -E -s -B -m aethertune']+finish))
            emit(out, "FramePreset-console.cmd", batch(base+[r'"%~dp0runtime\python.exe" -E -s -B -m aethertune']+finish))
            emit(out, "Verify-Tk.cmd", batch(base+[
                r'''"%~dp0runtime\python.exe" -I -B -c "import sys,tkinter as t; r=t.Tk(); r.withdraw(); r.update_idletasks(); print(sys.version, 'Tk', r.tk.call('info', 'patchlevel')); r.destroy()"''',
                'set "framepreset_exit=%errorlevel%"', "popd", "pause", "exit /b %framepreset_exit%"]))
            emit(out, "RUNTIME-SOURCE.txt", ("Unmodified files: full CPython 3.15.3 Windows x64 ZIP.\n"
                 f"Official release manifest: {SOURCE}\nUpstream ZIP SHA-256: {RUNTIME_SHA}\n"
                 f"Reviewed application source ZIP SHA-256: {source_hash}\n"
                 "Retain the complete runtime/ tree and its original LICENSE.txt and component notices.\n"
                 "Run Verify-Tk.cmd and the application on a clean Windows x64 machine before release.\n").encode("utf-8"))
        stage.seek(0)
        # Exclusive output creation prevents clobbering an earlier candidate.
        with output.open("xb") as target:
            try:
                shutil.copyfileobj(stage, target, 1024*1024)
            except BaseException:
                target.close()
                output.unlink(missing_ok=True)
                raise


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("runtime_zip", type=Path)
    ap.add_argument("source_zip", type=Path)
    ap.add_argument("output_zip", type=Path)
    ap.add_argument("--source-sha256", required=True, help="published digest of the reviewed source archive")
    args = ap.parse_args()
    try:
        if args.output_zip.exists():
            raise ValueError("output must be a new local filename")
        if not re.fullmatch("[a-f0-9]{64}", args.source_sha256):
            raise ValueError("expected lowercase SHA-256 for the reviewed source ZIP")
        if args.runtime_zip.stat().st_size != RUNTIME_SIZE or sha(args.runtime_zip) != RUNTIME_SHA:
            raise ValueError("runtime does not match the pinned official full Windows x64 ZIP")
        if args.source_zip.stat().st_size > 32*1024*1024 or sha(args.source_zip) != args.source_sha256:
            raise ValueError("source ZIP does not match the supplied digest/size bounds")
        with zipfile.ZipFile(args.runtime_zip) as runtime, zipfile.ZipFile(args.source_zip) as app:
            render(runtime, app, args.output_zip, args.source_sha256)
        print(f"Candidate ZIP: {args.output_zip}\nSHA-256: {sha(args.output_zip)}\nNative Windows execution NOT verified by assembler.")
    except (OSError, ValueError, zipfile.BadZipFile) as exc:
        ap.exit(1, f"FramePreset: {exc}\n")


if __name__ == "__main__":
    main()
