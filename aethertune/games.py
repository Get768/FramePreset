"""Offline, read-only launcher catalogues and a bounded, user-selected folder scanner.

Launcher metadata is just a hint. No executable parsing, launching, recursive drive
indexing, network paths or reparse traversal. Engine and protection are independent.
"""
from __future__ import annotations

import hashlib
import itertools
import json
import ntpath
import os
import re
import stat
import xml.etree.ElementTree as ET
from dataclasses import dataclass
from pathlib import Path, PureWindowsPath


@dataclass(frozen=True)
class Game:
    name: str
    path: Path
    launcher: str
    engine: str
    confidence: str
    protected: bool
    game_id: str
    evidence: str = ""


def _local(p: Path):
    # Refuse drive-relative, device/UNC/mapped network locations and every reparse ancestor.
    if not p.is_absolute() or ".." in p.parts or len(str(p))>2048 or len(p.parts)>100:
        return False
    if str(p).startswith(("//",chr(92)*2)):
        return False
    try:
        if os.name=="nt":
            import ctypes
            from ctypes import wintypes
            drive = PureWindowsPath(p).drive
            if len(drive)!=2 or drive[1]!=":" or not drive[0].isascii() or not drive[0].isalpha():
                return False
            fn=ctypes.WinDLL("kernel32",winmode=0x800).GetDriveTypeW
            fn.argtypes,fn.restype=[wintypes.LPCWSTR],wintypes.UINT
            if fn(p.anchor) not in (2,3,6): return False
        for parent in (*reversed(p.parents),p):
            s=parent.lstat()
            if stat.S_ISLNK(s.st_mode) or getattr(s,"st_file_attributes",0)&0x400: return False
        return True
    except (OSError,ValueError,TypeError):
        return False


def _directory(p):
    return _local(p) and p.is_dir()


def _file(p):
    return _local(p) and p.is_file()


_DOS_DEVICE_NAMES = frozenset({"CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"})
_DOS_PORT_NUMBERS = "123456789¹²³"


def _reserved_windows_leaf(name: str) -> bool:
    # Applies the same Windows name policy to launcher fixtures on every host.
    # PureWindowsPath.is_reserved() was removed in Python 3.15.
    check = getattr(ntpath, "isreserved", None)
    if check is not None:
        return check(name)
    # The caller already ruled out separators, control characters, wildcards,
    # streams and trailing punctuation. Older Python needs the DOS-device check.
    device = name.partition(".")[0].rstrip(" ").upper()
    return device in _DOS_DEVICE_NAMES or (
        len(device) == 4 and device[:3] in ("COM", "LPT") and device[3] in _DOS_PORT_NUMBERS
    )


def _leaf(s):
    if not isinstance(s,str) or not 1<=len(s)<=200 or s.endswith((" ",".")):
        return False
    return (s not in {".",".."} and not any(ord(c)<32 or c in '/\\:*?"<>|' for c in s)
            and not _reserved_windows_leaf(s))


def _children(p, limit=400):
    if not _directory(p):
        return []
    try:
        with os.scandir(p) as it:
            return sorted([Path(x.path) for x in itertools.islice(it,limit)],
                          key=lambda x:x.name.casefold())
    except (OSError,ValueError):
        return []


def _read(p, maximum=2**20):
    if not _file(p): return None
    try:
        with p.open("rb") as f: b=f.read(maximum+1)
        if len(b)>maximum: return None
        return b.decode("utf-8-sig")
    except (UnicodeError, OSError): return None


def _json(p):
    try:
        v=json.loads(_read(p) or "null")
        return v if isinstance(v,dict) else {}
    except (ValueError,RecursionError): return {}


_TOKEN=re.compile(r'\s+|//[^\r\n]*|"((?:\\.|[^"\\])*)"|([{}])|([^\s{}"]+)')
def _vdf(text):
    """Bounded Valve KeyValues parser; quotes, escaped paths, nested library folders."""
    if not text or len(text)>2**20: return {}
    tokens=[]
    for token in _TOKEN.finditer(text):
        if len(tokens)>100_000: return {}
        a,b,c=token.groups()
        if a is not None:
            tokens.append(("s",re.sub(r'\\(["\\])',r'\1',a)))
        elif b: tokens.append((b,b))
        elif c: tokens.append(("s",c))
    stack=[{}]; key=None
    for kind,val in tokens:
        if kind=="{":
            if key is None or len(stack)>=20: return {}
            n={};stack[-1][key]=n;stack.append(n);key=None
        elif kind=="}":
            if key is not None or len(stack)<2: return {}
            stack.pop()
        elif key is None: key=val.casefold()
        else: stack[-1][key]=val;key=None
    return stack[0] if len(stack)==1 and key is None else {}


_PROTECTED_IDS={"steam:730","steam:578080","steam:1517290","steam:1172470","steam:1938090",
                "steam:252490","steam:393380","steam:359550","steam:236390","steam:1085660"}
def _acl_marker(names):
    return any(s.startswith(("easyanticheat","easy_anti_cheat","battleye","vgk.","vgc.","eaanticheat","eaaanticheat","equ8"))
               or s in {"start_protected_game.exe","beservice.exe","bedaisy.sys","vgtray.exe"} or s.endswith("_be.exe")
               for s in names)


def _fingerprint(p):
    """Conservative, visible on-disk combinations; no .exe bytes are read."""
    entries={x.name.casefold():x for x in _children(p,600)}
    names=set(entries)
    def directory(name):
        return name in entries and _directory(entries[name])
    def file(name):
        return name in entries and _file(entries[name])
    protected=_acl_marker(names)
    engine, confidence, evidence="Unknown","unknown","No recognized engine markers found"
    def known(e,c,s): return e,c,s
    if file("unityplayer.dll") and any(k.endswith("_data") and directory(k) for k in names):
        engine,confidence,evidence=known("Unity","high","UnityPlayer.dll + *_Data")
    budget=0
    # Unreal, Source and REDengine locate their markers in common shallow layouts.
    for k,node in entries.items():
        if budget>=48: break
        if not directory(k): continue
        budget+=1
        sub={x.name.casefold():x for x in _children(node,120)}
        protected |= _acl_marker(sub)
        if "gameinfo.gi" in sub and _file(sub["gameinfo.gi"]):
            engine,confidence,evidence=known("Source 2","high","gameinfo.gi")
        elif "gameinfo.txt" in sub and _file(sub["gameinfo.txt"]) and "bin" in names and confidence!="high":
            engine,confidence,evidence=known("Source","medium","gameinfo.txt + bin")
        if k=="game":
            for child in list(sub.values())[:48]:
                if _directory(child) and _file(child/"gameinfo.gi"):
                    engine,confidence,evidence=known("Source 2","high","game/*/gameinfo.gi"); break
        if "binaries" in sub and _directory(sub["binaries"]):
            for platformdir in _children(sub["binaries"],8):
                if platformdir.name.casefold()!="win64": continue
                bins=_children(platformdir,180)
                protected |= _acl_marker({x.name.casefold() for x in bins})
                if any(x.name.casefold().endswith("-win64-shipping.exe") and _file(x) for x in bins) and directory("engine"):
                    engine,confidence,evidence=known("Unreal Engine (4/5)","high","Engine + Binaries/Win64/*-Win64-Shipping.exe")
    if confidence=="unknown" and any(k.endswith(".uproject") and file(k) for k in names) and directory("engine"):
        engine,confidence,evidence=known("Unreal Engine (4/5)","high","Engine + .uproject")
    if _file(p/"bin"/"x64"/"Cyberpunk2077.exe") and _directory(p/"archive"/"pc"/"content"):
        engine,confidence,evidence=known("REDengine 4","high","Cyberpunk2077.exe + archive/pc/content")
    elif _file(p/"bin"/"x64"/"witcher3.exe") and directory("content"):
        engine,confidence,evidence=known("REDengine 3","high","witcher3.exe + content")
    elif any(file(k) for k in ("skyrimse.exe","fallout4.exe","starfield.exe")) and directory("data"):
        engine,confidence,evidence=known("Creation Engine (family)","high","Known executable name + Data directory")
    elif directory("data") and directory("patch") and file("initfs_win32"):
        engine,confidence,evidence=known("Frostbite","medium","Data + Patch + initfs_Win32")
    elif any(k.endswith(".cryproject") and file(k) for k in names):
        engine,confidence,evidence=known("CryEngine","medium",".cryproject")
    elif any(file(k) for k in ("doometernalx64vk.exe","doometernalx64.exe")) and directory("base"):
        engine,confidence,evidence=known("id Tech 7","high","DOOM Eternal + base")
    return engine,confidence,evidence,protected


def _str(v,limit=180):
    return " ".join(v.split())[:limit] if isinstance(v,str) else ""


def _game(name,path,launcher,gid,manual=False):
    if not isinstance(path,(str,Path)) or not str(path) or not name: return
    p=Path(path)
    if not _directory(p) or p==Path(p.anchor): return
    engine,confidence,evidence,flag=_fingerprint(p)
    if manual and confidence=="unknown" and not any(x.suffix.casefold()==".exe" and _file(x) for x in _children(p,500)):
        return
    return Game(_str(name),p,launcher,engine,confidence,flag or gid.casefold() in _PROTECTED_IDS,gid,evidence)


def _steam(root):
    libfile=root/"steamapps"/"libraryfolders.vdf"
    libs=[root]
    v=_vdf(_read(libfile)).get("libraryfolders",{})
    if isinstance(v,dict):
        for key,value in list(v.items())[:128]:
            if not key.isdecimal(): continue
            path=value.get("path") if isinstance(value,dict) else value
            if isinstance(path,str) and path and Path(path).is_absolute(): libs.append(Path(path))
    for lib in dict.fromkeys(libs):
        a=lib/"steamapps"
        for m in _children(a,1400):
            match=re.fullmatch(r"appmanifest_(\d{1,15})\.acf",m.name,re.I)
            if not match: continue
            state=_vdf(_read(m)).get("appstate")
            if not isinstance(state,dict): continue
            aid=state.get("appid"); d=state.get("installdir"); n=state.get("name")
            if aid!=match[1] or not _leaf(d) or not _str(n) or aid=="228980": continue
            flags=state.get("stateflags","4")
            if not isinstance(flags,str) or not flags.isdecimal() or len(flags)>12 or not (int(flags)&4): continue
            g=_game(n,a/"common"/d,"Steam","steam:"+aid)
            if g: yield g


def _epic(manifests):
    for m in _children(manifests,900):
        if m.suffix.casefold()!=".item": continue
        d=_json(m); n=_str(d.get("DisplayName"))
        aid=_str(d.get("AppName")); exe=d.get("LaunchExecutable"); loc=d.get("InstallLocation")
        if (d.get("bIsIncompleteInstall") or not n or not _leaf(aid) or not isinstance(exe,str)
            or not exe.casefold().endswith(".exe") or not isinstance(loc,str)): continue
        # The executable is a format discriminator, never launched or opened.
        xp=PureWindowsPath(exe)
        if xp.is_absolute() or xp.drive or ".." in xp.parts or not all(_leaf(k) for k in xp.parts): continue
        g=_game(n,loc,"Epic Games","epic:"+aid)
        if g: yield g


def _gog_at(p):
    for m in _children(p,350):
        mo=re.fullmatch(r"goggame-(\d{1,20})\.info",m.name,re.I)
        if not mo: continue
        d=_json(m); aid=_str(d.get("gameId")); name=_str(d.get("name"))
        if aid!=mo[1] or not name or _str(d.get("rootGameId") or aid)!=aid: continue
        g=_game(name,p,"GOG","gog:"+aid)
        if g: return g


def _xbox_at(p):
    # Only signed-install metadata naming; absence of a protection marker is never a guarantee.
    for root in (p,p/"Content"):
        text=_read(root/"MicrosoftGame.config",262144)
        if not text or "<!DOCTYPE" in text.upper() or "<!ENTITY" in text.upper(): continue
        try: tree=ET.fromstring(text)
        except (ValueError,ET.ParseError): continue
        for el in tree.iter():
            if el.tag.rsplit("}",1)[-1]=="Identity" and _leaf(el.get("Name") or ""):
                aid=el.get("Name");g=_game(p.name,root,"Xbox / GDK","xbox:"+aid)
                if g: return g


def _registry(hive,key,subkeys,values):
    if os.name!="nt": return
    import winreg
    for view in (winreg.KEY_WOW64_32KEY,winreg.KEY_WOW64_64KEY):
        try:
            with winreg.OpenKey(getattr(winreg,hive),key,0,winreg.KEY_READ|view) as h:
                names=[]
                if subkeys:
                    for i in range(500):
                        try: names.append(winreg.EnumKey(h,i))
                        except OSError: break
                else: names=[None]
                for n in names:
                    try:
                        with winreg.OpenKey(getattr(winreg,hive),key+("\\"+n if n else ""),0,winreg.KEY_READ|view) as k:
                            fields={}
                            for keyname in values:
                                try:
                                    val,typ=winreg.QueryValueEx(k,keyname)
                                    if typ==winreg.REG_SZ and isinstance(val,str): fields[keyname]=val
                                except OSError: pass
                            if fields: yield n,fields
                    except OSError: continue
        except OSError: continue


def _automatic():
    if os.name!="nt": return
    base=os.environ.get("ProgramFiles(x86)") or os.environ.get("ProgramFiles")
    steam=[Path(base)/"Steam"] if base else []
    steam.extend(Path(d["SteamPath"]) for _,d in _registry("HKEY_CURRENT_USER",r"Software\Valve\Steam",False,["SteamPath"]) if d.get("SteamPath"))
    for root in dict.fromkeys(steam): yield from _steam(root)
    pd=os.environ.get("ProgramData")
    if pd: yield from _epic(Path(pd)/"Epic/EpicGamesLauncher/Data/Manifests")
    for gid,d in _registry("HKEY_LOCAL_MACHINE",r"SOFTWARE\GOG.com\Games",True,["path","gameName"]):
        if not gid or not gid.isdecimal() or not d.get("path"): continue
        g=_gog_at(Path(d["path"])) or _game(d.get("gameName"),d["path"],"GOG","gog:"+gid)
        if g: yield g
    for gid,d in _registry("HKEY_LOCAL_MACHINE",r"SOFTWARE\Ubisoft\Launcher\Installs",True,["InstallDir","DisplayName"]):
        loc=d.get("InstallDir")
        if gid and gid.isdecimal() and loc:
            g=_game(_str(d.get("DisplayName")) or Path(loc).name,loc,"Ubisoft Connect","ubisoft:"+gid)
            if g: yield g
    for title,d in _registry("HKEY_LOCAL_MACHINE",r"SOFTWARE\EA Games",True,["Install Dir","DisplayName"]):
        loc=d.get("Install Dir")
        if loc and title:
            g=_game(_str(d.get("DisplayName")) or title,loc,"EA (legacy registry)","ea:"+title)
            if g: yield g
    # Only the standard location (no disk enumeration). Other Xbox roots are opt-in.
    sd=os.environ.get("SystemDrive")
    if sd and re.fullmatch(r"[a-zA-Z]:",sd):
        for p in _children(Path(sd+os.sep)/"XboxGames",220):
            if _directory(p):
                g=_xbox_at(p)
                if g: yield g


def discover(selected_roots: list[Path], *, include_launchers=True) -> list[Game]:
    """Each selected path is one game or a library; at most 64 immediate children, no disk roots."""
    found={}
    def add(g):
        if g is not None and len(found)<700:
            normalized=os.path.normcase(str(g.path))
            if normalized not in found or found[normalized].launcher=="Manual": found[normalized]=g
    if include_launchers:
        for g in _automatic():
            add(g)
            if len(found)>=700: break
    def manual(p):
        g=_gog_at(p) or _xbox_at(p)
        if g: return g
        gid="folder:"+hashlib.sha256(os.path.normcase(str(p)).encode("utf-8","replace")).hexdigest()[:16]
        return _game(p.name,p,"Manual",gid,manual=True)
    for x in itertools.islice(selected_roots or [],16):
        p=Path(x)
        if not _directory(p) or p==Path(p.anchor): continue
        if _directory(p/"steamapps"):
            for g in _steam(p): add(g)
            continue
        g=manual(p);add(g)
        if g is None:
            for child in _children(p,64):
                if _directory(child): add(manual(child))
    return sorted(found.values(),key=lambda g:(g.name.casefold(),str(g.path)))
