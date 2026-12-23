"""Inventory, guarded file editor, backup ledger and session power preferences."""
import os
from pathlib import Path
import tkinter as tk
from tkinter import ttk, filedialog, messagebox
from .theme import *
from .games import discover
from .i18n import Message, exception_text
from .power_elevation import STANDARD_SCHEMES, UNCONFIRMED
from .priority_ui import PriorityPages

PRESETS={"max_fps":"Competitive","balanced":"Balanced","potato":"Low-end","visual":"Cinematic"}
EXPLAIN={"sg.ResolutionQuality":"Internal render scale. Lower values reduce sharpness.",
"sg.ShadowQuality":"Shadow quality. Lower values can reduce GPU work.",
"sg.TextureQuality":"Texture quality. Higher values can increase VRAM use.",
"sg.ViewDistanceQuality":"View distance. Lower values reduce distant detail.",
"sg.PostProcessQuality":"Post-processing quality and related effects.",
"sg.EffectsQuality":"The number and detail of visual effects.",
"sg.AntiAliasingQuality":"Edge smoothing quality.",
"sg.GlobalIlluminationQuality":"Global illumination quality.",
"sg.ReflectionQuality":"Reflection quality.","sg.FoliageQuality":"Foliage density.",
"sg.ShadingQuality":"Shading quality.","job-worker-count":"Number of Unity job worker threads. More is not always faster."}

class WorkbenchPages(PriorityPages):
    def page_games(self):
        p=self.section("CATALOG / LOCAL","Installed games",
            "FramePreset does not crawl entire drives. Add a game or library folder. Unknown titles are monitor-only.")
        self.actions(p,[("Scan library",self.scan,True),("Add folder",self.add_folder,False),("Forget folders",self.forget_folders,False)])
        readable(p,self.tr(self.scan_text)).pack(anchor="w",pady=(8,0))
        tree=ttk.Treeview(p,columns=("name","launcher","engine","tune"),show="headings",height=7,selectmode="browse")
        for col,name,w in [("name","Game",225),("launcher","Source",110),("engine","Engine",130),("tune","Access",140)]:
            tree.heading(col,text=self.tr(name))
            tree.column(col,width=w,minwidth=60,anchor="w")
        tree.pack(fill="both",expand=True,pady=(8,3))
        for i,g in enumerate(self.games):
            gid=str(g.game_id).lower().removeprefix("steam:")
            mode="Monitor only" if g.protected or gid not in ("1601580","367520") else "Profile available"
            tree.insert("", "end",iid=str(i),values=(g.name,self.tr(g.launcher),self.tr(g.engine),self.tr(mode)))
        info=readable(p,self.tr("Select a game to see how its engine was identified."))
        info.pack(anchor="w",pady=6)
        def selected():
            ids=tree.selection()
            return self.games[int(ids[0])] if ids else None
        def detail(e=None):
            g=selected()
            if g:
                data=str(g.path)+"\n"+self.tr("Engine: {engine} · Confidence: {confidence}", engine=self.tr(g.engine), confidence=self.tr(g.confidence.title()))
                evidence=getattr(g,"evidence","")
                if evidence:
                    data+="\n"+self.tr(evidence)
                info.configure(text=data)
        def open_game(*_):
            g=selected()
            if not g:
                return self.notice("Choose a game in the list first.")
            if g.protected:
                return self.error("Changes are blocked for this title. Monitoring is still available.")
            opts=self.service.candidates(Path(g.path),g.engine,g.game_id)
            if not opts:
                return self.error("No supported configuration was found. Save your graphics settings in the game first. Titles without a verified profile remain monitor-only.")
            self.target=(Path(g.path),opts[0],g.engine,g.game_id,g.name)
            self.prepared=None
            self.page("tuning")
        tree.bind("<<TreeviewSelect>>",detail)
        tree.bind("<Double-1>",open_game)
        tree.bind("<Return>",open_game)
        self.actions(p,[("Open profile",open_game,False),("Open FPS overlay",lambda:self.page("osd"),False)])
        if self.prefs.values["portable_roots"]:
            p=self.section("FOLDERS / OPT IN","Selected folders")
            for path in self.prefs.values["portable_roots"]:
                readable(p,path).pack(anchor="w")
    def scan(self):
        roots=[Path(v) for v in self.prefs.values["portable_roots"]]
        self.scan_text="Scanning local metadata…"
        self.notice(self.scan_text)
        def done(games):
            self.games=games
            self.scan_text=Message("{games} games found · {folders} selected folders",games=len(games),folders=len(roots))
            self.notice(self.scan_text)
            self.rerender("games")
        self.job("games",lambda:discover(roots,include_launchers=True),done)
    def add_folder(self):
        v=filedialog.askdirectory(parent=self.root,title=self.tr("Choose a game or library folder"),mustexist=True)
        if not v:
            return
        arr=self.prefs.values["portable_roots"]
        if v not in arr:
            if len(arr)>=16:
                return self.error("The limit is 16 additional folders.")
            arr.append(v)
            try:
                self.prefs.save()
            except OSError as e:
                return self.error(e)
        self.scan()
    def forget_folders(self):
        if not self.prefs.values["portable_roots"]:
            return self.notice("No additional folders are saved.")
        if not messagebox.askyesno(self.tr("Forget selected folders?"),self.tr("Only FramePreset's list will be cleared. Games and files are left untouched."),parent=self.root):
            return
        self.prefs.values["portable_roots"]=[]
        try:
            self.prefs.save()
        except OSError as e:
            return self.error(e)
        self.scan()
    def open_demo(self,engine):
        try:
            root,path,kind,gid=self.service.create_demo(engine)
            self.target=(root,path,kind,gid,Message("Sample profile · {engine}",engine="Unreal" if kind=="unreal" else "Unity"))
            self.prepared=None
            self.page("tuning")
            self.notice("This sample file is separate from all installed games.")
        except (ValueError,OSError) as e:
            self.error(e)
    def inspect_config_file(self):
        path=filedialog.askopenfilename(parent=self.root,title=self.tr("Open a file in read-only mode"),filetypes=[(self.tr("Configuration files"),"*.ini *.cfg *.config *.json *.xml *.yaml *.yml"),(self.tr("All files"),"*")])
        if not path:
            return
        try:
            from .configs import inspect_file
            text=inspect_file(Path(path),self.tr)
        except (ValueError,OSError) as e:
            return self.error(e)
        w=tk.Toplevel(self.root)
        w.title(self.tr("FramePreset · file inspector"))
        w.configure(bg=PANEL)
        w.geometry("720x470")
        caption(w,self.tr("READ ONLY / {name}",name=Path(path).name)).pack(anchor="w",padx=16,pady=12)
        textview(w,text,height=14).pack(fill="both",expand=True,padx=16,pady=8)
        button(w,self.tr("Close"),w.destroy).pack(anchor="e",padx=16,pady=10)
    def page_tuning(self):
        if not self.target:
            p=self.section("SELECT / PROFILE","Select a profile","Choose a supported game from your library or open a sample profile to try previews and backups without changing any game.")
            self.actions(p,[("Game library",lambda:self.page("games"),True),("Unreal sample",lambda:self.open_demo("unreal"),False),("Unity sample",lambda:self.open_demo("unity"),False)])
            p=self.section("VIEW / INSPECTOR","Inspect another configuration","Inspection never grants write access. Unknown or protected titles remain read-only.")
            self.actions(p,[("Inspect file",self.inspect_config_file,False)])
            return
        root,path,engine,gid,name=self.target
        info=self.service.inspect(root,path,engine,gid)
        p=self.section("TARGET / APPROVED PATH",self.tr(name) if isinstance(name,Message) else name,str(path),translate_data=False)
        self.actions(p,[("Switch profile",self.clear_target,False),("Inspect file",self.inspect_config_file,False)])
        if not info["writable"]:
            readable(p,self.tr("Read only: {reason}", reason=self.tr(info["reason"]))).pack(anchor="w")
            return
        p=self.section("EDIT / GRAPHICS","Graphics settings","FPS changes need to be measured. Close the game before applying a change.")
        if info["presets"]:
            row=frame(p)
            row.pack(fill="x",pady=(6,9))
            for k in info["presets"]:
                button(row,self.tr(PRESETS.get(k,k)),lambda n=k:self.preview_config(n,None)).pack(side="left",padx=(0,5))
        limits=info["limits"]
        keys=list(limits)
        if keys:
            editrow=frame(p)
            editrow.pack(fill="x")
            key=tk.StringVar(value=keys[0])
            desired=tk.StringVar()
            hint=readable(p,"")
            cb=select(editrow,key,keys,26)
            cb.pack(side="left",padx=(0,8))
            spin=tk.Spinbox(editrow,textvariable=desired,width=7,relief="flat",bd=0,background=RAISED,foreground=TEXT,insertbackground=TEXT,buttonbackground=LINE,font=(MONO,12))
            spin.pack(side="left",ipady=4)
            def sync(*_):
                k=key.get()
                lo,hi=limits[k]
                v=info["keys"].get(k)
                spin.configure(from_=lo,to=hi)
                desired.set(str(v if v is not None else lo))
                hint.configure(text=self.tr("{description} Allowed range: {minimum}–{maximum}. Current: {current}.", description=self.tr(EXPLAIN.get(k,"Engine quality setting.")), minimum=lo, maximum=hi, current=v if v is not None else self.tr("Not set")))
            def manual():
                try:
                    v=int(desired.get())
                except ValueError:
                    return self.error("Enter a whole number within the allowed range.")
                self.preview_config(None,{key.get():v})
            button(editrow,self.tr("Preview"),manual).pack(side="left",padx=8)
            cb.bind("<<ComboboxSelected>>",sync)
            sync()
            hint.pack(anchor="w",pady=(7,1))
        if self.prepared:
            plan=self.prepared
            p=self.section("REVIEW / DIFF","Review changes")
            textview(p,plan.diff or self.tr("Values already match; nothing needs to be written."),height=min(12,max(3,len(plan.diff.splitlines())))).pack(fill="x",pady=8)
            if plan.changed:
                self.actions(p,[("Back up and apply",self.commit_config,True),("Cancel",self.cancel_config,False)])
    def clear_target(self):
        self.target=None
        self.prepared=None
        self.page("tuning")
    def cancel_config(self):
        self.prepared=None
        self.page("tuning")
        self.notice("Preview discarded. The file was not changed.")
    def preview_config(self,preset,edits):
        try:
            root,path,engine,gid,name=self.target
            self.prepared=self.service.preview(root,path,engine,gid,preset=preset,edits=edits)
            self.page("tuning")
            self.root.after_idle(lambda:self.sc.yview_moveto(1))
        except (OSError,ValueError) as e:
            self.error(e)
    def commit_config(self):
        plan=self.prepared
        if not plan or not plan.changed:
            return
        if not messagebox.askyesno(self.tr("Apply changes?"),self.tr("Back up and modify only this file?")+"\n\n"+str(plan.config),parent=self.root):
            return
        try:
            self.service.apply(plan)
            self.prepared=None
            self.page("tuning")
            self.notice("Changes saved. The original file is available under Backup history.")
        except (ValueError,OSError) as e:
            self.error(e)
    def page_backups(self):
        p=self.section("SAFEGUARD / LEDGER","Your backups","Close the game and any editors before restoring. FramePreset checks the file against the saved edit and stops if it detects a conflict.")
        try:
            rows=self.service.list_backups()
        except (ValueError,OSError) as e:
            readable(p,self.tr(exception_text(e))).pack()
            return
        if not rows:
            readable(p,self.tr("No backups yet. FramePreset saves the original before the first confirmed edit.")).pack(anchor="w",pady=10)
            return
        tree=ttk.Treeview(p,columns=("time","profile","file","state"),show="headings",height=min(9,max(3,len(rows))))
        for k,name,width in [("time","Date (UTC)",155),("profile","Profile",90),("file","File",175),("state","State",110)]:
            tree.heading(k,text=self.tr(name))
            tree.column(k,width=width,minwidth=60)
        tree.pack(fill="x",pady=8)
        for i,r in enumerate(rows):
            tree.insert("","end",iid=str(i),values=(r["created"][:19].replace("T"," "),r["game_id"],Path(r["path"]).name,self.tr("Restored" if r.get("restored") else "Saved")))
        details=readable(p,self.tr("Select an entry."))
        details.pack(anchor="w")
        def row():
            ids=tree.selection()
            return rows[int(ids[0])] if ids else None
        def view(e=None):
            d=row()
            if d:
                details.configure(text=str(d["path"])+"\n"+self.tr("Original SHA-256: {digest}",digest=d["before_sha256"]))
        tree.bind("<<TreeviewSelect>>",view)
        def rollback(mode):
            d=row()
            if mode!="all" and not d:
                return self.notice("Select a backup.")
            prompt=self.tr("Restore the original bytes of this file?" if mode=="one" else "Undo all outstanding file changes for this profile?" if mode=="game" else "Undo all outstanding file changes made by FramePreset?") + "\n" + self.tr("Close the game first.")
            if not messagebox.askyesno(self.tr("Confirm rollback"),prompt,parent=self.root):
                return
            try:
                if mode=="one":
                    self.service.restore(d["id"])
                    n=1
                else:
                    n=self.service.restore_all(d["game_id"] if mode=="game" else None)
                self.page("backups")
                self.notice(Message("Entries restored: {count}.", count=n))
            except (OSError,ValueError) as e:
                self.error(e)
        self.actions(p,[("Restore entry",lambda:rollback("one"),True),("Restore profile",lambda:rollback("game"),False),("Restore all",lambda:rollback("all"),False)])
    def _request_power_elevation(self, operation, target=None):
        """Show a freshly read plan pair before invoking the one-purpose Windows broker."""
        if "power-approval" in self.jobs or "power-elevation" in self.jobs:
            return self.notice("A power plan request is already in progress.")
        def get_preview():
            return (self.power.preview_elevated_change(target) if operation=="change"
                    else self.power.preview_elevated_restore())
        def ask(preview):
            if self.closing:
                return
            prompt=self.tr(
                "Current plan: {source} ({source_id})\nRequested plan: {target} ({target_id})\nThe Windows administrator request applies only to this switch. FramePreset is not relaunched as administrator.",
                source=preview.source_label,source_id=preview.source,target=preview.target_label,target_id=preview.target,
            )
            if not messagebox.askyesno(self.tr("Request administrator approval?"),prompt,parent=self.root):
                return
            def change():
                try:
                    self.power.apply_elevated(preview,confirmed=True)
                except (ValueError,OSError,RuntimeError) as err:
                    return err
                return None
            def done(err):
                self.rerender("power")
                if err is not None:
                    self.error(err)
                else:
                    self.notice("Windows confirmed the requested power plan.")
                    def refreshed(value):
                        self.power_rows,self.power_current=value
                        self.rerender("power")
                    self.job("power",lambda:(self.power.plans(),self.power.active()),refreshed)
            self.job("power-elevation",change,done)
        self.job("power-approval",get_preview,ask)

    def page_power(self):
        p=self.section("POWER / SESSION","Windows power plans","FramePreset tries to restore the previous plan on normal exit without requesting administrator access. Use the recovery journal if Windows cannot restore it. Higher performance can increase heat and battery use.")
        def read():
            self.notice("Reading installed power plans…")
            def done(value):
                self.power_rows,self.power_current=value
                self.rerender("power")
                self.notice("Power plans updated.")
            self.job("power",lambda:(self.power.plans(),self.power.active()),done)
        self.actions(p,[("Read power plans",read,False)])
        if self.power_rows:
            names={f"{v}  ·  {k[:8]}":k for k,v in self.power_rows.items()}
            value=tk.StringVar(value=next((n for n,k in names.items() if k==self.power_current),next(iter(names))))
            cb=select(p,value,tuple(names),45)
            cb.pack(anchor="w",pady=10)
            def switch():
                after=names[value.get()]
                if not messagebox.askyesno(self.tr("Switch Windows power plan?"),self.tr("New plan: {plan}\nRestore the previous plan here or on normal exit.",plan=value.get()),parent=self.root):
                    return
                try:
                    self.power.change(after)
                    read()
                except (ValueError,OSError,RuntimeError) as e:
                    self.error(e)
            self.actions(p,[("Use temporarily",switch,True)])
            if os.name=="nt" and self.power_current in STANDARD_SCHEMES:
                self.actions(p,[("Request administrator approval",lambda:self._request_power_elevation("change",names[value.get()]),False)])
                readable(p,self.tr("Use the standard switch first. Administrator approval is optional and is limited to installed Windows stock plans.")).pack(anchor="w",pady=4)
        try:
            pending=self.power.pending()
        except (OSError,ValueError,RuntimeError) as e:
            pending=None
            readable(p,self.tr(exception_text(e))).pack(anchor="w")
        if pending:
            p=self.section("RESTORE / JOURNAL","Power recovery journal","If another app changed the plan, FramePreset stops rather than overriding your choice.")
            def restore():
                if not messagebox.askyesno(self.tr("Restore previous power plan?"),self.tr("Switch Windows back to the saved plan?"),parent=self.root):
                    return
                try:
                    self.power.restore()
                    self.page("power")
                    read()
                except (ValueError,OSError,RuntimeError) as e:
                    self.error(e)
            def forget():
                if "power-elevation" in self.jobs or "power-approval" in self.jobs:
                    return self.notice("A power plan request is already in progress.")
                prompt=(UNCONFIRMED if pending.get("elevation_pending") else
                        "Keep the current Windows plan and discard only FramePreset's journal?")
                if messagebox.askyesno(self.tr("Discard recovery entry?"),self.tr(prompt),parent=self.root):
                    try:
                        self.power.forget()
                        self.page("power")
                    except (ValueError,OSError,RuntimeError) as err:
                        self.error(err)
            if pending.get("elevation_pending"):
                readable(p,self.tr(UNCONFIRMED)).pack(anchor="w",pady=4)
                self.actions(p,[("Discard entry",forget,False)])
            else:
                self.actions(p,[("Restore plan",restore,True),("Discard entry",forget,False)])
                if os.name=="nt" and pending["before"] in STANDARD_SCHEMES and pending["after"] in STANDARD_SCHEMES:
                    self.actions(p,[("Restore with administrator approval",lambda:self._request_power_elevation("restore"),False)])
        self.page_priority_controls()
        self.section("POLICY / SAFE DEFAULTS","No system cleanup tweaks","FramePreset does not stop services or browsers, purge standby memory or shader caches, or change driver settings. Only an explicitly approved Windows power plan command can request elevation.")
