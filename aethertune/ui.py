"""Offline desktop UI; long discovery and CSV parsing never block Tk."""
from __future__ import annotations
from collections import deque
import os, queue, threading, time
from pathlib import Path
import tkinter as tk
from tkinter import ttk, filedialog, messagebox, simpledialog
from . import __version__
from .theme import *
from .state import Preferences, COLORS
from .configs import ConfigService
from .hardware import HardwareSampler, inspect_system, pressure_hints
from .telemetry import PresentMonCapture, analyze_csv
from .overlay import Overlay, Hotkeys
from .power import PowerSession
from .workbench import WorkbenchPages
from .capture_ui import CapturePages

NAV=(("dashboard","01","Dashboard"), ("games","02","Game library"), ("tuning","03","Config editor"),("power","04","Game mode"),("osd","05","FPS overlay"),("backups","06","Backup history"),("settings","07","Settings"))
COPY={
 "dashboard":("SYSTEM / OVERVIEW","Dashboard","Check system load before changing game settings."),
 "games":("DISCOVERY / LIBRARY","Game library","Find installed games through their launchers and the folders you choose."),
 "tuning":("TUNING / WORKBENCH","Config editor","Review the changes before anything is written."),
 "power":("SYSTEM / POWER","Game mode","Switch temporarily to an existing Windows power plan. No services are stopped."),
 "osd":("TELEMETRY / CAPTURE","FPS overlay","An external window with frame data from PresentMon. No game injection."),
 "backups":("HISTORY / RECOVERY","Backup history","Inspect the date, original bytes and SHA-256 digest of each saved change."),
 "settings":("PREFERENCES / LOCAL","Settings","FramePreset stores its preferences on this computer.")
}

class App(WorkbenchPages, CapturePages):
    def __init__(self,root,base: Path,*,qa=False):
        self.root=root
        self.base=base
        self.qa=qa
        self.closing=False
        self.prefs=Preferences(base)
        self.service=ConfigService(base)
        self.power=PowerSession(base)
        self.hw=HardwareSampler()
        self.capture_gate=threading.Lock()
        self.capture_stop_requested=threading.Event()
        self.capture=PresentMonCapture()
        self.overlay=Overlay(root,self.prefs.values,qa_preview=qa)
        self.hotkeys=None
        self.offline=None
        self.events=queue.Queue()
        self.jobs=set()
        self.tim=None
        self.inventory=[]
        self.games=[]
        self.hw_values={}
        self.hist=deque(maxlen=65)
        self.samples=deque(maxlen=65)
        self.target=None
        self.prepared=None
        self.phase="Idle"
        self.scan_text="The library has not been scanned yet."
        self.active=""
        self.navs={}
        self.uptime=0
        self.last_notice=""
        self.trace_pid=tk.StringVar(root)
        self.trace_exe=tk.StringVar(root)
        self.side_tag=tk.StringVar(root)
        self.power_rows={}
        self.power_current=None
        self.page_widgets={}
        self.dash_pane="summary"
        self._shell()
        self.page("dashboard")
        if self.prefs.warning:
            self.notice(self.prefs.warning)
        self._poll()
        root.protocol("WM_DELETE_WINDOW",self.close)
        if os.name=="nt" and not qa:
            self.refresh_hardware()
    def _shell(self):
        r=self.root
        init_styles(r)
        r.title("FramePreset · graphics settings and FPS")
        r.geometry("1180x800")
        r.minsize(890,640)
        r.columnconfigure(1,weight=1)
        r.rowconfigure(0,weight=1)
        side=frame(r,PANEL,width=211)
        side.grid(row=0,column=0,sticky="nsew")
        side.pack_propagate(False)
        brand=frame(side)
        brand.pack(fill="x",padx=17,pady=(24,4))
        mark=tk.Canvas(brand,width=38,height=38,bg=PANEL,highlightthickness=0)
        mark.pack(side="left",padx=(0,8))
        mark.create_polygon(2,31,9,10,30,4,36,9,16,15,12,30,fill=CYAN)
        mark.create_polygon(16,28,21,17,34,14,30,24,fill="#0C5961")
        label(brand,"FramePreset",size=17,bold=True).pack(side="left")
        caption(side,"  GRAPHICS WORKBENCH").pack(anchor="w",padx=18,pady=(4,27))
        for key,num,name in NAV:
            row=tk.Button(side,text=f"{num}    {name}",anchor="w",cursor="hand2",font=(FONT,10,"bold"),padx=15,pady=11,bd=0,relief="flat",fg=DIM,bg=PANEL,activebackground=RAISED,activeforeground=CYAN,
                command=lambda k=key: self.page(k),highlightcolor=CYAN,highlightbackground=PANEL)
            row.pack(fill="x",padx=9,pady=1)
            self.navs[key]=row
        footer=frame(side)
        footer.pack(side="bottom",fill="x",padx=18,pady=20)
        caption(footer,"●  LOCAL SESSION").pack(anchor="w")
        label(footer,"v"+__version__+"   /   no account needed",size=9,fg=MUTED).pack(anchor="w",pady=3)
        main=frame(r)
        main.grid(row=0,column=1,sticky="nsew")
        main.rowconfigure(1,weight=1)
        main.columnconfigure(0,weight=1)
        rail=frame(main)
        rail.grid(row=0,column=0,sticky="ew",padx=25,pady=(14,11))
        label(rail,"FP  /  DESKTOP STUDIO",mono=True,bold=True,size=9,fg=DIM).pack(side="left")
        label(rail,"●  OFFLINE FIRST",size=9,bold=True,fg=GREEN,mono=True).pack(side="right")
        host=frame(main)
        host.grid(row=1,column=0,sticky="nsew")
        self.sc=tk.Canvas(host,bg=BASE,bd=0,highlightthickness=0)
        self.sc.pack(side="left",fill="both",expand=True)
        sb=ttk.Scrollbar(host,orient="vertical",command=self.sc.yview)
        sb.pack(side="right",fill="y")
        self.sc.configure(yscrollcommand=sb.set)
        self.body=frame(self.sc,BASE)
        self.body_id=self.sc.create_window((0,0),window=self.body,anchor="nw")
        self.sc.bind("<Configure>",lambda e:self.sc.itemconfigure(self.body_id,width=e.width))
        self.body.bind("<Configure>",lambda e:self.sc.configure(scrollregion=self.sc.bbox("all")))
        for event in ("<MouseWheel>","<Button-4>","<Button-5>"):
            r.bind_all(event,self._wheel,add="+")
        status=frame(main,RAISED)
        status.grid(row=2,column=0,sticky="ew")
        self.status=label(status,"Ready",size=9,fg=DIM,padx=12,pady=6)
        self.status.pack(fill="x")
    def _wheel(self,e):
        if e.widget.winfo_class() in ("Text","Treeview","TCombobox","Listbox","Spinbox","Scale","TScale"):
            return
        n=(-1 if getattr(e,"num",0)==4 or getattr(e,"delta",0)>0 else 1)
        self.sc.yview_scroll(n*3,"units")
    def notice(self,s):
        self.last_notice=str(s)
        self.status.configure(text=self.last_notice[:160])
    def error(self,e):
        self.notice(str(e))
        if not self.qa:
            messagebox.showwarning("FramePreset",str(e),parent=self.root)
    def job(self,key,fn,done):
        if key in self.jobs:
            return
        self.jobs.add(key)
        def run():
            try:
                out=fn()
                self.events.put((key,done,out,None))
            except Exception as e:
                self.events.put((key,done,None,e))
        threading.Thread(target=run,daemon=True,name="FramePreset-"+key).start()
    def _poll(self):
        if self.closing:
            return
        try:
            while True:
                k,fn,out,err=self.events.get_nowait()
                self.jobs.discard(k)
                if err:
                    self.error(err)
                else:
                    try:
                        fn(out)
                    except (ValueError,OSError,RuntimeError,tk.TclError) as e:
                        self.error(e)
        except queue.Empty:
            pass
        if self.hotkeys:
            try:
                while True:
                    k,msg=self.hotkeys.events.get_nowait()
                    if k=="toggle":
                        self.toggle_overlay()
                    elif k=="reset":
                        self.reset_capture()
                    else:
                        self.notice(msg)
            except queue.Empty:
                pass
        self.uptime+=1
        if self.uptime==1 or self.uptime%max(2,round(self.prefs.values["refresh"]/125))==0:
            try:
                self.hw_values=self.hw.sample()
            except (OSError,ValueError,RuntimeError):
                self.hw_values={}
            self.samples.append((time.monotonic(),self.hw_values))
            v=self.hw_values.get("cpu_percent")
            if v is not None:
                self.hist.append(v)
            snap=self.capture.snapshot()
            if self.active=="dashboard" and self.dash_pane=="summary":
                self._update_overview()
            if self.active=="osd":
                self.update_capture()
            self.overlay.draw(snap,self.hw_values)
        self.tim=self.root.after(125,self._poll)
    def page(self,key):
        self.active=key
        self.page_widgets={}
        wipe(self.body)
        for k,r in self.navs.items():
            r.configure(bg="#0D2529" if k==key else PANEL,fg=CYAN if k==key else DIM)
        self.content=frame(self.body,BASE)
        self.content.pack(fill="both",expand=True,padx=25,pady=(10,22))
        eye,head,sub=COPY[key]
        caption(self.content,eye).pack(anchor="w")
        label(self.content,head,size=27,bold=True).pack(anchor="w",pady=(4,0))
        readable(self.content,sub).pack(anchor="w",pady=(3,17))
        getattr(self,"page_"+key)()
        self.sc.yview_moveto(0)
    def rerender(self,key):
        if self.active==key:
            self.page(key)
    def section(self,eyebrow,heading=None,desc=None):
        out,p=card(self.content)
        out.pack(fill="x",pady=(0,12))
        caption(p,eyebrow).pack(anchor="w")
        if heading:
            title(p,heading).pack(anchor="w",pady=(4,2))
        if desc:
            readable(p,desc).pack(anchor="w",pady=3)
        return p
    def actions(self,p,spec):
        row=frame(p)
        row.pack(fill="x",pady=(9,1))
        for text,cmd,primary in spec:
            button(row,text,cmd,primary).pack(side="left",padx=(0,7))
        return row
    def page_dashboard(self):
        tabs=frame(self.content)
        tabs.pack(fill="x",pady=(0,12))
        for k,name in [("summary","Live metrics"),("detail","Hardware inventory")]:
            button(tabs,name,lambda choice=k:self._overview_tab(choice),self.dash_pane==k).pack(side="left",padx=(0,7))
        if self.dash_pane=="detail":
            p=self.section("HARDWARE INVENTORY","System inventory","Readings come from Windows and available sensors. Unknown values stay blank.")
            self.actions(p,[("Refresh inventory",self.refresh_hardware,True)])
            current=""
            for group,key,value in self.inventory:
                if group!=current:
                    caption(p,str(group)).pack(anchor="w",pady=(10,3))
                    current=group
                readable(p,f"{key}:  {value}",685).pack(anchor="w",pady=2)
            if not self.inventory:
                readable(p,"No inventory data yet.").pack(anchor="w",pady=9)
            return
        row=frame(self.content)
        row.pack(fill="x",pady=(0,12))
        row.columnconfigure((0,1,2),weight=1,uniform="info")
        for idx,(key,cap) in enumerate([("cpu","CPU  /  LOAD"),("ram","RAM  /  IN USE"),("fps","GAME  /  FPS")]):
            outer,p=card(row,pad=14)
            outer.grid(row=0,column=idx,sticky="nsew",padx=(0,8 if idx<2 else 0))
            caption(p,cap).pack(anchor="w")
            w=label(p,"—",size=23,bold=True)
            w.pack(anchor="w",pady=(6,0))
            self.page_widgets[key]=w
        p=self.section("SIGNAL  01","CPU utilization")
        c=tk.Canvas(p,height=92,bg=PANEL,highlightthickness=0,bd=0)
        c.pack(fill="x",pady=6)
        self.page_widgets["chart"]=c
        w=readable(p,"")
        w.pack(anchor="w")
        self.page_widgets["pressure"]=w
        p=self.section("NEXT STEPS","Start here","Find an installed game or rehearse a change and rollback on an isolated sample.")
        self.actions(p,[("Find games",lambda:self.page("games"),True),("Try a sample",lambda:self.open_demo("unreal"),False),("Set up FPS",lambda:self.page("osd"),False)])
        self._update_overview()
    def _overview_tab(self,k):
        self.dash_pane=k
        self.page("dashboard")
    def _update_overview(self):
        pw=self.page_widgets
        if not pw.get("cpu"):
            return
        h=self.hw_values
        fmt=lambda v,s: ("—" if v is None else s.format(v))
        pw["cpu"].configure(text=fmt(h.get("cpu_percent"),"{:.0f} %"))
        pw["ram"].configure(text=fmt(h.get("ram_used_gib"),"{:.1f} GiB"))
        sn=self.capture.snapshot()
        pw["fps"].configure(text=fmt(sn.fps if sn.status=="live" else None,"{:.0f}"))
        c=pw["chart"]
        c.delete("all")
        w=max(20,c.winfo_width())
        hgt=90
        for y in (8,32,55,80):
            c.create_line(0,y,w,y,fill=LINE)
            c.create_text(2,y+2,anchor="nw",fill=MUTED,text=str(round((80-y)/72*100)),font=(MONO,7))
        if len(self.hist)>1:
            pts=[]
            for i,v in enumerate(self.hist):
                pts.extend((30+i*max(1,w-34)/max(1,len(self.hist)-1),80-max(0,min(100,v))*.72))
            c.create_line(*pts,fill=CYAN,width=2)
        else:
            c.create_text(w/2,hgt/2,text="Waiting for Windows counters",fill=DIM,font=(FONT,10))
        notes=pressure_hints(self.samples)
        msg="  ".join(notes) if notes else "Compare frame times on the same in-game route to investigate dips."
        pw["pressure"].configure(text=msg)
    def refresh_hardware(self):
        self.notice("Reading system information…")
        def done(rows):
            self.inventory=rows
            self.notice("Hardware inventory updated.")
            if self.active=="dashboard" and self.dash_pane=="detail":
                self.page("dashboard")
        self.job("hardware",inspect_system,done)
    def page_settings(self):
        p=self.section("APP / PREFERENCES","Local preferences","Refresh interval for system readings. PresentMon capture is independent.")
        var=tk.IntVar(value=self.prefs.values["refresh"])
        tk.Scale(p,from_=500,to=5000,resolution=100,variable=var,orient="horizontal",length=360,bg=PANEL,fg=CYAN,troughcolor=LINE,highlightthickness=0).pack(anchor="w")
        def save():
            self.prefs.values["refresh"]=var.get()
            try:
                self.prefs.save()
                self.overlay.settings=self.prefs.values
                self.notice("Preferences saved.")
            except OSError as e:
                self.error(e)
        self.actions(p,[("Save",save,True)])
        p=self.section("PRIVACY / LOCAL ONLY","Your data stays here","No account, cloud sync, background downloads or advertising.")
        label(p,"Local data folder",fg=DIM).pack(anchor="w",pady=(8,0))
        readable(p,str(self.base)).pack(anchor="w")
        p=self.section("ABOUT / "+__version__,"FramePreset","Game graphics presets and an FPS overlay for Windows. Not affiliated with game publishers or hardware vendors.")
    def close(self):
        if self.closing:
            return
        try:
            if self.power.owned and os.name=="nt":
                try:
                    self.power.restore(only_owned=True)
                except Exception as e:
                    if not self.qa:
                        messagebox.showwarning("Power recovery journal retained",str(e)+"\nYou can review the journal the next time FramePreset opens.",parent=self.root)
        except Exception as e:
            if not self.qa:
                messagebox.showwarning("Power plans",str(e),parent=self.root)
        self.closing=True
        if self.tim:
            self.root.after_cancel(self.tim)
        self.overlay.close()
        if self.hotkeys:
            self.hotkeys.close()
        with self.capture_gate:
            self.capture.stop()
        self.root.destroy()
