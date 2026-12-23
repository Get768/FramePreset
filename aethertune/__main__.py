"""Launch with python -m aethertune. CLI diagnostics never scan or change a game."""
from __future__ import annotations
import argparse, json, os, sys
from pathlib import Path
from . import __version__

def diagnose():
    import tkinter
    result={"program":"FramePreset","version":__version__,"python":sys.version.split()[0],"platform":sys.platform,
            "tk":str(tkinter.TkVersion),"windows_platform":os.name=="nt","core_imports":"ok"}
    from . import ui, games, configs, hardware, telemetry, power
    print(json.dumps(result,ensure_ascii=True,sort_keys=True))
    return 0

def main(argv=None):
    ap=argparse.ArgumentParser(prog="FramePreset",description="Offline graphics profiles and a Windows FPS overlay.")
    ap.add_argument("--version",action="version",version="FramePreset "+__version__)
    ap.add_argument("--diagnose",action="store_true",help="read-only environment and import check")
    ap.add_argument("--gui-smoke",action="store_true",help="briefly open the desktop window and test languages in a temporary directory")
    ap.add_argument("--analyze-csv",metavar="TRACE.CSV",type=Path,help="print a local PresentMon v1 recording summary without opening the GUI")
    ap.add_argument("--pid",type=int,help="optional PID filter for CSV analysis")
    args=ap.parse_args(argv)
    if sum((args.diagnose, args.gui_smoke, args.analyze_csv is not None))>1:
        ap.error("select only one diagnostic mode")
    if args.pid is not None and not args.analyze_csv:
        ap.error("--pid is only meaningful with --analyze-csv")
    if args.diagnose:
        return diagnose()
    if args.analyze_csv:
        import dataclasses
        from .telemetry import analyze_csv,TelemetryError
        try:
            summary=dataclasses.asdict(analyze_csv(args.analyze_csv,args.pid))
        except (TelemetryError,OSError) as exc:
            print(str(exc),file=sys.stderr)
            return 2
        summary.pop("history_ms",None)
        print(json.dumps(summary,ensure_ascii=True))
        return 0
    if os.name=="nt":
        import ctypes
        try:
            ctypes.windll.user32.SetProcessDPIAware()
        except (OSError,AttributeError):
            pass
    import tkinter as tk
    from .ui import App
    from .state import state_dir
    try:
        root=tk.Tk()
    except tk.TclError as e:
        if sys.stderr is not None:
            print("FramePreset: GUI unavailable: "+str(e),file=sys.stderr)
        return 2
    if args.gui_smoke:
        from .gui_smoke import run
        try:
            run(root)
        except (OSError, RuntimeError, tk.TclError) as e:
            if sys.stderr is not None:
                print("FramePreset: GUI smoke test failed: "+str(e),file=sys.stderr)
            return 3
        if sys.stdout is not None:
            print("FramePreset: GUI smoke test passed")
        return 0
    App(root,state_dir())
    root.mainloop()
    return 0
if __name__=="__main__":
    raise SystemExit(main())
