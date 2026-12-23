"""FramePreset's original, external HUD. No game injection or process-memory access."""
from __future__ import annotations

import ctypes
from ctypes import wintypes
from dataclasses import dataclass
import math
import os
import queue
import threading
import time
import tkinter as tk
import tkinter.font as tkfont

from .i18n import Message, Translator

GWL_STYLE = -16
GWL_EXSTYLE = -20
WS_CHILD = 0x40000000
WS_EX_TOPMOST = 0x00000008
WS_EX_TRANSPARENT = 0x00000020
WS_EX_TOOLWINDOW = 0x00000080
WS_EX_APPWINDOW = 0x00040000
WS_EX_LAYERED = 0x00080000
WS_EX_NOACTIVATE = 0x08000000
_REQUIRED_STYLE = WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE
SWP_NOSIZE = 0x0001
SWP_NOMOVE = 0x0002
SWP_NOACTIVATE = 0x0010
SWP_FRAMECHANGED = 0x0020
HWND_TOPMOST = -1

_BG, _PANEL, _LINE = "#0B0D12", "#10141C", "#202935"
_INK, _DIM, _MUTED = "#F4F4F6", "#9FAFBE", "#8393A4"
_OK, _WAIT, _ERR, _IDLE = "#00E676", "#FFBF66", "#FF8088", "#9FAFBE"
_DASH = "—"


def _desired_style(prev):
    return (prev | _REQUIRED_STYLE) & ~WS_EX_APPWINDOW


class _MonitorInfo(ctypes.Structure):
    _fields_ = [("cbSize", wintypes.DWORD), ("rcMonitor", wintypes.RECT),
                ("rcWork", wintypes.RECT), ("dwFlags", wintypes.DWORD)]


class _WindowsHud:
    """Win32 adapter limited to operations on our own window and read-only geometry."""
    def __init__(self):
        u = ctypes.WinDLL("user32", use_last_error=True)
        ptr = ctypes.c_ssize_t
        suffix = "LongPtrW" if ctypes.sizeof(ctypes.c_void_p) == 8 else "LongW"
        hwnd, point, uint = wintypes.HWND, wintypes.POINT, wintypes.UINT
        def bind(name, args, rest):
            fn = getattr(u, name)
            fn.argtypes, fn.restype = args, rest
            return fn
        self.get_style = bind("GetWindow" + suffix, [hwnd, ctypes.c_int], ptr)
        self.set_style = bind("SetWindow" + suffix, [hwnd, ctypes.c_int, ptr], ptr)
        self.get_ancestor = bind("GetAncestor", [hwnd, uint], hwnd)
        self.set_pos = bind("SetWindowPos", [hwnd, hwnd, ctypes.c_int, ctypes.c_int,
                              ctypes.c_int, ctypes.c_int, uint], wintypes.BOOL)
        self.monitor_from_point = bind("MonitorFromPoint", [point, wintypes.DWORD], wintypes.HANDLE)
        self.monitor_from_window = bind("MonitorFromWindow", [hwnd, wintypes.DWORD], wintypes.HANDLE)
        self.monitor_info = bind("GetMonitorInfoW", [wintypes.HANDLE, ctypes.POINTER(_MonitorInfo)], wintypes.BOOL)
        self.foreground = bind("GetForegroundWindow", [], hwnd)

    def decoration(self, widget, require_outer=True):
        raw = widget.winfo_id()
        hwnd = self.get_ancestor(raw, 2) or raw   # GA_ROOT, never follow owner chains
        main = widget.master.winfo_id()
        main = self.get_ancestor(main, 2) or main
        # When Tk has not created the HUD wrapper, GA_ROOT must not let us
        # rewrite the application window's style by mistake.
        if hwnd == main or self.get_style(hwnd, GWL_STYLE) & WS_CHILD:
            if not require_outer:
                return None  # Tk may not have made its native wrapper yet.
            raise OSError("Windows did not apply the click-through style.")
        return hwnd

    def position(self, hwnd, rect=None, *, style_changed=False):
        x, y, w, h = rect if rect else (0, 0, 0, 0)
        flags = SWP_NOACTIVATE | (0 if rect else SWP_NOMOVE | SWP_NOSIZE)
        if style_changed:
            flags |= SWP_FRAMECHANGED
        if not self.set_pos(hwnd, HWND_TOPMOST, x, y, w, h, flags):
            raise ctypes.WinError(ctypes.get_last_error())

    def configure(self, hwnd, rect=None):
        previous = self.get_style(hwnd, GWL_EXSTYLE)
        desired = _desired_style(previous)
        if desired != previous:
            ctypes.set_last_error(0)
            if not self.set_style(hwnd, GWL_EXSTYLE, desired) and ctypes.get_last_error():
                raise ctypes.WinError(ctypes.get_last_error())
        self.position(hwnd, rect, style_changed=desired != previous)
        actual = self.get_style(hwnd, GWL_EXSTYLE)
        if actual & (_REQUIRED_STYLE | WS_EX_TOPMOST) != (_REQUIRED_STYLE | WS_EX_TOPMOST) or actual & WS_EX_APPWINDOW:
            raise OSError("Windows did not apply the click-through style.")

    def work_area(self, window=None):
        # A gone/stale target must not force a jump to the primary monitor.
        handle = (self.monitor_from_window(window, 0) if window else
                  self.monitor_from_point(wintypes.POINT(0, 0), 1))
        info = _MonitorInfo()
        info.cbSize = ctypes.sizeof(info)
        if not handle or not self.monitor_info(handle, ctypes.byref(info)):
            return None
        r = info.rcWork
        return (r.left, r.top, r.right, r.bottom)


class Hotkeys:
    """Only RegisterHotKey; no key logging. Dedicated queue avoids the Tk message pump."""
    def __init__(self,combo):
        self.events=queue.Queue()
        self.done=threading.Event()
        if os.name!="nt":
            return
        self.thread=threading.Thread(target=self._worker,args=(combo,),daemon=True)
        self.thread.start()
    def _worker(self,combo):
        try:
            u=ctypes.WinDLL("user32",use_last_error=True)
            reg=u.RegisterHotKey
            reg.argtypes=(wintypes.HWND,ctypes.c_int,wintypes.UINT,wintypes.UINT)
            reg.restype=wintypes.BOOL
            unreg=u.UnregisterHotKey
            unreg.argtypes=(wintypes.HWND,ctypes.c_int)
            peek=u.PeekMessageW
            peek.argtypes=(ctypes.POINTER(wintypes.MSG),wintypes.HWND,wintypes.UINT,wintypes.UINT,wintypes.UINT)
            peek.restype=wintypes.BOOL
            mods,vk=(1,ord("R")) if combo=="Alt+R" else (0,0x79)
            registered=[]
            try:
                for ident,m,k,name in [(1,mods,vk,combo),(2,5,ord("R"),"Alt+Shift+R")]:
                    if reg(None,ident,m|0x4000,k):
                        registered.append(ident)
                    else:
                        self.events.put(("warning",Message("Shortcut unavailable: {shortcut}", shortcut=name)))
                msg=wintypes.MSG()
                while not self.done.wait(.055):
                    while peek(ctypes.byref(msg),None,0x0312,0x0312,1):
                        self.events.put(("toggle" if msg.wParam==1 else "reset",""))
            finally:
                for ident in registered:
                    unreg(None,ident)
        except (OSError,ValueError) as e:
            self.events.put(("warning",Message("Global shortcuts disabled: {detail}", detail=str(e))))
    def close(self):
        self.done.set()
        if hasattr(self,"thread"):
            self.thread.join(.35)

@dataclass(frozen=True)
class _Signal:
    label: str
    color: str
    live: bool = False


def _signal(snap, recording_view=False, paused=False):
    if recording_view or snap.status == "offline":
        return _Signal("CSV view · no live FPS", _IDLE)
    if paused or snap.status == "paused":
        return _Signal("Display paused", _WAIT)
    if snap.detail in ("System metrics only. PresentMon was not found.",
                       "Live ETW capture is only available on Windows."):
        return _Signal("System metrics only", _IDLE)
    if snap.detail in ("Waiting for a foreground app.", "Switching foreground app."):
        return _Signal(snap.detail, _WAIT)
    if snap.status == "live" and _valid(snap.fps):
        return _Signal("LIVE ETW", _OK, True)
    if snap.status == "waiting":
        return _Signal("Waiting for frames", _WAIT)
    if snap.status == "stale":
        return _Signal("No recent frames", _WAIT)
    if snap.status == "stopped":
        return _Signal("Capture stopped.", _IDLE)
    if snap.status == "idle":
        return _Signal("No frame samples", _IDLE)
    return _Signal("FPS unavailable", _ERR)


def _valid(value):
    return type(value) in (float, int) and math.isfinite(value) and value > 0


def _stat(value, spec, suffix="", *, zero=True):
    if not (_valid(value) or zero and type(value) in (float, int) and value == 0):
        return _DASH
    return format(value, spec) + suffix


def _panel_size(mode, font_size, dpi_scale):
    width, height = {"fps": (186, 72), "line": (318, 106), "graph": (408, 222)}[mode]
    font_scale = min(1.70, max(.84, font_size / 15))
    scale = dpi_scale * font_scale
    return round(width * scale), round(height * scale)


def _panel_rect(work, size, corner, margin):
    l, t, r, b = work
    width, height = max(1, r-l), max(1, b-t)
    # Preserve the selected edge and fit even when the work area is unexpectedly tiny.
    w, h = min(size[0], width), min(size[1], height)
    pad_x, pad_y = min(margin, (width-w)//2), min(margin, (height-h)//2)
    x = l+pad_x if corner.endswith("left") else r-w-pad_x
    y = t+pad_y if corner.startswith("top") else b-h-pad_y
    return x, y, w, h


def _chart_series(raw):
    """Keep exact recent samples, never smooth away spikes; choose an honest Y-axis."""
    samples = tuple(x for x in raw[-96:] if _valid(x))
    maximum = max(samples, default=0)
    if maximum <= 16.7:
        top = 16.7
    elif maximum <= 33.3:
        top = 33.3
    elif maximum <= 50:
        top = 50.
    else:
        step = 10 ** math.floor(math.log10(maximum))
        top = math.ceil(maximum / step * 2) * step / 2
    return samples, top


class Overlay:
    def __init__(self, root, settings, *, qa_preview=False):
        self.root, self.settings, self.qa_preview = root, settings, qa_preview
        self.tr = Translator("en-US")
        self.window = self.canvas = self._api = self._hwnd = None
        self._signature = None
        self._target_work_area = None
        self._font_cache = {}

    def close(self):
        if self.window:
            self.window.destroy()
        self.window = self.canvas = self._api = self._hwnd = None
        self._signature = None
        self._target_work_area = None
        self._font_cache.clear()

    def _dpi(self):
        # Tk's pixels and fonts share a coordinate space. Do not mix monitor-native
        # DPI with DPI-virtualized window coordinates or alter global app DPI.
        try:
            return min(3., max(.75, self.root.winfo_fpixels("1i") / 96.))
        except (tk.TclError, AttributeError):
            return 1.

    def _geometry(self):
        s = self.settings
        dpi = self._dpi()
        work = self._target_work_area or (self._api.work_area() if self._api else None)
        work = work or (0, 0, self.root.winfo_screenwidth(), self.root.winfo_screenheight())
        return _panel_rect(work, _panel_size(s["mode"], s["size"], dpi), s["corner"], round(s["margin"] * dpi))

    def open(self):
        if self.window:
            return
        if os.name != "nt" and not self.qa_preview:
            raise RuntimeError("The external overlay is available on Windows 10 and 11.")
        win = tk.Toplevel(self.root, takefocus=False)
        self.window = win
        try:
            win.withdraw()
            win.overrideredirect(True)
            win.configure(bg=_BG)
            win.wm_attributes("-alpha", 0.)
            self.canvas = tk.Canvas(win, bg=_BG, highlightthickness=0, bd=0, takefocus=False)
            self.canvas.pack(fill="both", expand=True)
            if os.name == "nt":
                # Ensure Tk's first mapped window is the application, not this HUD.
                if not self.root.winfo_viewable():
                    raise OSError("Windows did not apply the click-through style.")
                self._api = _WindowsHud()
            x, y, w, h = self._geometry()
            win.geometry(f"{w}x{h}+{max(0,x)}+{max(0,y)}")
            win.update_idletasks()
            if self._api:
                early = self._api.decoration(win, require_outer=False)
                if early:
                    self._api.configure(early, (x, y, w, h))
                # On Tk/Win32, use normal WM state rather than deiconify, which
                # explicitly restacks and may focus decorated windows.
                win.state("normal")
                win.update_idletasks()
                self._hwnd = self._api.decoration(win)
                self._api.configure(self._hwnd, (x, y, w, h))
                if self._api.foreground() == self._hwnd:
                    raise OSError("Windows did not apply the click-through style.")
            else:
                win.wm_attributes("-topmost", True)
                win.deiconify()
                win.update_idletasks()
            self.reposition()
        except Exception:
            self.close()
            raise

    def follow_window(self, window):
        """Keep the last app monitor while own windows or the shell have focus."""
        if not (window and self.window and self._api):
            return
        work = self._api.work_area(window)
        if work and work != self._target_work_area:
            self._target_work_area = work
            self.reposition()

    def reposition(self):
        if not self.window:
            return
        x, y, w, h = self._geometry()
        self.window.wm_attributes("-alpha", self.settings["opacity"] / 100)
        if self._api and self._hwnd:
            self._api.configure(self._hwnd, (x, y, w, h))
        else:
            self.window.geometry(f"{w}x{h}+{max(0,x)}+{max(0,y)}")
        self._signature = None

    def draw(self, snap, hardware, *, recording_view=False, paused=False):
        c = self.canvas
        if not c:
            return
        mode = self.settings["mode"]
        accent = self.settings["accent"]
        signal = _signal(snap, recording_view, paused)
        live = signal.live
        w, h = c.winfo_width(), c.winfo_height()
        if w < 32 or h < 32:
            return  # Tk has not applied the window geometry yet.
        values = (snap.fps, snap.avg_fps, snap.low_1, snap.low_01, snap.frame_ms) if live else (None,)*5
        samples, top = _chart_series(snap.history_ms) if live else ((), 16.7)
        hw = ("cpu_percent", "gpu_percent", "ram_used_gib", "vram_used_gib", "cpu_temp_c", "gpu_temp_c")
        stats = tuple(hardware.get(k) for k in hw) if mode != "fps" else (
            (hardware.get("cpu_percent"),) if not live else ())
        clock = time.strftime("%H:%M:%S") if mode == "graph" else ""
        signature = (w, h, mode, accent, self.tr.tag, signal, values, samples, stats, clock)
        if signature == self._signature:
            return
        self._signature = signature
        c.delete("all")
        bw, bh = {"fps": (186, 72), "line": (318, 106), "graph": (408, 222)}[mode]
        k = min(w/bw, h/bh)
        def rect(x0, y0, x1, y1, color):
            c.create_rectangle(x0*k, y0*k, x1*k, y1*k, fill=color, outline="")
        def text(x, y, value, px, fill=_INK, bold=False, span=None, anchor="nw", mono=False):
            size = max(7, round(px*k))
            family = "Consolas" if mono and os.name == "nt" else "Segoe UI" if os.name == "nt" else "DejaVu Sans Mono" if mono else "DejaVu Sans"
            key = (family, size, bold)
            if key not in self._font_cache:
                if len(self._font_cache) >= 48:
                    self._font_cache.clear()
                self._font_cache[key] = tkfont.Font(self.window, family=family, size=-size,
                                                    weight="bold" if bold else "normal")
            font = self._font_cache[key]
            if span is not None and font.measure(value) > span*k:
                if font.measure("…") > span*k:
                    return
                while value and font.measure(value+"…") > span*k:
                    value = value[:-1]
                value += "…"
            c.create_text(x*k, y*k, text=value, fill=fill, font=font, anchor=anchor)

        rect(0, 0, bw, bh, _BG)
        rect(0, 0, bw, 1, _LINE)
        rect(0, 1, 3, bh, signal.color)
        rect(3, bh-1, bw, bh, _LINE)
        rect(bw-1, 1, bw, bh, _LINE)
        text(13, 8, self.tr("Present FPS"), 10, _DIM, True, 82)
        c.create_oval((bw-14)*k, 12*k, (bw-9)*k, 17*k, fill=signal.color, outline="")
        if mode == "fps" and not live:
            cpu = stats[0]
            text(13, 27, f"CPU {_stat(cpu,'.0f','%')}", 18, _DIM, True, bw-26, mono=True)
        else:
            text(13, 24, _stat(values[0], ".0f", zero=False), 34, accent if live else _DIM, True, 100, mono=True)
        if mode == "fps":
            text(13, 55, self.tr(signal.label), 10, signal.color, True, bw-26)
            return
        # The right cell gives status and frame time room even in long translations.
        text(bw-13, 10, self.tr(signal.label), 10, signal.color, True, bw-112, "ne")
        frame_ms = _stat(values[4], ".1f", " ms", zero=False)
        text(bw-13, 31, frame_ms, 21, _INK, True, bw-115, "ne", mono=True)
        text(13, 61, self.tr("Avg {average}   1% {low}   0.1% {very_low}",
                             average=_stat(values[1], ".0f", zero=False),
                             low=_stat(values[2], ".0f", zero=False),
                             very_low=_stat(values[3], ".0f", zero=False)), 12, _INK, False, bw-26)
        rect(13, 82, bw-13, 83, _LINE)
        cpu, gpu, ram, vram, cpu_c, gpu_c = stats
        text(13, 88, f"CPU {_stat(cpu,'.0f','%')}   GPU {_stat(gpu,'.0f','%')}   RAM {_stat(ram,'.1f',' GiB')}", 10, _DIM, False, bw-26, mono=True)
        if mode == "line":
            return
        text(13, 105, f"CPU {_stat(cpu_c,'.0f',' °C')}   GPU {_stat(gpu_c,'.0f',' °C')}   VRAM {_stat(vram,'.1f',' GiB')}", 10, _MUTED, False, bw-26, mono=True)
        rect(12, 125, bw-12, 207, _PANEL)
        text(20, 130, self.tr("Frame time") + " (ms)", 10, _DIM, True, 155)
        text(bw-21, 130, clock, 10, _MUTED, False, 70, "ne", mono=True)
        gx, gy, gr, gb = 20, 151, bw-57, 199
        if len(samples) > 1:
            for level in sorted({0., top} | {v for v in (16.7, 33.3) if v <= top}):
                y = gb-(gb-gy)*level/top
                c.create_line(gx*k, y*k, gr*k, y*k, fill=_LINE, width=max(1, round(k)))
                text(bw-18, y-5, f"{level:g}", 8, _MUTED, False, 37, "ne", mono=True)
            points = []
            for i, v in enumerate(samples):
                x = gx + i*(gr-gx)/(len(samples)-1)
                y = gb-(gb-gy)*v/top
                points.extend((x*k, y*k))
            c.create_line(*points, fill=accent, width=max(1, round(2*k)), tags=("frame-trace",))
        else:
            text(20, 164, self.tr("No frame samples"), 11, _MUTED, False, bw-40)
