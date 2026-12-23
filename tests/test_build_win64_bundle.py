"""Portable assembler tests. All PE seeds are synthetic headers, not Windows execution."""
import contextlib
import hashlib
import io
import struct
import subprocess
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from tools import build_win64_bundle as m


def fake_pe():
    b=bytearray(256)
    b[:2]=b"MZ"
    struct.pack_into("<I",b,0x3c,0x80)
    b[0x80:0x84]=b"PE\0\0"
    struct.pack_into("<H",b,0x84,0x8664)
    struct.pack_into("<H",b,0x98,0x20b)
    return bytes(b)


def zdata(mapping):
    stream=io.BytesIO()
    with zipfile.ZipFile(stream,"w") as z:
        for path, data in mapping.items(): z.writestr(path,data)
    stream.seek(0)
    return zipfile.ZipFile(stream)


def rc():
    data={n:fake_pe() for n in ("python.exe","pythonw.exe","python315.dll",
            "DLLs/_tkinter.cp315-win_amd64.pyd","DLLs/tcl90.dll","DLLs/tcl9tk90.dll")}
    data.update({"LICENSE.txt":b"synthetic test notice","Lib/os.py":b"", "Lib/tkinter/__init__.py":b"",
            "Lib/tkinter/ttk.py":b"", "tcl/extra-license.txt":b"synthetic component notice"})
    return data


class AssembleTests(unittest.TestCase):
    def test_candidate_keeps_runtime_notices_and_relative_entry(self):
        src={"FramePreset-source/aethertune/__main__.py":b"print('offline')",
             "FramePreset-source/aethertune/__init__.py":b""}
        with tempfile.TemporaryDirectory() as td,zdata(rc()) as r,zdata(src) as s:
            dst=Path(td)/"candidate.zip"
            m.render(r,s,dst,"0"*64)
            with zipfile.ZipFile(dst) as chk:
                for n,v in rc().items(): self.assertEqual(chk.read(m.TOP+"/runtime/"+n),v)
                self.assertIn(b'%~dp0runtime\\pythonw.exe" -E -s -B -m aethertune',chk.read(m.TOP+"/FramePreset.cmd"))
                self.assertIn(m.TOP+"/app/aethertune/__main__.py",chk.namelist())
            original=m.sha(dst)
            with self.assertRaises(FileExistsError): m.render(r,s,dst,"0"*64)
            self.assertEqual(original,m.sha(dst))

    def test_case_reserved_and_traversal(self):
        for bad in [{"a/x":b"x","A/y":b"y"},{"a":b"a","a/file":b"x"},{"CON.txt":b"bad"},{"../name":b"bad"}]:
            with self.subTest(bad=bad), zdata(bad) as z, self.assertRaises(ValueError):
                m.inventory(z,10,1024)

    def test_missing_tk_and_incorrect_arch(self):
        base=rc(); del base["DLLs/tcl9tk90.dll"]
        with zdata(base) as z, self.assertRaisesRegex(ValueError,"Tcl/Tk"):
            m.runtime_layout(z)
        base=rc(); b=bytearray(base["python.exe"])
        struct.pack_into("<H",b,0x84,0x14c); base["python.exe"]=bytes(b)
        with zdata(base) as z,self.assertRaisesRegex(ValueError,"x64"):
            m.runtime_layout(z)

    def test_noncurated_source(self):
        for bad in ("extra/secret.log","pkg/.env","pkg/key.pem","pkg/bin/foo.exe"):
            vals={"pkg/aethertune/__init__.py":b"","pkg/aethertune/__main__.py":b"", bad:b""}
            with self.subTest(bad=bad),zdata(vals) as z,self.assertRaises(ValueError):
                m.source_layout(z)

    def test_cli_mismatched_pin_does_not_make_output(self):
        with tempfile.TemporaryDirectory() as td:
            p=Path(td); not_runtime=p/"untrusted.zip"; not_runtime.write_bytes(b"fixture")
            output=p/"output.zip"
            cp=subprocess.run([sys.executable,"-B",m.__file__,str(not_runtime),str(not_runtime),
                               str(output),"--source-sha256","0"*64],capture_output=True,timeout=5)
            self.assertEqual(cp.returncode,1)
            self.assertIn(b"pinned official",cp.stderr)
            self.assertFalse(output.exists())


if __name__=="__main__":
    unittest.main()
