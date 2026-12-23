"""Blackout visual language shared by all pages; no remote fonts or web views."""
from __future__ import annotations
import tkinter as tk
from tkinter import ttk
BASE="#000000"
PANEL="#0B1014"
RAISED="#111A20"
LINE="#293640"
TEXT="#ECF4F8"
DIM="#B4C0CC"
MUTED="#93A1B0"
CYAN="#00F0FF"
GREEN="#00E676"
AMBER="#FFB300"
FONT="Segoe UI"
MONO="Consolas"

def init_styles(root):
    root.configure(bg=BASE)
    style=ttk.Style(root)
    style.theme_use("clam")
    style.configure(".",background=PANEL,foreground=TEXT,font=(FONT,10),borderwidth=0)
    style.configure("TCombobox",fieldbackground=RAISED,background=RAISED,arrowcolor=CYAN,foreground=TEXT,padding=6,bordercolor=LINE,lightcolor=LINE,darkcolor=LINE)
    style.map("TCombobox",fieldbackground=[("readonly",RAISED)],foreground=[("readonly",TEXT)])
    root.option_add("*TCombobox*Listbox.background",RAISED)
    root.option_add("*TCombobox*Listbox.foreground",TEXT)
    root.option_add("*TCombobox*Listbox.selectBackground","#16464B")
    style.configure("Treeview",rowheight=32,background=PANEL,fieldbackground=PANEL,foreground=TEXT,borderwidth=0,font=(FONT,10))
    style.map("Treeview",background=[("selected","#103337")],foreground=[("selected",CYAN)])
    style.configure("Treeview.Heading",background=RAISED,foreground=DIM,relief="flat",font=(FONT,9,"bold"),padding=(8,8))
    style.map("Treeview.Heading",background=[("active",RAISED)])
    style.configure("Vertical.TScrollbar",background=LINE,troughcolor=BASE,arrowcolor=DIM,borderwidth=0,width=12)
    style.configure("TScale",background=PANEL,troughcolor=LINE,sliderlength=16)

def frame(p,bg=None,**kw):
    return tk.Frame(p,bg=bg or p.cget("bg"),**kw)
def label(p,text,*,size=10,fg=TEXT,bold=False,mono=False,bg=None,**kw):
    return tk.Label(p,text=text,bg=bg or p.cget("bg"),fg=fg,bd=0,justify="left",anchor="w",font=(MONO if mono else FONT,size,"bold" if bold else "normal"),**kw)
def button(p,text,cmd,primary=False):
    bg=CYAN if primary else "#16161C"
    fg="#001315" if primary else TEXT
    b=tk.Button(p,text=text,command=cmd,fg=fg,bg=bg,activeforeground=fg,activebackground="#84F8FF" if primary else "#293137",font=(FONT,10,"bold"),cursor="hand2",relief="flat",bd=0,padx=15,pady=8,highlightthickness=1,highlightbackground=bg,highlightcolor=CYAN)
    b.bind("<Enter>",lambda e:b.configure(bg="#66F4FD" if primary else "#202A2D"))
    b.bind("<Leave>",lambda e:b.configure(bg=bg))
    return b
def card(p,*,pad=16):
    outer=tk.Frame(p,bg=PANEL,highlightthickness=1,highlightbackground=LINE,bd=0)
    inside=frame(outer,PANEL)
    inside.pack(fill="both",expand=True,padx=pad,pady=pad)
    return outer,inside
def caption(p,text):
    return label(p,text.upper(),size=9,fg=CYAN,bold=True,mono=True)
def title(p,text):
    return label(p,text,size=16,bold=True)
def readable(p,text,wrap=720):
    widget=label(p,text,size=10,fg=DIM,wraplength=wrap)
    def reflow(event):
        available=max(120,min(wrap,event.width-12))
        if int(widget.cget("wraplength"))!=available:
            widget.configure(wraplength=available)
    p.bind("<Configure>",reflow,add="+")
    return widget
def textview(p,text,height=8):
    t=tk.Text(p,height=height,bg=RAISED,fg=TEXT,insertbackground=CYAN,relief="flat",bd=0,padx=12,pady=10,wrap="word",font=(MONO,10),selectbackground="#135157")
    t.insert("1.0",text)
    t.configure(state="disabled")
    return t
def select(p,var,values,width=18):
    return ttk.Combobox(p,textvariable=var,values=values,state="readonly",width=width)
def wipe(p):
    for w in p.winfo_children():
        w.destroy()
