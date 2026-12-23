"""One local workspace. Settings and logs contain no secrets and are never uploaded."""
from __future__ import annotations
import json
import os
from pathlib import Path
import tempfile
from .i18n import AUTO, LANGUAGES, Message, exception_text

BASE_SETTINGS = {
    "corner": "top-right", "size": 15, "opacity": 86, "margin": 22,
    "mode": "graph", "accent": "#00F0FF", "refresh": 1200,
    "hotkey": "Alt+R", "portable_roots": [], "language": AUTO, "presentmon_path": "",
}
COLORS = ("#00F0FF", "#00E676", "#FFB300", "#F4F4F6")
def state_dir() -> Path:
    if os.name == "nt":
        return Path(os.environ.get("LOCALAPPDATA") or Path.home()/"AppData"/"Local")/"FramePreset"
    return Path(os.environ.get("XDG_STATE_HOME") or Path.home()/".local"/"state")/"FramePreset"

def atomic_json(path: Path, obj: object) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(dir=path.parent, prefix=".aether-", suffix=".tmp")
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as f:
            json.dump(obj, f, ensure_ascii=False, indent=2)
            f.write("\n")
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp, path)
    finally:
        try:
            os.unlink(tmp)
        except FileNotFoundError:
            pass

def bounded_json(path: Path, limit: int = 65536):
    if path.stat().st_size>limit:
        raise ValueError("The settings file is too large.")
    with path.open(encoding="utf-8") as f:
        text=f.read(limit+1)
        if len(text)>limit:
            raise ValueError("The settings file is too large.")
        return json.loads(text)

def sanitize(data: object) -> dict:
    src = data if isinstance(data, dict) else {}
    out = dict(BASE_SETTINGS)
    for k, choices in {"corner":("top-left","top-right","bottom-left","bottom-right"),
                        "mode":("fps","line","graph"),"accent":COLORS,
                        "hotkey":("Alt+R","F10"), "language":(AUTO,*LANGUAGES)}.items():
        if isinstance(src.get(k),str) and src[k] in choices:
            out[k]=src[k]
    for k,lo,hi in (("size",10,28),("opacity",25,100),("margin",0,160),("refresh",500,6000)):
        v=src.get(k)
        if type(v) is int:
            out[k] = min(hi,max(lo,v))
    vs=src.get("portable_roots")
    out["portable_roots"] = list(dict.fromkeys(v for v in vs[:16] if isinstance(v,str) and v and len(v)<=4096)) if isinstance(vs,list) else []
    provider=src.get("presentmon_path")
    if isinstance(provider,str) and len(provider)<=4096 and not any(ord(ch)<32 for ch in provider):
        out["presentmon_path"]=provider
    return out

class Preferences:
    def __init__(self, base: Path):
        self.base, self.path = base, base / "preferences.json"
        self.warning=""
        try:
            obj=bounded_json(self.path)
        except FileNotFoundError:
            obj={}
        except (ValueError, OSError, UnicodeError) as e:
            self.warning=Message("Could not read preferences: {detail}", detail=exception_text(e))
            obj={}
        self.values=sanitize(obj)
    def save(self):
        self.values=sanitize(self.values)
        atomic_json(self.path,self.values)
