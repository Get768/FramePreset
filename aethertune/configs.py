"""Local-only, offline game config profiles. Preview never writes; apply is opt-in.

A backup record is committed before replacing the target. Restore refuses a changed
target or changed backup. Close the game/launcher first; no cross-process filesystem
API can lock an unrelated application's editing strategy on every supported volume.
"""
from __future__ import annotations

import codecs
import contextlib
import ctypes
import dataclasses
import datetime as dt
import difflib
import hashlib
import json
import os
from pathlib import Path
from .i18n import Message, exception_text
import re
import stat
import tempfile
import uuid

class ConfigError(ValueError):
    """Expected, actionable rejection; no elevated rights should be requested."""

class _RollbackJournalError(ConfigError):
    """The target reached its original bytes; recording completion failed."""


_ROLLBACK_HISTORY_WARNING = (
    "The original bytes were restored, but the history could not be updated. Retry rollback to finish recording it."
)
_MARKER = b"1\n"
_PENDING = "restore-pending"


MAX_CONFIG = 512 * 1024
UE_KEYS = {"sg.ShadowQuality": (0, 3), "sg.EffectsQuality": (0, 3),
           "sg.PostProcessQuality": (0, 3), "sg.ViewDistanceQuality": (0, 3),
           "sg.TextureQuality": (0, 3)}
UE_PRESETS = {
    "max_fps": (0, 0, 0, 1, 1),
    "balanced": (1, 1, 1, 2, 2),
    "potato": (0, 0, 0, 0, 0),
    "visual": (3, 3, 3, 3, 3),
}
PROFILE = {"1601580": "unreal", "367520": "unity", "demo-unreal": "unreal", "demo-unity": "unity"}
_ID = re.compile(r"[0-9a-f]{32}\Z")
_sha = lambda raw: hashlib.sha256(raw).hexdigest()


def _path(v):
    p = Path(v)
    # Reject dot traversal, network/device paths, alternate streams, control chars.
    if not p.is_absolute() or ".." in p.parts or str(p).startswith(("\\\\", "//")):
        raise ConfigError("Choose an absolute local path with no redirects.")
    if any(":" in s or any(ord(c) < 32 for c in s) for s in p.parts[1:]):
        raise ConfigError("Invalid local path.")
    return p


def _check_path(p, *, leaf=False, existing=True):
    """Refuse symlinks, Windows reparse points, and multiply linked target files."""
    p = _path(p)
    for part in (*reversed(p.parents), p):
        try:
            s = part.lstat()
        except FileNotFoundError:
            if existing:
                raise ConfigError(Message("Path not found: {name}", name=part.name))
            continue
        if stat.S_ISLNK(s.st_mode) or getattr(s, "st_file_attributes", 0) & 0x400:
            raise ConfigError("Links and reparse points are not supported.")
        if part != p and not stat.S_ISDIR(s.st_mode):
            raise ConfigError("Invalid parent directory.")
        if leaf and part == p and (not stat.S_ISREG(s.st_mode) or s.st_nlink != 1):
            raise ConfigError("Choose a regular local file without additional links.")
    return p


def _read(p, limit=MAX_CONFIG):
    _check_path(p, leaf=True)
    with p.open("rb") as f:
        s = os.fstat(f.fileno())
        if not stat.S_ISREG(s.st_mode) or s.st_nlink != 1 or s.st_size > limit:
            raise ConfigError("The file is too large or is not a regular file.")
        data = f.read(limit + 1)
    if len(data) > limit:
        raise ConfigError("The file exceeds the allowed size.")
    return data


def _decode(raw):
    for bom, enc in ((codecs.BOM_UTF32_LE,"utf-32-le"),(codecs.BOM_UTF32_BE,"utf-32-be"),
                     (codecs.BOM_UTF8,"utf-8"),(codecs.BOM_UTF16_LE,"utf-16-le"),
                     (codecs.BOM_UTF16_BE,"utf-16-be"),(b"","utf-8")):
        if raw.startswith(bom):
            try:
                txt = raw[len(bom):].decode(enc, "strict")
            except UnicodeError as exc:
                raise ConfigError("Unsupported encoding. Changes are blocked.") from exc
            if "\0" in txt or len(txt.splitlines()) > 12000:
                raise ConfigError("The configuration is binary or too large.")
            return txt, bom, enc


def _kind(s):
    v = str(s).strip().lower()
    if v in ("ue4", "ue5", "ue", "unreal") or v.startswith("unreal engine") or v.startswith("unreal "):
        return "unreal"
    if v.startswith("unity"):
        return "unity"
    return ""


def _gid(s):
    return str(s).strip().lower().removeprefix("steam:")


def _limits(kind):
    return dict(UE_KEYS) if kind == "unreal" else {"job-worker-count": (1, min(64, max(1, os.cpu_count() or 1)))}


def _parse(txt, kind):
    # Keep original characters and record spans: do not reserialize the entire INI.
    lines = txt.splitlines(keepends=True)
    keys = _limits(kind)
    names = {n.casefold(): n for n in keys}
    active = kind == "unity"
    sections = 0
    slots = {}
    for i, line in enumerate(lines):
        body = line.rstrip("\r\n")
        if kind == "unreal" and body.lstrip().startswith("["):
            sm = re.fullmatch(r"\s*\[([^\]\r\n]+)\]\s*(?:[;#].*)?", body)
            if not sm:
                raise ConfigError("An INI section header is ambiguous. The file was not changed.")
            active = sm[1].casefold() == "scalabilitygroups"
            if active:
                sections += 1
            continue
        if not active or not body.strip() or body.lstrip().startswith((";", "#", "//")):
            continue
        m = re.match(r"\s*([^=]+?)\s*=\s*", body)
        if not m:
            continue
        key = names.get(m[1].strip().casefold())
        if key is None:
            continue
        if key in slots:
            raise ConfigError(Message("Duplicate setting: {key}", key=key))
        vm = re.fullmatch(r"([+-]?\d+)([ \t]*(?:(?:;|#|//).*)?)", body[m.end():])
        if not vm or len(vm[1]) > 9:
            raise ConfigError(Message("Unexpected value for {key}. Automatic changes are blocked.", key=key))
        slots[key] = (i, m.end(), m.end()+len(vm[1]), int(vm[1]))
    if kind == "unreal" and sections != 1:
        raise ConfigError("Exactly one [ScalabilityGroups] section is required.")
    return lines, slots


@dataclasses.dataclass(frozen=True)
class Plan:
    root: Path
    config: Path
    engine: str
    game_id: str
    edits: tuple[tuple[str, int], ...]
    diff: str
    before_sha256: str
    after_sha256: str

    @property
    def changed(self):
        return self.before_sha256 != self.after_sha256


def _mkdirs(p):
    _check_path(p, existing=False)
    p.mkdir(parents=True, exist_ok=True, mode=0o700)
    _check_path(p)


def _new_file(p, data):
    with p.open("xb") as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())


def _journal_mark(path):
    """Write a complete marker before publishing it, without an in-place partial marker."""
    fd, name = tempfile.mkstemp(prefix=".rollback-", suffix=".tmp", dir=path.parent)
    stage = Path(name)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(_MARKER)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(stage, path)
    finally:
        stage.unlink(missing_ok=True)


def _has_marker(path):
    try:
        path.lstat()
    except FileNotFoundError:
        return False
    if _read(path, 64) != _MARKER:
        raise ConfigError("The backup history entry is damaged.")
    return True


def _replace(target, data, expected):
    """Prepare sibling first, then compare and atomically replace (no in-place truncation)."""
    original = _read(target)
    if _sha(original) != expected:
        raise ConfigError("The file changed. Generate a new preview to continue.")
    attrs = target.stat()
    if not attrs.st_mode & stat.S_IWUSR or getattr(attrs, "st_file_attributes", 0) & 1:
        raise ConfigError("The file is read-only.")
    fd, name = tempfile.mkstemp(prefix=".aethertune-", suffix=".tmp", dir=target.parent)
    stage = Path(name)
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(data); f.flush(); os.fsync(f.fileno())
        if os.name != "nt":
            os.chmod(stage, stat.S_IMODE(attrs.st_mode))
        if _sha(_read(target)) != expected or _sha(_read(stage)) != _sha(data):
            raise ConfigError("The target changed or the temporary file failed verification.")
        if os.name == "nt":
            # ReplaceFile preserves security descriptors/attributes where supported.
            from ctypes import wintypes
            fn = ctypes.WinDLL("kernel32", use_last_error=True).ReplaceFileW
            fn.argtypes = (wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.LPCWSTR,
                           wintypes.DWORD, ctypes.c_void_p, ctypes.c_void_p)
            fn.restype = wintypes.BOOL
            if not fn(str(target), str(stage), None, 0, None, None):
                raise OSError(ctypes.get_last_error(), "Windows could not safely replace the file")
        else:
            os.replace(stage, target)
    finally:
        stage.unlink(missing_ok=True)


class ConfigService:
    def __init__(self, state_dir: Path):
        self.state = _path(Path(state_dir).absolute())
        self.store = self.state / "config-history"

    def _expected(self, root, kind, gid):
        if PROFILE.get(gid) != kind:
            raise ConfigError("No approved profile for this game and engine. Monitoring only.")
        root = _check_path(root)
        if not root.is_dir():
            raise ConfigError("Installation directory not found.")
        if gid.startswith("demo-"):
            if root != self.state / "sample-games" / kind:
                raise ConfigError("The demo profile only works within its own sample directory.")
            return root / ("GameUserSettings.ini" if kind == "unreal" else "boot.config")
        if root.parent.name.lower() != "common" or root.parent.parent.name.lower() != "steamapps":
            raise ConfigError("Choose a recognized Steam installation, not an arbitrary directory.")
        app = root.parent.parent / ("appmanifest_" + gid + ".acf")
        text, _, _ = _decode(_read(app, 512*1024))
        # Work with physical ACF lines; MULTILINE '$' leaves the carriage
        # return in CRLF files, causing legitimate Windows manifests to fail.
        lines = re.split(r"\r\n|\n|\r", text)
        for key, value in (("appid", gid), ("installdir", root.name)):
            field = re.compile(r'[ \t]*"' + key + r'"[ \t]+"([^"\r\n]+)"[ \t]*', re.IGNORECASE)
            vals = [match[1] for line in lines if (match := field.fullmatch(line))]
            if len(vals) != 1 or vals[0].casefold() != value.casefold():
                raise ConfigError("The Steam manifest does not match this game directory.")
        anticheat = ("EasyAntiCheat", "EasyAntiCheat_EOS", "BattlEye", "Vanguard",
                     "EasyAntiCheat_EOS_Setup.exe", "start_protected_game.exe")
        probes = [root, root/"Frostpunk2"/"Binaries"/"Win64", root/"Frostpunk2"/"Plugins", root/"hollow_knight_Data"/"Plugins"]
        if any((folder / name).exists() for folder in probes for name in anticheat):
            raise ConfigError("Known anti-cheat files were detected. Monitoring only.")
        if gid == "1601580":
            _check_path(root/"Frostpunk2"/"Binaries"/"Win64"/"Frostpunk2-Win64-Shipping.exe", leaf=True)
            local = os.environ.get("LOCALAPPDATA")
            if not local:
                raise ConfigError("LOCALAPPDATA could not be found.")
            return _path(Path(local))/"11bitstudios"/"Frostpunk2"/"Steam"/"Saved"/"Config"/"Windows"/"GameUserSettings.ini"
        _check_path(root/"hollow_knight.exe", leaf=True)
        _check_path(root/"UnityPlayer.dll", leaf=True)
        return root/"hollow_knight_Data"/"boot.config"

    def candidates(self, root: Path, engine: str, game_id: str):
        try:
            path = self._expected(Path(root), _kind(engine), _gid(game_id))
            _check_path(path, leaf=True)
            return [path]
        except (ConfigError, OSError):
            return []

    def _load(self, root, config, engine, game_id):
        root, path = _path(Path(root)), _path(Path(config))
        kind, gid = _kind(engine), _gid(game_id)
        if path != self._expected(root, kind, gid):
            raise ConfigError("This is not the selected game's settings file. Changes are blocked.")
        raw = _read(path)
        txt, bom, enc = _decode(raw)
        lines, slots = _parse(txt, kind)
        if kind == "unreal" and not slots:
            raise ConfigError("No supported settings were found. Save your settings in the game first.")
        return root, path, kind, gid, raw, txt, bom, enc, lines, slots

    def inspect(self, root: Path, config: Path, engine: str, game_id: str):
        result = dict(path=str(config), writable=False, reason="", keys={}, limits={}, presets=[])
        try:
            _, _, kind, _, _, _, _, _, _, slots = self._load(root,config,engine,game_id)
            keys = {k:v[3] for k,v in slots.items()}
            limits = _limits(kind)
            if kind == "unreal":
                limits = {k:v for k,v in limits.items() if k in keys}
            result.update(writable=True, keys=keys, limits=limits,
                          presets=list(UE_PRESETS) if kind=="unreal" else [])
        except (OSError, ConfigError) as exc:
            result["reason"] = exception_text(exc)
        return result

    def _plan(self, root, config, engine, game_id, preset, edits):
        root,path,kind,gid,raw,txt,bom,enc,lines,slots = self._load(root,config,engine,game_id)
        if preset is not None and edits is not None:
            raise ConfigError("Choose either a preset or manual settings.")
        if preset is not None:
            if kind != "unreal" or preset not in UE_PRESETS:
                raise ConfigError("This preset is not supported.")
            edit = {k:v for k,v in zip(UE_KEYS, UE_PRESETS[preset]) if k in slots}
        else:
            edit = dict(edits or {})
        limits = _limits(kind)
        if not edit:
            raise ConfigError("No settings were selected.")
        for k,v in edit.items():
            if k not in limits or type(v) is not int or not limits[k][0] <= v <= limits[k][1]:
                raise ConfigError(Message("Unsupported setting or value: {key}", key=str(k)))
            if k in slots:
                i,start,end,old = slots[k]
                if old != v:
                    lines[i]=lines[i][:start]+str(v)+lines[i][end:]
            elif kind == "unity" and k == "job-worker-count":
                # Standalone Player documents this boot.config key. Never add native-jobs flags.
                eol = next(iter(re.findall(r"\r\n|\n|\r",txt)), "\r\n")
                tail = bool(txt.endswith(("\n","\r")))
                if txt and not tail:
                    lines.append(eol)
                lines.append(k+"="+str(v)+(eol if tail else ""))
            else:
                raise ConfigError(Message("A missing setting was not added: {key}", key=k))
        after = "".join(lines)
        raw2 = bom + after.encode(enc, "strict")
        if len(raw2)>MAX_CONFIG:
            raise ConfigError("The edited file exceeds the allowed size.")
        diff="\n".join(difflib.unified_diff(txt.splitlines(), after.splitlines(),
                         fromfile=path.name+" (before)",tofile=path.name+" (after)",lineterm=""))
        return Plan(root,path,kind,gid,tuple(sorted(edit.items())),diff,_sha(raw),_sha(raw2)),raw,raw2

    def preview(self, root, config, engine, game_id, preset=None, edits=None):
        return self._plan(root,config,engine,game_id,preset,edits)[0]

    @contextlib.contextmanager
    def _lock(self):
        _mkdirs(self.store)
        lock = self.store/"busy.lock"
        _check_path(lock,existing=False,leaf=True)
        try:
            fd = os.open(lock, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
        except FileExistsError as exc:
            raise ConfigError("Backup history is in use. After a crash, close all instances and check busy.lock.") from exc
        try:
            os.close(fd); yield
        finally:
            lock.unlink()

    def apply(self, plan: Plan) -> str:
        # Never trust bytes passed by a caller: revalidate profile, source and the actual diff.
        if not isinstance(plan, Plan) or not plan.changed:
            raise ConfigError("There are no changes to apply.")
        with self._lock():
            fresh,original,after = self._plan(plan.root,plan.config,plan.engine,plan.game_id,None,dict(plan.edits))
            if fresh != plan:
                raise ConfigError("The file or profile changed after the preview. Generate a new preview.")
            ident = uuid.uuid4().hex
            rec = self.store/ident
            rec.mkdir(mode=0o700,exist_ok=False)
            meta=dict(id=ident, root=str(plan.root), path=str(plan.config), engine=plan.engine,
                      game_id=plan.game_id, created=dt.datetime.now(dt.timezone.utc).isoformat(),
                      before_sha256=plan.before_sha256, after_sha256=plan.after_sha256)
            _new_file(rec/"original.bin", original)
            if _sha(_read(rec/"original.bin")) != plan.before_sha256:
                raise ConfigError("The backup failed verification.")
            # Keep both exact versions: Undo itself has a verified before-image as well.
            _new_file(rec/"applied.bin", after)
            if _sha(_read(rec/"applied.bin")) != plan.after_sha256:
                raise ConfigError("The new file version failed verification.")
            _new_file(rec/"record.json", json.dumps(meta,ensure_ascii=False).encode("utf-8"))
            try:
                _replace(plan.config,after,plan.before_sha256)
            except Exception:
                # The transaction record stays for diagnosis; never display as an applied edit.
                _new_file(rec/"not-applied",b"1\n")
                raise
            return ident

    def _record(self, ident):
        if not isinstance(ident,str) or not _ID.fullmatch(ident):
            raise ConfigError("Invalid backup ID.")
        rec=self.store/ident
        try:
            meta=json.loads(_read(rec/"record.json",32768))
            if meta["id"]!=ident or not all(isinstance(meta[k],str) for k in (
                "root","path","engine","game_id","created","before_sha256","after_sha256")):
                raise ValueError()
            if not all(re.fullmatch(r"[a-f0-9]{64}", meta[key]) for key in ("before_sha256","after_sha256")):
                raise ValueError()
        except (KeyError,ValueError,TypeError,OSError) as exc:
            raise ConfigError("The backup history entry is damaged.") from exc
        return rec, meta

    def list_backups(self):
        if not self.store.exists():
            return []
        _check_path(self.store)
        records=[]
        for entry in self.store.iterdir():
            if _ID.fullmatch(entry.name):
                try:
                    rec,meta=self._record(entry.name)
                    if (rec/"not-applied").exists():
                        continue
                    try:
                        meta["restored"] = _has_marker(rec/"restored")
                    except (ConfigError, OSError):
                        # Keep a damaged completion marker visible and block restore preflight.
                        meta["restored"] = False
                    records.append(meta)
                except ConfigError:
                    continue
        return sorted(records,key=lambda m:m["created"],reverse=True)

    def _restore_input(self, ident):
        rec,meta=self._record(ident)
        target=_path(Path(meta["path"]))
        allowed=self._expected(_path(Path(meta["root"])),_kind(meta["engine"]),_gid(meta["game_id"]))
        if allowed!=target:
            raise ConfigError("The file does not match the saved backup profile.")
        raw=_read(rec/"original.bin")
        if _sha(raw)!=meta["before_sha256"] or _sha(_read(rec/"applied.bin"))!=meta["after_sha256"]:
            raise ConfigError("The backup is damaged. Nothing was restored.")
        if _has_marker(rec/"restored") or (rec/"not-applied").exists():
            raise ConfigError("This entry is not an active change.")
        pending = _has_marker(rec/_PENDING)
        return rec,meta,target,raw,pending

    def _restore_unlocked(self, ident):
        rec,meta,target,raw,pending=self._restore_input(ident)
        current = _sha(_read(target))
        if pending and current == meta["before_sha256"]:
            # Prior attempt already reached the original bytes. Repair metadata only.
            pass
        elif current == meta["after_sha256"]:
            if not pending:
                _journal_mark(rec/_PENDING)
            _replace(target,raw,meta["after_sha256"])
        else:
            raise ConfigError("The file changed. Generate a new preview to continue.")
        try:
            _journal_mark(rec/"restored")
        except OSError as exc:
            raise _RollbackJournalError(Message(_ROLLBACK_HISTORY_WARNING)) from exc

    def restore(self, ident: str):
        with self._lock():
            self._restore_unlocked(ident)

    def restore_all(self, game_id: str | None = None) -> int:
        """Preflight every affected file before changes. Atomic per file, not across files."""
        with self._lock():
            sequence=[r for r in self.list_backups() if not r["restored"]
                      and (game_id is None or r["game_id"]==_gid(game_id))]
            current={}
            for r in sequence:
                _,meta,target,_,pending=self._restore_input(r["id"])
                if target not in current:
                    current[target]=_sha(_read(target))
                if current[target]!=meta["after_sha256"] and not (pending and current[target]==meta["before_sha256"]):
                    raise ConfigError(Message("No files were restored because of a conflict in {path}", path=target))
                current[target]=meta["before_sha256"]
            done=0
            for r in sequence:
                try:
                    self._restore_unlocked(r["id"]); done+=1
                except (OSError,ConfigError) as exc:
                    if isinstance(exc, _RollbackJournalError):
                        done += 1  # Bytes count as restored; the ledger can be reconciled on retry.
                    raise ConfigError(Message("Restored {count} of {total} entries. The remaining entries were not changed: {detail}", count=done, total=len(sequence), detail=exception_text(exc))) from exc
            return done

    def create_demo(self, engine="unreal"):
        """Explicit opt-in sample, confined to app state. Never replaces existing sample data."""
        kind=_kind(engine)
        if not kind:
            raise ConfigError("Unknown engine.")
        root=self.state/"sample-games"/kind
        _mkdirs(root)
        path=self._expected(root,kind,"demo-"+kind)
        _check_path(path,leaf=True,existing=False)
        if not path.exists():
            text=("[ScalabilityGroups]\r\n; Original demo scene settings\r\n"+
                  "".join(k+"=2\r\n" for k in UE_KEYS)) if kind=="unreal" else "# Demo boot.config\r\njob-worker-count=1\r\n"
            _new_file(path, text.encode("utf-8"))
        return root,path,kind,"demo-"+kind

# Read-only inspector for manually selected files. Key and value allowlists matter:
# never print full configuration lines, paths, parent object names, or parser errors.
_VIEW = {
    k.casefold(): k for k in (
        *UE_KEYS, "sg.ResolutionQuality", "sg.AntiAliasingQuality", "sg.ReflectionQuality",
        "sg.GlobalIlluminationQuality", "sg.FoliageQuality", "sg.ShadingQuality",
        "job-worker-count", "ShadowQuality", "TextureQuality", "EffectsQuality",
        "PostProcessQuality", "ViewDistanceQuality", "AntiAliasing", "VSync", "bUseVSync",
        "FrameRateLimit", "FPSLimit", "fps_max", "RenderScale", "ResolutionScale",
        "ResolutionSizeX", "ResolutionSizeY", "ScreenWidth", "ScreenHeight",
        "FullscreenMode", "MotionBlur", "Bloom", "RayTracing", "DLSS", "FSR", "XeSS",
    )
}
_PROTECT = re.compile(r"passw|passwd|secret|token|credential|auth|api.?key|account|private|profile.?id|session",re.I)
_ENUM = {"true","false","on","off","low","medium","high","ultra","epic","auto","native",
         "balanced","performance","quality","windowed","borderless","fullscreen","disabled","enabled"}

def inspect_file(path: Path, tr=None) -> str:
    """Summarize recognized numeric/enum graphics fields without exposing unrelated values."""
    from xml.etree import ElementTree as ET
    path = _path(Path(path))
    suffix = path.suffix.casefold()
    names = {".json":"JSON",".xml":"XML",".yml":"YAML (scalar mappings)",
             ".yaml":"YAML (scalar mappings)",".ini":"INI",".cfg":"CFG",".config":"CONFIG"}
    if suffix not in names:
        raise ConfigError("Choose a JSON, XML, YAML, INI, CFG, or .config file.")
    raw = _read(path, 256*1024)
    txt, bom, encoding = _decode(raw)
    found = {}
    seen_nodes=0
    def budget(depth=0):
        nonlocal seen_nodes
        seen_nodes+=1
        if seen_nodes>4096 or depth>24: raise ConfigError("The file structure is too complex to inspect.")
    def add(key, val):
        if not isinstance(key,str) or key.casefold() not in _VIEW: return
        if not isinstance(val,(str,int,bool,float)): return
        display = str(val).strip()
        if len(display)>32: return
        if display.casefold() in _ENUM:
            display=display.casefold()
        elif re.fullmatch(r"[+-]?\d{1,8}(?:\.\d{1,4})?",display) and -1<=float(display)<=65536:
            pass
        else: return
        values=found.setdefault(_VIEW[key.casefold()],set())
        if len(values)<3: values.add(display)
    def walk_json(node,depth=0):
        budget(depth)
        if isinstance(node,dict):
            for k,v in node.items():
                if _PROTECT.search(k): continue
                add(k,v); walk_json(v,depth+1)
        elif isinstance(node,list):
            for v in node: walk_json(v,depth+1)
    if suffix==".json":
        def obj(pairs):
            obj={}
            for k,v in pairs:
                if k in obj: raise ConfigError("A JSON key occurs more than once. The result is ambiguous.")
                obj[k]=v
            return obj
        try: walk_json(json.loads(txt,object_pairs_hook=obj))
        except (json.JSONDecodeError,RecursionError) as exc: raise ConfigError("The JSON is invalid or nested too deeply.") from exc
    elif suffix==".xml" or (suffix==".config" and txt.lstrip().startswith("<")):
        if re.search(r"<!\s*(?:DOCTYPE|ENTITY)\b|<\?xml-stylesheet\b",txt,re.I):
            raise ConfigError("XML DTDs, external entities, and includes are blocked.")
        try: top=ET.fromstring(txt)
        except (ET.ParseError,ValueError,RecursionError) as exc: raise ConfigError("Invalid XML.") from exc
        def walk_xml(node,depth=0):
            budget(depth)
            tag=node.tag.rsplit("}",1)[-1]
            if tag.lower()=="include" or "www.w3.org/2001/XInclude" in node.tag:
                raise ConfigError("XML includes are blocked.")
            if _PROTECT.search(tag): return
            attrs={k.rsplit("}",1)[-1].casefold():v for k,v in node.attrib.items()}
            key_name = attrs.get("key",attrs.get("name",""))
            if _PROTECT.search(key_name): return
            add(tag,(node.text or "").strip())
            for key,value in attrs.items(): add(key,value)
            add(key_name,attrs.get("value",node.text or ""))
            for child in node: walk_xml(child,depth+1)
        walk_xml(top)
    elif suffix in {".yaml",".yml"}:
        # Intentionally not a general YAML loader: scalar dictionaries only, no constructors,
        # interpolation, includes, tags, anchors, lists, merge keys or multi-line scalars.
        parents=[]
        for line in txt.splitlines():
            if not line.strip() or line.lstrip().startswith("#"): continue
            if line.strip() in {"---","..."}: continue
            if "\t" in line: raise ConfigError("Only YAML with scalar mappings and space indentation is supported.")
            m=re.fullmatch(r"( *)([A-Za-z0-9_.-]+):(?:[ ]+(.*)|[ ]*)",line)
            if not m: raise ConfigError("Only simple YAML mappings are supported.")
            pad=len(m[1]); key=m[2]; val=(m[3] or "").split(" #",1)[0].strip()
            while parents and parents[-1][0]>=pad: parents.pop()
            budget(len(parents))
            if val and val[0] in "!&*|>{[-": 
                if not re.fullmatch(r"-\d+(?:\.\d+)?",val):
                    raise ConfigError("YAML references, tags, lists, and complex scalars are not supported.")
            skip=any(p[1] for p in parents) or bool(_PROTECT.search(key))
            if not val: parents.append((pad,skip))
            elif not skip: add(key,val.strip("\"'"))
    else:
        sensitive_section=False
        for line in txt.splitlines():
            st=line.strip()
            if not st or st.startswith(("#",";","//")): continue
            budget()
            if st.startswith("["):
                sensitive_section=bool(_PROTECT.search(st)); continue
            if sensitive_section: continue
            m=re.fullmatch(r'([A-Za-z0-9_.-]+)\s*(?:=\s*|\s+)("[^"]*"|[^;#\s]+)(?:\s*(?:;|#|//).*)?',st)
            if m: add(m[1],m[2].strip('"'))
    render = tr or (lambda source, **fields: source.format(**fields))
    head=render("{format} · {encoding} · {count} bytes · read-only",
                format=names[suffix], encoding=encoding.upper()+(" BOM" if bom else ""), count=len(raw))
    if not found: return head+"\n"+render("No recognized graphics settings found.")+" "+render("Read-only inspection; other values are hidden.")
    rows=[f"{k}: "+(" / ".join(sorted(v)) if len(v)==1 else render("Multiple values")) for k,v in sorted(found.items())]
    return head+"\n"+"\n".join(rows[:32])+("\n…" if len(rows)>32 else "")

ConfigService.inspect_file = staticmethod(inspect_file)

