"""Display-backed integration check; all mutations are confined to TemporaryDirectory."""
import argparse, csv, os, sys, tempfile
from pathlib import Path
from unittest.mock import patch
ROOT=Path(__file__).resolve().parents[1];sys.path.insert(0,str(ROOT))
from aethertune.ui import App,NAV
from aethertune.telemetry import analyze_csv
import tkinter as tk

def check(screenshot=None):
 with tempfile.TemporaryDirectory(prefix="framepreset-ui-") as temp:
    root=tk.Tk(); root.geometry("1180x800+0+0"); app=App(root,Path(temp),qa=True)
    root.geometry("1180x800+0+0");root.update()
    visited=[]
    try:
        for key,_,_ in NAV:
            app.page(key);root.update_idletasks();visited.append(key)
            assert app.active==key and app.content.winfo_width()>350
        app.open_demo("unreal"); target=app.target[1]; orig=target.read_bytes()
        app.preview_config("max_fps",None);root.update();assert app.prepared and app.prepared.changed
        if screenshot:
            import subprocess
            subprocess.run(["import","-window",str(root.winfo_id()),str(Path(screenshot).resolve())],check=True,timeout=10)
        with patch("aethertune.workbench.messagebox.askyesno",return_value=False):
            app.commit_config()
        assert target.read_bytes()==orig
        with patch("aethertune.workbench.messagebox.askyesno",return_value=True):
            app.commit_config()
        assert target.read_bytes()!=orig
        records=app.service.list_backups();assert len(records)==1;app.page("backups")
        app.service.restore(records[0]["id"]);assert target.read_bytes()==orig
        app.open_demo("unity"); root.update(); assert app.target[1].exists()
        app.preview_config(None,{"job-worker-count":1})
        app.page("osd");root.update()
        app.overlay.open();app.overlay.draw(app.capture.snapshot(),{});root.update()
        assert app.overlay.window.winfo_viewable();app.overlay.close()
        app._overview_tab("detail");root.update();app._overview_tab("summary")
        print("GUI PASS: "+", ".join(visited)+"; cancel/apply/restore, Unity, external OSD preview")
    finally:app.close()
if __name__=="__main__":
 p=argparse.ArgumentParser();p.add_argument("--screenshot");check(p.parse_args().screenshot)
