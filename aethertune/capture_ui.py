"""Telemetry, recorded trace analysis and adjustable external OSD."""
from __future__ import annotations
import tkinter as tk
from tkinter import filedialog
from pathlib import Path
from .theme import *
from .overlay import Hotkeys
from .telemetry import analyze_csv, TelemetryError
from .auto_capture import discover_presentmon
from .graphs import draw as draw_signal

CORNERS={"Top left":"top-left","Top right":"top-right","Bottom left":"bottom-left","Bottom right":"bottom-right"}
MODES={"FPS only":"fps","Compact":"line","Full HUD":"graph"}
ACCENTS={"Cyan":"#00F0FF","Emerald":"#00E676","Amber":"#FFB300","White":"#F4F4F6"}
def _inverse(m,val):
    return next((k for k,v in m.items() if v==val),next(iter(m)))

class CapturePages:
    def page_osd(self):
        p=self.section("FRAME / SIGNAL","Frame time","Start the overlay, then switch to a game or app. FramePreset follows the active window automatically.")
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
        row=self.actions(p,[("Stop overlay" if self.auto_hud_active else "Start overlay",self.toggle_overlay,True),
                            ("Reset stats",self.reset_capture,False)])
        self.page_widgets["overlay_toggle"]=row.winfo_children()[0]
        self.actions(p,[("Resume display" if self.display_paused else "Pause display",self.toggle_display_pause,False)])
        readable(p,self.tr("Without a verified collector or frame data, the overlay shows system metrics only.")).pack(anchor="w",pady=(4,2))
        readable(p,self.tr("Pausing clears the live display but leaves capture running.")).pack(anchor="w",pady=(1,3))
        p=self.section("CSV RECORDING","Import CSV")
        csv_row=frame(p)
        csv_row.pack(fill="x",pady=(9,1))
        label(csv_row,self.tr("CSV process ID (optional)"),fg=DIM).pack(side="left",padx=(0,7))
        tk.Entry(csv_row,textvariable=self.trace_pid,width=10,bg=RAISED,fg=TEXT,insertbackground=TEXT,relief="flat",font=(MONO,11)).pack(side="left",ipady=6,padx=(0,8))
        self.actions(p,[("Import CSV",self.read_trace,False),("Back to live",self.return_to_live,False)])
        p=self.section("HUD / APPEARANCE","Overlay appearance","The HUD follows the foreground window to its monitor. Exclusive fullscreen and game restrictions may hide it.")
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
        self.actions(p,[("Save preferences",apply,True)])
        self.actions(p,[("Disable global shortcuts" if self.hotkeys else "Enable global shortcuts",lambda:self.set_hotkeys(not bool(self.hotkeys)),False)])
        readable(p,self.tr("Toggle the overlay with the selected shortcut. Alt+Shift+R resets statistics. Other keystrokes are not monitored.")).pack(anchor="w",pady=4)
        p=self.section("PresentMon","Optional FPS collector",
                       "FramePreset uses a verified collector if one is included. You can also choose an official console executable.")
        if self.prefs.values["presentmon_path"]:
            readable(p,Path(self.prefs.values["presentmon_path"]).name).pack(anchor="w")
        self.actions(p,[("Choose PresentMon…",self.choose_pm,False),("Use automatic detection",lambda:self.set_provider(""),False)])
        self.update_capture()

    def choose_pm(self):
        path=filedialog.askopenfilename(parent=self.root,title=self.tr("Official PresentMon Console x64 2.3.1 or 2.6.1"),filetypes=[("Windows EXE","*.exe")])
        if not path:
            return

        def verify():
            executable=discover_presentmon(path)
            if executable is None:
                raise TelemetryError("The file does not match the official PresentMon Console x64 2.3.1 or 2.6.1 release. Launch canceled.")
            return str(executable)
        self.job("verify-provider",verify,self.set_provider)

    def set_provider(self, executable):
        previous=self.prefs.values["presentmon_path"]
        self.prefs.values["presentmon_path"]=executable
        try:
            self.prefs.save()
        except OSError as error:
            self.prefs.values["presentmon_path"]=previous
            self.error(error)
            return
        if self.auto_hud_active:
            self.auto_capture.stop(wait=False)
            self._auto_generation+=1
            self._begin_automatic_capture(self._auto_generation)
        self.notice("Preferences saved.")
        self.rerender("osd")

    def _begin_automatic_capture(self, generation, attempts=0):
        if self.closing or not self.auto_hud_active or generation!=self._auto_generation:
            return
        if self.auto_capture.start(self.prefs.values["presentmon_path"] or None):
            return
        # A previous owned session may still be closing; keep the HUD responsive.
        if attempts<48:
            self.root.after(200,lambda:self._begin_automatic_capture(generation,attempts+1))
        else:
            self.notice("Automatic capture could not start.")

    def start_auto_overlay(self):
        if self.auto_hud_active:
            return
        try:
            self.overlay.open()
        except (RuntimeError,OSError,tk.TclError) as error:
            self.error(error)
            return
        self.auto_hud_active=True
        self.display_paused=False
        self.offline=None
        self._auto_generation+=1
        self._begin_automatic_capture(self._auto_generation)
        self.draw_overlay()
        self.notice("Overlay started. Switch to a game or app.")
        self.rerender(self.active)

    def stop_auto_overlay(self):
        self._auto_generation+=1
        self.auto_hud_active=False
        self.overlay.close()
        self.auto_capture.stop(wait=False)
        self.notice("Overlay hidden.")
        self.rerender(self.active)

    def reset_capture(self):
        self.auto_capture.reset()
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
        if self.auto_hud_active:
            self.stop_auto_overlay()
        else:
            self.start_auto_overlay()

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
        s,current=(self.offline,None) if replay else self.auto_capture.view()
        visible=s.status in ("live","offline") and not paused
        src=self.tr("CSV RECORDING" if replay else "Automatic overlay")
        detail=self.tr("Display paused") if paused else self.tr(s.detail)
        if current and (s.pid is None or s.pid==current.pid):
            # A browser tab or other window title may be private. Show only the executable.
            name=Path(current.exe).name if current.exe else ""
            detail=f"{name}  ·  {detail}" if name else detail
        pw["capture_status"].configure(text=f"{src}  ·  {detail}",
                                       fg=AMBER if replay else GREEN if visible else DIM)
        fmt=lambda v,d=1: "—" if v is None or not visible else f"{v:.{d}f}"
        pw["capture_metrics"].configure(text=self.tr("FPS {fps}   Avg {average}   1% low {low}   0.1% low {very_low}", fps=fmt(s.fps,0), average=fmt(s.avg_fps,0), low=fmt(s.low_1,0), very_low=fmt(s.low_01,0)))
        pw["capture_sub"].configure(text=self.tr("Frame: {frame} ms · Present-to-render complete: {latency} ms · Samples: {count} · PID: {pid}", frame=fmt(s.frame_ms), latency=fmt(s.render_latency_ms), count=s.samples if visible else "—", pid=s.pid or "—"))
        draw_signal(pw["capture_graph"],s.history_ms if visible else (),empty=detail,suffix=" ms",
                    line="#FFC582" if replay else CYAN,fill="#30251C" if replay else "#112C32")
