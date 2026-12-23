"""Read-only local Windows inventory. Missing telemetry is None, never a guess."""
from __future__ import annotations

import ctypes as C
import json
import os
import subprocess
import threading
import time
import uuid
from pathlib import Path
from .i18n import Message

GIB = 1024 ** 3
NA = "n/a"
# All class/property names below are constants. No user paths go into a command.
_QUERY = r"""
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$ProgressPreference = 'SilentlyContinue'
function Read-Cim($class, $props, $ns) {
  try { @(Get-CimInstance -Namespace $ns -ClassName $class -OperationTimeoutSec 3 -ErrorAction Stop |
    Select-Object -First 48 -Property $props) } catch { }
}
$n='root/cimv2'
$r=[ordered]@{
  cpu=@(Read-Cim Win32_Processor @('Name','NumberOfCores','NumberOfLogicalProcessors','MaxClockSpeed','L2CacheSize','L3CacheSize') $n)
  gpu=@(Read-Cim Win32_VideoController @('Name','DriverVersion','CurrentHorizontalResolution','CurrentVerticalResolution','CurrentRefreshRate') $n)
  ram=@(Read-Cim Win32_PhysicalMemory @('Capacity','ConfiguredClockSpeed','Speed') $n)
  disk=@(Read-Cim MSFT_PhysicalDisk @('FriendlyName','BusType','MediaType','Size') 'root/Microsoft/Windows/Storage')
}
ConvertTo-Json -InputObject $r -Depth 4 -Compress
"""
_SENSOR_QUERY = r"""
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$ProgressPreference = 'SilentlyContinue'
foreach($ns in 'root/LibreHardwareMonitor','root/OpenHardwareMonitor'){
  try {
    $s=@(Get-CimInstance -Namespace $ns -ClassName Sensor -Filter "SensorType='Temperature' OR SensorType='Load' OR SensorType='SmallData'" -OperationTimeoutSec 2 -ErrorAction Stop |
      Select-Object -First 192 Name,Value,Identifier,SensorType)
    if($s.Count){ ConvertTo-Json -InputObject $s -Depth 3 -Compress; break }
  } catch { }
}
"""


def _query(script: str, timeout: int):
    if os.name != "nt":
        return None
    sysroot = os.environ.get("SystemRoot")
    if not sysroot:
        return None
    exe = Path(sysroot) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    try:
        # Windows PowerShell is run without profiles or elevation, never via shell=True.
        p = subprocess.run([str(exe), "-NoLogo", "-NoProfile", "-NonInteractive",
                            "-Command", script], stdin=subprocess.DEVNULL,
                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                           timeout=timeout, creationflags=subprocess.CREATE_NO_WINDOW,
                           check=False)
        if p.returncode or not 1 <= len(p.stdout) <= 524288:
            return None
        return json.loads(p.stdout.decode("utf-8-sig"))
    except (OSError, ValueError, UnicodeError, subprocess.TimeoutExpired):
        return None


class _Memory(C.Structure):
    _fields_ = [("length", C.c_uint32), ("load", C.c_uint32)] + [
        (x, C.c_uint64) for x in ("total", "avail", "page", "free_page", "virt", "free_virt", "ext")]


def _memory():
    if os.name != "nt":
        return None, None
    try:
        fn = C.WinDLL("kernel32", winmode=0x800).GlobalMemoryStatusEx
        fn.argtypes, fn.restype = [C.POINTER(_Memory)], C.c_int
        m = _Memory()
        m.length = C.sizeof(m)
        if fn(C.byref(m)) and 0 <= m.avail <= m.total and m.total:
            return (m.total - m.avail) / GIB, m.total / GIB
    except (AttributeError, OSError):
        pass
    return None, None


def _times():
    if os.name != "nt":
        return None
    try:
        f = C.WinDLL("kernel32", winmode=0x800).GetSystemTimes
        f.argtypes, f.restype = [C.POINTER(C.c_uint64)] * 3, C.c_int
        idle, kernel, user = C.c_uint64(), C.c_uint64(), C.c_uint64()
        if f(C.byref(idle), C.byref(kernel), C.byref(user)):
            return idle.value, kernel.value, user.value
    except (OSError, AttributeError):
        pass
    return None


def _usage(old, new):
    # GetSystemTimes includes idle in kernel time; difference two monotonic samples.
    if not old or not new:
        return None
    i, k, u = (b-a for a, b in zip(old, new))
    total = k + u
    return 100.0 * (total-i) / total if min(i, k, u) >= 0 and total and i <= total else None


class _Desc(C.Structure):
    _fields_ = [("name", C.c_wchar * 128), ("vendor", C.c_uint32),
                ("device", C.c_uint32), ("subsystem", C.c_uint32), ("revision", C.c_uint32),
                ("dedicated", C.c_size_t), ("system", C.c_size_t), ("shared", C.c_size_t),
                ("luid_low", C.c_uint32), ("luid_high", C.c_int32), ("flags", C.c_uint32)]


def _vcall(pointer, slot, result, *args):
    vtable = C.cast(pointer, C.POINTER(C.POINTER(C.c_void_p))).contents
    return C.WINFUNCTYPE(result, C.c_void_p, *args)(vtable[slot])


def _adapters():
    """Enumerate adapter-local *dedicated* versus shared bytes; no WMI uint32 VRAM overflow."""
    if os.name != "nt":
        return []
    out, fac = [], C.c_void_p()
    try:
        fn = C.WinDLL("dxgi", winmode=0x800).CreateDXGIFactory1
        fn.argtypes, fn.restype = [C.c_void_p, C.POINTER(C.c_void_p)], C.c_int32
        iid = C.create_string_buffer(uuid.UUID("770aae78-f26f-4dba-a829-253c83d1b387").bytes_le)
        if fn(iid, C.byref(fac)) < 0 or not fac.value:
            return []
        for i in range(32):
            ad = C.c_void_p()
            if _vcall(fac, 12, C.c_int32, C.c_uint32, C.POINTER(C.c_void_p))(fac,i,C.byref(ad)) < 0 or not ad.value:
                break
            try:
                d = _Desc()
                if _vcall(ad,10,C.c_int32,C.POINTER(_Desc))(ad,C.byref(d)) >= 0 and not (d.flags & 2):
                    out.append((d.name, int(d.dedicated), int(d.shared)))
            finally:
                _vcall(ad,2,C.c_uint32)(ad)
    except (AttributeError, OSError, ValueError):
        pass
    finally:
        if fac.value:
            _vcall(fac,2,C.c_uint32)(fac)
    return out


def _clean(x):
    return " ".join(str(x).split())[:160] if x is not None and x != "" else NA


def _pos(x):
    try:
        n = float(x)
        return n if 0 < n < 1e18 else None
    except (ValueError, TypeError):
        return None


def _inventory(data, adapters, ram_total):
    rows = []
    data = data if isinstance(data, dict) else {}
    def records(key):
        a=data.get(key, [])
        return [v for v in a if isinstance(v, dict)] if isinstance(a,list) else []
    for c in records("cpu"):
        rows += [("CPU","Processor",_clean(c.get("Name"))),("CPU","Cores / threads",f"{_clean(c.get('NumberOfCores'))} / {_clean(c.get('NumberOfLogicalProcessors'))}")]
        for k, label, unit in [("MaxClockSpeed","Maximum clock (WMI)","MHz"),("L2CacheSize","L2 cache","KiB"),("L3CacheSize","L3 cache","KiB")]:
            if _pos(c.get(k)): rows.append(("CPU",label,f"{c[k]} {unit}"))
    for v in records("gpu"):
        name = _clean(v.get("Name"))
        rows.append(("GPU",name,Message("Driver: {version}", version=_clean(v.get("DriverVersion")))))
        w,h,hz=(_pos(v.get(k)) for k in ("CurrentHorizontalResolution","CurrentVerticalResolution","CurrentRefreshRate"))
        if w and h:
            rows.append(("Display",Message("Adapter mode: {name}", name=name),f"{w:g} × {h:g}"+(f" · {hz:g} Hz" if hz and hz>1 else "")))
    for name,ded,shared in adapters:
        rows.append(("GPU",name,Message("Dedicated: {dedicated} GiB · Shared: {shared} GiB", dedicated=f"{ded/GIB:.2f}", shared=f"{shared/GIB:.2f}")))
    if ram_total: rows.append(("RAM","Total available to Windows",f"{ram_total:.2f} GiB"))
    for i, ram in enumerate(records("ram"),1):
        cap, speed = _pos(ram.get("Capacity")), _pos(ram.get("ConfiguredClockSpeed"))
        if cap: rows.append(("RAM",Message("Module {number}", number=i),f"{cap/GIB:.2f} GiB"+(f" · SMBIOS: {speed:g} MHz" if speed else "")))
    bus={3:"ATA",7:"USB",8:"RAID",10:"SAS",11:"SATA",14:"Virtual",16:"Storage Spaces",17:"NVMe"}
    media={3:"HDD",4:"SSD",5:"SCM"}
    for disk in records("disk"):
        size=_pos(disk.get("Size"))
        try: d=Message("{media} · {bus}",media=Message(media.get(int(disk.get("MediaType") or 0),"Unknown media")),bus=Message(bus.get(int(disk.get("BusType") or 0),"Unknown bus")))
        except (ValueError,TypeError): d=NA
        rows.append(("Storage",_clean(disk.get("FriendlyName")),Message("{kind} · {size} GiB",kind=d,size=f"{size/GIB:.1f}") if size else d))
    rows.append(("RAM","Timings and memory channels","Unavailable. Module count does not prove dual-channel operation."))
    return rows


def inspect_system() -> list[tuple[str,str,str]]:
    if os.name != "nt":
        return [("System","Inventory","Windows only. No hardware details were collected on this computer.")]
    data = _query(_QUERY, 12)
    rows = _inventory(data, _adapters(), _memory()[1])
    if not data:
        rows.insert(0,("System","CIM/WMI","Data unavailable: the provider is missing, access was denied, or the query timed out."))
    return rows


def _sensors(values):
    out={}
    if not isinstance(values,list): return out
    # Use one clearly labelled value only. Never aggregate different GPUs into one temperature.
    candidates={}
    for s in values[:192]:
        if not isinstance(s,dict): continue
        name, ident, typ = str(s.get("Name","")).casefold(),str(s.get("Identifier","")).casefold(),s.get("SensorType")
        try: value=float(s.get("Value"))
        except (ValueError,TypeError): continue
        key=None
        if typ=="Temperature" and -30 <= value <= 160:
            if name in {"cpu package", "core (tctl/tdie)"} and "cpu" in ident: key="cpu_temp_c"
            if name=="gpu core" and "gpu" in ident: key="gpu_temp_c"
        if typ=="Load" and 0 <= value <= 100 and name=="gpu core" and "gpu" in ident: key="gpu_percent"
        if typ=="SmallData" and 0 <= value < 2**24 and name=="gpu memory used" and "gpu" in ident: key="vram_used_gib"; value/=1024
        if key: candidates.setdefault(key,[]).append(value)
    return {k:v[0] for k,v in candidates.items() if len(v)==1}


class HardwareSampler:
    """Cheap GetSystemTimes + GlobalMemoryStatusEx per poll; optional existing sensor provider.

    WMI sensor reads run off-thread at most every 12 s (1 minute after unavailability).
    No software, drivers or services are installed or started by FramePreset.
    """
    def __init__(self):
        self._prev=None
        self._lock=threading.Lock()
        self._cache={}
        self._stamp=0.0
        self._next=0.0
        self._running=False

    def _refresh(self):
        try:
            values = _sensors(_query(_SENSOR_QUERY,5))
        except Exception:
            values={}
        with self._lock:
            self._cache, self._stamp = values,time.monotonic()
            self._next=self._stamp+(12 if values else 60)
            self._running=False

    def sample(self) -> dict:
        cur=_times()
        used,total=_memory()
        with self._lock:
            cpu=_usage(self._prev,cur)
            self._prev=cur
            now=time.monotonic()
            sensor=dict(self._cache) if now-self._stamp < 30 else {}
            if os.name=="nt" and now>=self._next and not self._running:
                self._running=True
                threading.Thread(target=self._refresh,daemon=True).start()
        return dict(cpu_percent=cpu,ram_used_gib=used,ram_total_gib=total,**sensor)


def pressure_hints(samples) -> list[str]:
    """Qualitative system-wide saturation hints, never a game-specific diagnosis.

    Input: chronological (monotonic_seconds, HardwareSampler.sample()) pairs.
    Values are interval weighted; require >=10 seconds of coverage without long gaps.
    Cached or missing GPU/VRAM data never implies headroom. Sample in a known run.
    """
    import math
    pairs=list(samples)[-240:]
    totals={k:0.0 for k in ("CPU","RAM","GPU")}
    saturated=dict(totals)
    for (a,row),(b,_) in zip(pairs,pairs[1:]):
        if not isinstance(row,dict): continue
        try: dt=float(b)-float(a)
        except (ValueError,TypeError): continue
        if not math.isfinite(dt) or not 0<dt<=3: continue
        try:
            used=float(row.get("ram_used_gib")); total=float(row.get("ram_total_gib"))
            mem=100*used/total if total>0 and 0<=used<=total else None
        except (TypeError,ValueError): mem=None
        for key,value,threshold in (("RAM",mem,90),("CPU",row.get("cpu_percent"),90),
                                    ("GPU",row.get("gpu_percent"),95)):
            if not isinstance(value,(int,float)) or not math.isfinite(value) or not 0<=value<=100: continue
            totals[key]+=dt
            if value>=threshold: saturated[key]+=dt
    notes={"RAM":"RAM usage reached at least 90%. Check paging before lowering graphics quality.",
           "CPU":"Overall CPU usage reached at least 90%. This does not identify a game-thread bottleneck.",
           "GPU":"The GPU sensor reported at least 95% load. Compare frame times at a lower render scale."}
    return [Message("{hint} {duration}",hint=Message(notes[k]),duration=Message("{measured} of {total} seconds measured.", measured=f"{saturated[k]:.0f}", total=f"{totals[k]:.0f}"))
            for k in ("RAM","GPU","CPU") if totals[k]>=10 and saturated[k]>=0.8*totals[k]]
