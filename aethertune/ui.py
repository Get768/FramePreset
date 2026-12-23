"""Offline desktop UI; long discovery and CSV parsing never block Tk."""
from __future__ import annotations
from collections import deque
import os, queue, threading, time
from pathlib import Path
import tkinter as tk
from tkinter import ttk, messagebox
from . import __version__
from .theme import *
from .state import Preferences
from .i18n import AUTO, LANGUAGES, Translator, exception_text
from .configs import ConfigService
from .hardware import HardwareSampler, inspect_system, pressure_hints
from .telemetry import PresentMonCapture
from .auto_capture import AutoCapture
from .overlay import Overlay, Hotkeys
from .power import PowerSession
from .workbench import WorkbenchPages
from .capture_ui import CapturePages
from .graphs import draw as draw_signal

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
        self.tr=Translator(self.prefs.values['language'])
        self.service=ConfigService(base)
        self.power=PowerSession(base)
        self.hw=HardwareSampler()
        self.capture=PresentMonCapture()
        self.auto_capture=AutoCapture(self.capture,allow_provider=not qa)
        self.auto_hud_active=False
        self._auto_generation=0
        self.overlay=Overlay(root,self.prefs.values,qa_preview=qa)
        self.overlay.tr=self.tr
        self.hotkeys=None
        self.offline=None
        self.display_paused=False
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
        self.scan_text="The library has not been scanned yet."
        self.active=""
        self.navs={}
        self.uptime=0
        self.last_notice="Ready"
        self.shell_labels=[]
        self.trace_pid=tk.StringVar(root)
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
        r.title(self.tr("FramePreset · graphics settings and FPS"))
        if os.name=="nt":
            icon=Path(__file__).resolve().parents[1]/"assets"/"framepreset.ico"
            if icon.is_file():
                try:
                    r.iconbitmap(default=str(icon))
                except tk.TclError:
                    pass
        r.geometry("1180x800")
        r.minsize(960,640)
        r.columnconfigure(1,weight=1)
        r.rowconfigure(0,weight=1)
        side=frame(r,PANEL,width=226)
        side.grid(row=0,column=0,sticky="nsew")
        side.pack_propagate(False)
        brand=frame(side)
        brand.pack(fill="x",padx=17,pady=(24,4))
        mark=tk.Canvas(brand,width=38,height=38,bg=PANEL,highlightthickness=0)
        mark.pack(side="left",padx=(0,8))
        mark.create_polygon(2,31,9,10,30,4,36,9,16,15,12,30,fill=CYAN)
        mark.create_polygon(16,28,21,17,34,14,30,24,fill="#0C5961")
        label(brand,"FramePreset",size=17,bold=True).pack(side="left")
        self._shell_label(caption,side,"  GRAPHICS WORKBENCH").pack(anchor="w",padx=18,pady=(4,27))
        for key,num,name in NAV:
            row=tk.Button(side,text=f"{num}    {self.tr(name)}",anchor="w",justify="left",wraplength=180,cursor="hand2",font=(FONT,10,"bold"),padx=12,pady=10,bd=0,relief="flat",fg=DIM,bg=PANEL,activebackground=RAISED,activeforeground=CYAN,
                command=lambda k=key: self.page(k),highlightcolor=CYAN,highlightbackground=PANEL)
            row.pack(fill="x",padx=9,pady=1)
            self.navs[key]=row
        footer=frame(side)
        footer.pack(side="bottom",fill="x",padx=18,pady=20)
        self._shell_label(caption,footer,"●  LOCAL SESSION").pack(anchor="w")
        self._shell_label(label,footer,"Version {version} · No account needed",size=9,fg=MUTED,fields={"version":__version__}, wraplength=188).pack(anchor="w",pady=3)
        main=frame(r)
        main.grid(row=0,column=1,sticky="nsew")
        main.rowconfigure(1,weight=1)
        main.columnconfigure(0,weight=1)
        rail=frame(main)
        rail.grid(row=0,column=0,sticky="ew",padx=25,pady=(14,11))
        self._shell_label(label,rail,"FP  /  DESKTOP STUDIO",mono=True,bold=True,size=9,fg=DIM).pack(side="left")
        self._shell_label(label,rail,"●  OFFLINE FIRST",size=9,bold=True,fg=GREEN,mono=True).pack(side="right")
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
        self.status=label(status,self.tr("Ready"),size=9,fg=DIM,padx=12,pady=6)
        self.status.pack(fill="x")
    def _shell_label(self, factory, parent, source, fields=None, **layout):
        fields=fields or {}
        widget=factory(parent,self.tr(source,**fields),**layout)
        self.shell_labels.append((widget,source,fields))
        return widget

    def change_language(self, tag):
        if tag not in (AUTO,*LANGUAGES):
            raise ValueError("Invalid locale ID")
        old=self.prefs.values.copy()
        self.prefs.values["language"]=tag
        try:
            self.prefs.save()
        except OSError:
            self.prefs.values=old
            raise
        self.tr=Translator(tag)
        self.overlay.tr=self.tr
        self.overlay.settings=self.prefs.values
        self.root.title(self.tr("FramePreset · graphics settings and FPS"))
        for key,num,name in NAV:
            self.navs[key].configure(text=f"{num}    {self.tr(name)}")
        for widget,source,fields in self.shell_labels:
            widget.configure(text=self.tr(source,**fields))
        self.page(self.active)
        self.draw_overlay()

    def _wheel(self,e):
        if e.widget.winfo_class() in ("Text","Treeview","TCombobox","Listbox","Spinbox","Scale","TScale"):
            return
        n=(-1 if getattr(e,"num",0)==4 or getattr(e,"delta",0)>0 else 1)
        self.sc.yview_scroll(n*3,"units")
    def notice(self,s):
        self.last_notice=s
        self.status.configure(text=self.tr(s)[:160])
    def error(self,e):
        message=exception_text(e)
        self.notice(message)
        if not self.qa:
            messagebox.showwarning("FramePreset",self.tr(message),parent=self.root)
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
                self.hw_values={} if self.qa else self.hw.sample()
            except (OSError,ValueError,RuntimeError):
                self.hw_values={}
            self.samples.append((time.monotonic(),self.hw_values))
            v=self.hw_values.get("cpu_percent")
            if v is not None:
                self.hist.append(v)
        if self.uptime==1 or self.uptime%2==0:
            # Frame sources switch independently of the slower system sensor cadence.
            if self.active=="dashboard" and self.dash_pane=="summary":
                self._update_overview()
            if self.active=="osd":
                self.update_capture()
            if self.auto_hud_active:
                self.draw_overlay()
        self.tim=self.root.after(125,self._poll)
    def draw_overlay(self, snapshot=None):
        if snapshot is None:
            snapshot,target=self.auto_capture.view()
            if target:
                try:
                    self.overlay.follow_window(target.hwnd)
                except (OSError,tk.TclError) as error:
                    self.stop_auto_overlay()
                    self.error(error)
                    return
        self.overlay.draw(snapshot,self.hw_values,
                          recording_view=self.offline is not None,paused=self.display_paused)

    def toggle_display_pause(self):
        self.display_paused=not self.display_paused
        self.rerender("osd")
        self.draw_overlay()

    def page(self,key):
        self.active=key
        self.page_widgets={}
        wipe(self.body)
        for k,r in self.navs.items():
            r.configure(bg="#0D2529" if k==key else PANEL,fg=CYAN if k==key else DIM)
        self.content=frame(self.body,BASE)
        self.content.pack(fill="both",expand=True,padx=25,pady=(10,22))
        eye,head,sub=COPY[key]
        caption(self.content,self.tr(eye)).pack(anchor="w")
        label(self.content,self.tr(head),size=27,bold=True).pack(anchor="w",pady=(4,0))
        readable(self.content,self.tr(sub)).pack(anchor="w",pady=(3,17))
        getattr(self,"page_"+key)()
        self.sc.yview_moveto(0)
    def rerender(self,key):
        if self.active==key:
            self.page(key)
    def section(self,eyebrow,heading=None,desc=None,*,translate_data=True):
        out,p=card(self.content)
        out.pack(fill="x",pady=(0,12))
        caption(p,self.tr(eyebrow)).pack(anchor="w")
        if heading:
            title(p,self.tr(heading) if translate_data else heading).pack(anchor="w",pady=(4,2))
        if desc:
            readable(p,self.tr(desc) if translate_data else desc).pack(anchor="w",pady=3)
        return p
    def actions(self,p,spec):
        row=frame(p)
        row.pack(fill="x",pady=(9,1))
        widgets=[button(row,self.tr(text),cmd,primary) for text,cmd,primary in spec]
        def reflow(event):
            column=used=line=0
            for w in widgets:
                width=w.winfo_reqwidth()+7
                if used and used+width>event.width:
                    line+=1
                    column=used=0
                w.grid(row=line,column=column,sticky="w",padx=(0,7),pady=(0,4))
                used+=width
                column+=1
        row.bind("<Configure>",reflow)
        for i,w in enumerate(widgets):
            w.grid(row=0,column=i,sticky="w",padx=(0,7),pady=(0,4))
        return row
    def page_dashboard(self):
        tabs=frame(self.content)
        tabs.pack(fill="x",pady=(0,12))
        for k,name in [("summary","Live metrics"),("detail","Hardware inventory")]:
            button(tabs,self.tr(name),lambda choice=k:self._overview_tab(choice),self.dash_pane==k).pack(side="left",padx=(0,7))
        button(tabs,self.tr("Stop overlay" if self.auto_hud_active else "Start overlay"),
               self.toggle_overlay,True).pack(side="right")
        if self.dash_pane=="detail":
            p=self.section("HARDWARE INVENTORY","System inventory","Readings come from Windows and available sensors. Unknown values stay blank.")
            self.actions(p,[("Refresh inventory",self.refresh_hardware,True)])
            current=""
            for group,key,value in self.inventory:
                if group!=current:
                    caption(p,self.tr(group)).pack(anchor="w",pady=(10,3))
                    current=group
                readable(p,f"{self.tr(key)}:  {self.tr(value)}",620).pack(anchor="w",pady=2)
            if not self.inventory:
                readable(p,self.tr("No inventory data yet.")).pack(anchor="w",pady=9)
            return
        row=frame(self.content)
        row.pack(fill="x",pady=(0,12))
        row.columnconfigure((0,1,2,3),weight=1,uniform="info")
        for idx,(key,cap) in enumerate([("fps","GAME  /  FPS"),("gpu","GPU / LOAD"),("cpu","CPU  /  LOAD"),("ram","RAM  /  IN USE")]):
            outer,p=card(row,pad=14)
            outer.grid(row=0,column=idx,sticky="nsew",padx=(0,8 if idx<3 else 0))
            caption(p,self.tr(cap)).pack(anchor="w")
            w=label(p,"—",size=24,bold=True,fg=CYAN if key=="fps" else TEXT)
            w.pack(anchor="w",pady=(6,0))
            self.page_widgets[key]=w
        p=self.section("FRAME / SIGNAL","Frame time")
        status=readable(p,"")
        status.pack(anchor="w",pady=(0,6))
        self.page_widgets["frame_status"]=status
        c=tk.Canvas(p,height=104,bg=RAISED,highlightthickness=0,bd=0)
        c.pack(fill="x")
        c.bind("<Configure>",lambda _:self._update_overview(),add="+")
        self.page_widgets["frame_chart"]=c
        p=self.section("SIGNAL  01","CPU utilization")
        c=tk.Canvas(p,height=69,bg=RAISED,highlightthickness=0,bd=0)
        c.pack(fill="x",pady=6)
        c.bind("<Configure>",lambda _:self._update_overview(),add="+")
        self.page_widgets["chart"]=c
        w=readable(p,"")
        w.pack(anchor="w")
        self.page_widgets["pressure"]=w
        p=self.section("NEXT STEPS","Start here","Find an installed game or rehearse a change and rollback on an isolated sample.")
        self.actions(p,[("Find games",lambda:self.page("games"),True),("Try a sample",lambda:self.open_demo("unreal"),False),("FPS overlay",lambda:self.page("osd"),False)])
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
        pw["gpu"].configure(text=fmt(h.get("gpu_percent"),"{:.0f} %"))
        sn=self.auto_capture.snapshot()
        live=sn.status=="live" and not self.display_paused
        pw["fps"].configure(text=fmt(sn.fps if live else None,"{:.0f}"))
        status=self.tr("Display paused") if self.display_paused else self.tr(sn.detail)
        pw["frame_status"].configure(text=status,fg=GREEN if live else DIM)
        draw_signal(pw["frame_chart"],sn.history_ms if live else (),empty=status,suffix=" ms")
        draw_signal(pw["chart"],self.hist,ceiling=100,empty=self.tr("Waiting for Windows counters"),
                    suffix="%",line="#4CB58D",fill="#142D2A")
        notes=pressure_hints(self.samples)
        msg="  ".join(map(self.tr,notes)) if notes else self.tr("Compare frame times on the same in-game route to investigate dips.")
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
        choices=(AUTO,*LANGUAGES)
        names=[self.tr("System default"),*LANGUAGES.values()]
        readable(p,self.tr("Use the system language or choose one below. Your selection is saved on this computer.")).pack(anchor="w",pady=(7,5))
        label(p,self.tr("Interface language"),fg=DIM).pack(anchor="w")
        picker=select(p,tk.StringVar(value=""),names,26)
        picker.current(choices.index(self.prefs.values["language"]))
        picker.pack(anchor="w",pady=(2,10))
        self.page_widgets["language_picker"]=picker
        label(p,self.tr("Refresh interval, ms"),fg=DIM).pack(anchor="w")
        var=tk.IntVar(value=self.prefs.values["refresh"])
        tk.Scale(p,from_=500,to=5000,resolution=100,variable=var,orient="horizontal",length=360,bg=PANEL,fg=CYAN,troughcolor=LINE,highlightthickness=0).pack(anchor="w")
        def save():
            previous=self.prefs.values["refresh"]
            self.prefs.values["refresh"]=var.get()
            try:
                index=picker.current()
                self.change_language(choices[index] if index>=0 else self.prefs.values["language"])
                self.notice("Preferences saved.")
            except OSError:
                self.prefs.values["refresh"]=previous
                self.error("Could not save your preferences. Check access to the local data folder.")
        row=self.actions(p,[("Save",save,True)])
        self.page_widgets["save_preferences"]=row.winfo_children()[0]
        p=self.section("PRIVACY / LOCAL ONLY","Your data stays here","No account, cloud sync, background downloads or advertising.")
        label(p,self.tr("Local data folder"),fg=DIM).pack(anchor="w",pady=(8,0))
        readable(p,str(self.base)).pack(anchor="w")
        p=self.section(self.tr("About · {version}",version=__version__),"FramePreset","Game graphics presets and an FPS overlay for Windows. Not affiliated with game publishers or hardware vendors.")
    def close(self):
        if self.closing:
            return
        if "power-elevation" in self.jobs:
            self.notice("Finish the Windows administrator request before closing FramePreset.")
            return
        if not self.priority_close():
            return
        try:
            if self.power.owned and os.name=="nt":
                try:
                    self.power.restore(only_owned=True)
                except Exception as e:
                    if not self.qa:
                        messagebox.showwarning(self.tr("Power recovery journal retained"),self.tr(exception_text(e))+"\n"+self.tr("You can review the journal the next time FramePreset opens."),parent=self.root)
        except Exception as e:
            if not self.qa:
                messagebox.showwarning(self.tr("Power plans"),self.tr(exception_text(e)),parent=self.root)
        self.closing=True
        if self.tim:
            self.root.after_cancel(self.tim)
        self.overlay.close()
        if self.hotkeys:
            self.hotkeys.close()
        self._auto_generation+=1
        self.auto_hud_active=False
        self.auto_capture.stop(wait=True)
        self.root.destroy()
