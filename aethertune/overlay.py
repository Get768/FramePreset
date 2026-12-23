"""External OSD: no hooks, injections, or reads from the game's address space."""
from __future__ import annotations
import os, queue, threading, time
import tkinter as tk
from ctypes import wintypes
from .i18n import Message, Translator
import ctypes

def _clickthrough(widget):
    if os.name!="nt":
        raise OSError("The overlay needs Windows.")
    u=ctypes.WinDLL("user32",use_last_error=True)
    ptr=ctypes.c_ssize_t
    get=getattr(u,"GetWindowLongPtrW" if ctypes.sizeof(ctypes.c_void_p)==8 else "GetWindowLongW")
    set_=getattr(u,"SetWindowLongPtrW" if ctypes.sizeof(ctypes.c_void_p)==8 else "SetWindowLongW")
    get.argtypes=[wintypes.HWND,ctypes.c_int]
    get.restype=ptr
    set_.argtypes=[wintypes.HWND,ctypes.c_int,ptr]
    set_.restype=ptr
    u.GetAncestor.argtypes=[wintypes.HWND,wintypes.UINT]
    u.GetAncestor.restype=wintypes.HWND
    u.SetWindowPos.argtypes=[wintypes.HWND,wintypes.HWND,ctypes.c_int,ctypes.c_int,ctypes.c_int,ctypes.c_int,wintypes.UINT]
    u.SetWindowPos.restype=wintypes.BOOL
    hwnd=u.GetAncestor(widget.winfo_id(),2) or widget.winfo_id()
    prev=get(hwnd,-20)
    # WS_EX_TRANSPARENT + layered makes mouse events pass through; no keyboard focus.
    bits=0x20|0x80000|0x08000000|0x80
    ctypes.set_last_error(0)
    if not set_(hwnd,-20,prev|bits) and ctypes.get_last_error():
        raise ctypes.WinError(ctypes.get_last_error())
    if get(hwnd,-20)&bits!=bits:
        raise OSError("Windows did not apply the click-through style.")
    if not u.SetWindowPos(hwnd,-1,0,0,0,0,0x0001|0x0002|0x0010|0x0020):
        raise ctypes.WinError()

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

class Overlay:
    def __init__(self,root,settings,*,qa_preview=False):
        self.root=root
        self.settings=settings
        self.tr=Translator("en-US")
        self.qa_preview=qa_preview
        self.window=None
        self.canvas=None
    def close(self):
        if self.window:
            self.window.destroy()
        self.window=None
        self.canvas=None
    def open(self):
        if self.window:
            return
        if os.name!="nt" and not self.qa_preview:
            raise RuntimeError("The external overlay is available on Windows 10 and 11.")
        win=tk.Toplevel(self.root,takefocus=False)
        win.withdraw()
        win.overrideredirect(True)
        self.window=win
        try:
            win.configure(bg="#101014")
            win.wm_attributes("-topmost",True)
            win.wm_attributes("-alpha",self.settings["opacity"]/100)
            self.canvas=tk.Canvas(win,bg="#101014",bd=0,highlightthickness=0,takefocus=False)
            self.canvas.pack(fill="both",expand=True)
            self.reposition()
            win.update_idletasks()
            if os.name=="nt":
                _clickthrough(win)
            win.deiconify()
            win.update_idletasks()
            if os.name=="nt":
                _clickthrough(win)
        except Exception:
            self.close()
            raise
    def reposition(self):
        if not self.window:
            return
        s=self.settings
        size=s["size"]
        mode=s["mode"]
        w,h=(size*10,size*4) if mode=="fps" else (max(380,size*26),size*(6 if mode=="line" else 10))
        margin=s["margin"]
        corner=s["corner"]
        # Primary screen by design; no overlay injection or exclusive fullscreen support.
        x=margin if corner.endswith("left") else max(0,self.root.winfo_screenwidth()-w-margin)
        y=margin if corner.startswith("top") else max(0,self.root.winfo_screenheight()-h-margin)
        self.window.geometry(f"{w}x{h}+{x}+{y}")
        self.window.wm_attributes("-alpha",s["opacity"]/100)
    def draw(self,snap,hardware):
        c=self.canvas
        if not c:
            return
        c.delete("all")
        s=self.settings
        a=s["accent"]
        n=s["size"]
        fresh=snap.status=="live"
        val=lambda x: f"{x:.0f}" if isinstance(x,(int,float)) else "—"
        fps=val(snap.fps) if fresh else "—"
        w=c.winfo_width()
        h=c.winfo_height()
        c.create_rectangle(0,0,3,h,width=0,fill=a)
        def label(x,y,t,k,color="#F4F4F6",bold=False):
            c.create_text(x,y,text=t,fill=color,anchor="nw",font=("Consolas",k,"bold" if bold else "normal"))
        label(12,5,f"{fps} FPS",n+3,a,True)
        if s["mode"]=="fps":
            return
        label(13,10+2*n, self.tr("Avg {average}   1% {low}   0.1% {very_low}", average=val(snap.avg_fps) if fresh else "—", low=val(snap.low_1) if fresh else "—", very_low=val(snap.low_01) if fresh else "—"),max(9,n-3))
        ram=hardware.get("ram_used_gib")
        label(13,12+3.4*n, f"CPU {val(hardware.get('cpu_percent'))}%  GPU {val(hardware.get('gpu_percent'))}%  RAM "+(f"{ram:.1f} GiB" if ram is not None else "—"),max(8,n-4),"#A9B2BD")
        if s["mode"]!="graph":
            return
        vals=list(snap.history_ms[-90:]) if fresh else []
        temps="CPU "+val(hardware.get("cpu_temp_c"))+"°    GPU "+val(hardware.get("gpu_temp_c"))+"°"
        mem=hardware.get("vram_used_gib")
        label(13,12+4.8*n,temps+"    VRAM "+(f"{mem:.1f}" if mem is not None else "—")+" GiB",max(8,n-5),"#A9B2BD")
        graph_y=12+6.6*n
        if len(vals)>1:
            upper=max(1,max(vals))
            pts=[]
            for i,v in enumerate(vals):
                pts.extend((14+i*(w-28)/(len(vals)-1),h-18-v/upper*max(8,h-graph_y-22)))
            c.create_line(*pts,fill=a,width=2)
        label(13,h-17,self.tr("Frame time   {time}" if fresh else "Waiting for frames   {time}", time=time.strftime("%H:%M:%S")),8,"#9B9BA3")
