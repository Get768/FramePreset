"""Temporary power scheme switching; narrowly scoped optional Windows elevation."""
from __future__ import annotations
import os
import re
import subprocess
import uuid, contextlib
from pathlib import Path
from dataclasses import dataclass
from .state import atomic_json, bounded_json
from .i18n import Message
from .power_elevation import (
    STANDARD_SCHEMES, LIMITED, UNCONFIRMED, ElevationExited, ElevationNotStarted,
    ElevationUncertain, elevate_standard_scheme, system_directory,
)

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
    folder=system_directory()
    exe=str(folder/"powercfg.exe")
    cp=subprocess.run([exe,*args],stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,stderr=subprocess.STDOUT,
                      cwd=str(folder),creationflags=subprocess.CREATE_NO_WINDOW,timeout=6,check=False)
    codepage=ctypes.windll.kernel32.GetOEMCP()
    text=cp.stdout.decode(f"cp{codepage}",errors="replace")
    if cp.returncode:
        raise RuntimeError(Message("Windows rejected the power plan request: {detail}", detail=text.strip()[:400]))
    return text

@dataclass(frozen=True)
class PowerPreview:
    operation: str
    source: str
    target: str
    source_label: str
    target_label: str
    journal_id: str | None = None


STALE_PREVIEW = "The power plan changed. Review a new preview before requesting administrator access."
EXPLICIT_OK = "Confirm the exact power plan switch before requesting administrator access."
_READ_JOURNAL = object()


class PowerSession:
    def __init__(self,base: Path,runner=powercfg,*,elevator=elevate_standard_scheme):
        self.journal=base/"power-session.json"
        self.run=runner
        self._elevator=elevator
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
        if (not isinstance(obj,dict) or
            not all(isinstance(obj.get(k),str) and re.fullmatch(GUID,obj[k]) for k in ("before","after")) or
            type(obj.get("elevation_pending",False)) is not bool):
            raise RuntimeError("Invalid power recovery journal. Nothing was changed.")
        return obj

    def preview_elevated_change(self, target: str):
        return self._preview_elevated("change",target)

    def preview_elevated_restore(self):
        return self._preview_elevated("restore")

    def _preview_elevated(self, operation, target=None, *, journal=_READ_JOURNAL):
        data=self.pending() if journal is _READ_JOURNAL else journal
        if data and data.get("elevation_pending"):
            raise ElevationUncertain(UNCONFIRMED)
        source=self.active()
        ident=None
        if operation=="change":
            if data:
                raise RuntimeError("Finish the existing power session first.")
        elif operation=="restore":
            if not data or source!=data["after"]:
                raise RuntimeError("Another app changed the power plan. Automatic rollback stopped.")
            if not isinstance(data.get("id"),str) or not re.fullmatch(r"[a-f0-9]{32}",data["id"]):
                raise RuntimeError("Invalid power recovery journal. Nothing was changed.")
            target,ident=data["before"],data["id"]
        else:
            raise ValueError(EXPLICIT_OK)
        plans=self.plans()
        if (type(target) is not str or target not in STANDARD_SCHEMES or source not in STANDARD_SCHEMES or
            source not in plans or target not in plans):
            raise ValueError(LIMITED)
        if source==target:
            raise ValueError("That plan is already active.")
        return PowerPreview(operation,source,target,plans[source],plans[target],ident)

    def apply_elevated(self, preview, *, confirmed=False):
        if type(preview) is not PowerPreview or confirmed is not True:
            raise ValueError(EXPLICIT_OK)
        with self._exclusive():
            original=self.pending()
            fresh=self._preview_elevated(preview.operation,preview.target,journal=original)
            if fresh!=preview or self.pending()!=original:
                raise RuntimeError(STALE_PREVIEW)
            command=(dict(original) if original else
                     {"before":preview.source,"after":preview.target,"id":uuid.uuid4().hex})
            incomplete=dict(command,elevation_pending=True)
            atomic_json(self.journal,incomplete)  # No broker call until recovery is recorded.
            result=None
            try:
                self._elevator(preview.target)  # one GUID, never a path or a command
            except ElevationNotStarted:
                if original:
                    atomic_json(self.journal,original)
                else:
                    self.journal.unlink(missing_ok=True)
                raise
            except ElevationExited as err:
                result=err  # This command is known to have ended, even if it failed.
            except ElevationUncertain:
                raise
            except Exception as err:
                raise ElevationUncertain(UNCONFIRMED) from err

            # Even a green exit status does not prove the scheme is active in this account.
            # If read-back fails, keep the pending journal and do not assume completion.
            try:
                observed=self.active()
                if (preview.operation=="change" and observed==preview.source or
                    preview.operation=="restore" and observed==preview.target):
                    self.journal.unlink()
                    self.owned=None
                else:
                    atomic_json(self.journal,command)
                    if preview.operation=="change" and observed==preview.target:
                        self.owned=command["id"]
            except (OSError,ValueError,RuntimeError) as err:
                raise ElevationUncertain(UNCONFIRMED) from err
            if result is not None:
                raise result
            if observed!=preview.target:
                raise RuntimeError("Windows did not confirm the requested power plan." if preview.operation=="change"
                                   else "Windows did not confirm restoration of the previous plan.")
            return True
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
        if data.get("elevation_pending"):
            raise ElevationUncertain(UNCONFIRMED)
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
