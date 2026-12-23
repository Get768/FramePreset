"""Temporary, consent-driven power scheme switching. No elevation or new plans."""
from __future__ import annotations
import os
import re
import subprocess
import uuid, contextlib
from pathlib import Path
from .state import atomic_json, bounded_json
from .i18n import Message

GUID = r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}"
def parse_plans(text: str):
    rows=[]
    for line in text.splitlines():
        m=re.search(GUID,line)
        if m:
            label=line[m.end():].strip().rstrip("*").strip().strip("()")
            rows.append((m.group().lower(),label or m.group().lower()))
    return dict(rows)

def powercfg(*args: str) -> str:
    if os.name!="nt":
        raise RuntimeError("Power plan changes are available on Windows.")
    import ctypes
    buf=ctypes.create_unicode_buffer(32768)
    count=ctypes.windll.kernel32.GetSystemDirectoryW(buf,len(buf))
    if not 0<count<len(buf):
        raise RuntimeError("Could not locate the Windows system directory.")
    exe=str(Path(buf.value)/"powercfg.exe")
    cp=subprocess.run([exe,*args],stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,
                      creationflags=subprocess.CREATE_NO_WINDOW,timeout=6,check=False)
    codepage=ctypes.windll.kernel32.GetOEMCP()
    text=cp.stdout.decode(f"cp{codepage}",errors="replace")
    if cp.returncode:
        raise RuntimeError(Message("Windows rejected the power plan request: {detail}", detail=text.strip()[:400]))
    return text

class PowerSession:
    def __init__(self,base: Path,runner=powercfg):
        self.journal=base/"power-session.json"
        self.run=runner
        self.owned=None
    @contextlib.contextmanager
    def _exclusive(self):
        # OS locks (not just "exists" files) are released on process death.
        self.journal.parent.mkdir(parents=True,exist_ok=True)
        fh=open(self.journal.with_suffix(".lock"),"a+b")
        try:
            if os.name=="nt":
                import msvcrt
                # Locking beyond EOF is supported; one byte also makes the region inspectable.
                fh.seek(0,2)
                if fh.tell()==0:
                    fh.write(b"0")
                    fh.flush()
                fh.seek(0)
                try:
                    msvcrt.locking(fh.fileno(),msvcrt.LK_NBLCK,1)
                except OSError as e:
                    raise RuntimeError("Another instance is working on the power plan.") from e
            else:
                import fcntl
                try:
                    fcntl.flock(fh,fcntl.LOCK_EX|fcntl.LOCK_NB)
                except OSError as e:
                    raise RuntimeError("Another instance is working on the power plan.") from e
            yield
        finally:
            fh.close()
    def plans(self):
        return parse_plans(self.run("/list"))
    def active(self):
        match=re.search(GUID,self.run("/getactivescheme"))
        if not match:
            raise RuntimeError("Windows did not return the active plan ID.")
        return match.group().lower()
    def pending(self):
        try:
            obj=bounded_json(self.journal,2048)
        except FileNotFoundError:
            return None
        if not isinstance(obj,dict) or not all(isinstance(obj.get(k),str) and re.fullmatch(GUID,obj[k]) for k in ("before","after")):
            raise RuntimeError("Invalid power recovery journal. Nothing was changed.")
        return obj
    def change(self,after: str):
        with self._exclusive():
            return self._change(after)
    def _change(self,after: str):
        if self.pending():
            raise RuntimeError("Finish the existing power session first.")
        if not isinstance(after,str) or not re.fullmatch(GUID,after) or after not in self.plans():
            raise ValueError("Select a plan already installed on this PC.")
        before=self.active()
        if before==after:
            raise ValueError("That plan is already active.")
        ident=uuid.uuid4().hex
        atomic_json(self.journal,{"before":before,"after":after,"id":ident})
        self.owned=ident
        try:
            self.run("/setactive",after)
            if self.active()!=after:
                raise RuntimeError("Windows did not confirm the requested power plan.")
        except Exception:
            # Only discard a journal if nothing changed. An interrupted write is recoverable.
            if self.active()==before:
                self.journal.unlink(missing_ok=True)
            raise
    def restore(self, *, only_owned=False):
        if only_owned and not self.owned:
            return False
        with self._exclusive():
            return self._restore(only_owned)
    def _restore(self,only_owned):
        data=self.pending()
        if only_owned and (not data or data.get("id")!=self.owned):
            return False
        if not data:
            return False
        current=self.active()
        if current==data["before"]:
            self.journal.unlink()
            self.owned=None
            return True
        if current!=data["after"]:
            raise RuntimeError("Another app changed the power plan. Automatic rollback stopped.")
        self.run("/setactive",data["before"])
        if self.active()!=data["before"]:
            raise RuntimeError("Windows did not confirm restoration of the previous plan.")
        self.journal.unlink()
        self.owned=None
        return True
    def forget(self):
        # Explicit UI confirmation is required. Never change host power state here.
        with self._exclusive():
            self.journal.unlink(missing_ok=True)
            self.owned=None
