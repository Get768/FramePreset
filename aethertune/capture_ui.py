"""Telemetry, recorded trace analysis and adjustable external OSD."""
from __future__ import annotations
import tkinter as tk
from tkinter import filedialog, messagebox
from pathlib import Path
from .theme import *
from .overlay import Hotkeys
from .telemetry import analyze_csv
from .graphs import draw as draw_signal

CORNERS={"Top left":"top-left","Top right":"top-right","Bottom left":"bottom-left","Bottom right":"bottom-right"}
MODES={"FPS only":"fps","Compact":"line","Full HUD":"graph"}
ACCENTS={"Cyan":"#00F0FF","Emerald":"#00E676","Amber":"#FFB300","White":"#F4F4F6"}
def _inverse(m,val):
    return next((k for k,v in m.items() if v==val),next(iter(m)))

class CapturePages:
    def page_osd(self):
        p=self.section("FRAME / SIGNAL","Frame time","For live data, choose an official PresentMon Console x64 executable and enter the game's PID. Dashes mean no readings, not desktop FPS.")
        self.page_widgets["capture_status"]=readable(p,"")
        self.page_widgets["capture_status"].pack(anchor="w",pady=(5,2))
        self.page_widgets["capture_metrics"]=readable(p,"")
        self.page_widgets["capture_metrics"].configure(font=(FONT,13,"bold"),fg=TEXT)
        self.page_widgets["capture_metrics"].pack(anchor="w",pady=(3,2))
        self.page_widgets["capture_sub"]=readable(p,"")
        self.page_widgets["capture_sub"].pack(anchor="w",pady=(2,6))
        graph=tk.Canvas(p,height=106,bg=RAISED,highlightthickness=0,bd=0)
        graph.pack(fill="x")
        self.page_widgets["capture_graph"]=graph
        graph.bind("<Configure>",lambda _:self.update_capture(),add="+")
        r=frame(p)
        r.pack(fill="x",pady=(9,1))
        label(r,self.tr("Game PID"),fg=DIM).pack(side="left",padx=(0,7))
        tk.Entry(r,textvariable=self.trace_pid,width=10,bg=RAISED,fg=TEXT,insertbackground=TEXT,relief="flat",font=(MONO,11)).pack(side="left",ipady=6,padx=(0,8))
        button(r,self.tr("Choose PresentMon…"),self.choose_pm).pack(side="left")
        if self.trace_exe.get():
            readable(p,Path(self.trace_exe.get()).name).pack(anchor="w")
        self.actions(p,[("Start capture",self.start_capture,True),("Stop",self.stop_capture,False),("Reset stats",self.reset_capture,False)])
        self.actions(p,[("Import CSV",self.read_trace,False),("Back to live",self.return_to_live,False)])
        self.actions(p,[("Resume display" if self.display_paused else "Pause display",self.toggle_display_pause,False)])
        readable(p,self.tr("Pausing clears the live display but leaves capture running.")).pack(anchor="w",pady=(1,3))
        readable(p,self.tr("Find the PID under Task Manager → Details. Importing a CSV starts no process. Render latency is not total system latency.")).pack(anchor="w",pady=6)
        p=self.section("HUD / APPEARANCE","Overlay appearance","For windowed and borderless games on the primary display. Exclusive fullscreen and game restrictions may hide an external overlay.")
        cur=self.prefs.values
        variables={}
        row=frame(p)
        row.pack(fill="x",pady=5)
        for k,title_,mp,size in [("corner","Corner",CORNERS,18),("mode","Layout",MODES,14),("accent","Accent",ACCENTS,11),("hotkey","Shortcut",{"Alt+R":"Alt+R","F10":"F10"},9)]:
            col=frame(row)
            col.pack(side="left",padx=(0,10))
            label(col,self.tr(title_),size=9,fg=DIM).pack(anchor="w")
            choices=tuple(mp)
            cb=select(col,tk.StringVar(),[self.tr(key) for key in choices],size)
            cb.current(choices.index(_inverse(mp,cur[k])))
            variables[k]=(cb,tuple(mp.values()))
            cb.pack(anchor="w",pady=3)
        sliders={}
        row=frame(p)
        row.pack(fill="x")
        for k,ttl,lo,hi in [("size","Font size",10,28),("opacity","Opacity, %",25,100),("margin","Margin, px",0,160)]:
            col=frame(row)
            col.pack(side="left",padx=(0,18))
            label(col,self.tr(ttl),size=9,fg=DIM).pack(anchor="w")
            v=tk.IntVar(value=cur[k])
            sliders[k]=v
            tk.Scale(col,variable=v,from_=lo,to=hi,resolution=1,length=132,orient="horizontal",bg=PANEL,fg=CYAN,troughcolor=LINE,highlightthickness=0).pack()
        def apply():
            current=self.hotkeys is not None
            try:
                for k,(cb,values) in variables.items():
                    index=cb.current()
                    if index>=0:
                        self.prefs.values[k]=values[index]
                for k,v in sliders.items():
                    self.prefs.values[k]=v.get()
                self.prefs.save()
                self.overlay.settings=self.prefs.values
                self.overlay.reposition()
                if current:
                    self.set_hotkeys(True)
                self.notice("Overlay preferences saved.")
            except (OSError,ValueError) as e:
                self.error(e)
        self.actions(p,[("Save preferences",apply,False),("Show / hide overlay",self.toggle_overlay,True)])
        self.actions(p,[("Disable global shortcuts" if self.hotkeys else "Enable global shortcuts",lambda:self.set_hotkeys(not bool(self.hotkeys)),False)])
        readable(p,self.tr("Toggle the overlay with the selected shortcut. Alt+Shift+R resets statistics. Other keystrokes are not monitored.")).pack(anchor="w",pady=4)
        self.update_capture()
    def choose_pm(self):
        path=filedialog.askopenfilename(parent=self.root,title=self.tr("Official PresentMon Console x64 2.3.1 or 2.6.1"),filetypes=[("Windows EXE","*.exe")])
        if path:
            self.trace_exe.set(path)
            self.rerender("osd")
    def start_capture(self):
        if "capture" in self.jobs or "capture-stop" in self.jobs:
            return self.notice("A capture operation is already in progress.")
        exe=self.trace_exe.get().strip()
        if not exe:
            return self.error("Choose official PresentMon Console x64 2.3.1 or 2.6.1. FramePreset does not launch arbitrary executables.")
        try:
            pid=int(self.trace_pid.get())
            assert 0<pid<=0xffffffff
        except (ValueError,AssertionError):
            return self.error("Enter the running game's PID from Task Manager.")
        if not messagebox.askyesno(self.tr("Run PresentMon?"),self.tr("Start a local capture for PID {pid}? The executable digest is checked first. FramePreset will not request elevation.",pid=pid),parent=self.root):
            return
        self.offline=None
        self.capture_stop_requested.clear()
        def start_if_open():
            with self.capture_gate:
                if not self.closing and not self.capture_stop_requested.is_set():
                    self.capture.start(exe,pid,confirmed=True)
        self.job("capture",start_if_open,lambda _:self.notice("Frame capture requested."))
    def stop_capture(self):
        self.capture_stop_requested.set()
        def stop():
            with self.capture_gate:
                self.capture.stop()
        self.job("capture-stop",stop,lambda _:self.notice("Capture stopped."))
    def reset_capture(self):
        self.capture.reset()
        self.notice("Live statistics reset. The original CSV was not changed.")
    def return_to_live(self):
        self.offline=None
        self.rerender("osd")
    def read_trace(self):
        p=filedialog.askopenfilename(parent=self.root,title=self.tr("Choose a PresentMon CSV (v1 metrics)"),filetypes=[("CSV","*.csv"),(self.tr("All files"),"*")])
        if not p:
            return
        try:
            pid=int(self.trace_pid.get()) if self.trace_pid.get().strip() else None
        except ValueError:
            return self.error("Use a whole-number PID or leave it blank.")
        self.notice("Reading local CSV…")
        def done(s):
            self.offline=s
            self.update_capture()
            self.notice("Recording loaded. The chart shows saved data, not a live capture.")
        self.job("csv",lambda:analyze_csv(Path(p),pid),done)
    def toggle_overlay(self):
        try:
            if self.overlay.window:
                self.overlay.close()
                self.notice("Overlay hidden.")
            else:
                self.overlay.open()
                self.draw_overlay()
                self.notice("Overlay enabled. Start a capture for FPS readings.")
        except (RuntimeError,OSError,tk.TclError) as e:
            self.error(e)
    def set_hotkeys(self,on):
        if self.hotkeys:
            self.hotkeys.close()
            self.hotkeys=None
        if on:
            import os
            if os.name!="nt":
                return self.error("Global shortcuts are available on Windows only.")
            self.hotkeys=Hotkeys(self.prefs.values["hotkey"])
        self.rerender("osd")
    def update_capture(self):
        pw=self.page_widgets
        if not pw.get("capture_status"):
            return
        replay=self.offline is not None
        paused=self.display_paused and not replay
        s=self.offline or self.capture.snapshot()
        visible=s.status in ("live","offline") and not paused
        src=self.tr("CSV RECORDING" if replay else "LIVE ETW")
        detail=self.tr("Display paused") if paused else self.tr(s.detail)
        pw["capture_status"].configure(text=f"{src}  ·  {detail}",
                                       fg=AMBER if replay else GREEN if visible else DIM)
        fmt=lambda v,d=1: "—" if v is None or not visible else f"{v:.{d}f}"
        pw["capture_metrics"].configure(text=self.tr("FPS {fps}   Avg {average}   1% low {low}   0.1% low {very_low}", fps=fmt(s.fps,0), average=fmt(s.avg_fps,0), low=fmt(s.low_1,0), very_low=fmt(s.low_01,0)))
        pw["capture_sub"].configure(text=self.tr("Frame: {frame} ms · Present-to-render complete: {latency} ms · Samples: {count} · PID: {pid}", frame=fmt(s.frame_ms), latency=fmt(s.render_latency_ms), count=s.samples if visible else "—", pid=s.pid or "—"))
        draw_signal(pw["capture_graph"],s.history_ms if visible else (),empty=detail,suffix=" ms",
                    line="#FFC582" if replay else CYAN,fill="#30251C" if replay else "#112C32")
