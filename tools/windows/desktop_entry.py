"""FramePreset's frozen desktop entry and a hermetic native build check."""
from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import sys
import tempfile
import traceback

from aethertune import __version__
from aethertune.__main__ import main


def _native_smoke(result_path: Path) -> int:
    if sys.platform != "win32" or not getattr(sys, "frozen", False):
        raise SystemExit("Native smoke is available only in the frozen Windows application.")
    if not result_path.is_absolute() or not result_path.parent.is_dir():
        raise SystemExit("Give an absolute result path in an existing test directory.")
    report = {"program": "FramePreset", "version": __version__, "platform": sys.platform,
              "native_window": False, "frozen": True}
    rc = 1
    try:
        from tkinter import Tk
        from aethertune.ui import App, NAV
        with tempfile.TemporaryDirectory(prefix="FramePreset-native-", dir=result_path.parent) as temp:
            root = Tk()
            app = None
            try:
                root.withdraw()
                app = App(root, Path(temp), qa=True)
                root.deiconify()
                root.update()
                assert root.winfo_ismapped()
                report["tk_patchlevel"] = str(root.tk.call("package", "provide", "Tk"))
                report["native_window"] = True
                visited = []
                for key, *_ in NAV:
                    app.page(key)
                    root.update()
                    assert app.active == key
                    visited.append(key)
                report["pages"] = visited
                app.open_demo("unreal")
                path = app.target[1]
                before = hashlib.sha256(path.read_bytes()).hexdigest()
                app.preview_config("max_fps", None)
                assert app.prepared.changed
                assert hashlib.sha256(path.read_bytes()).hexdigest() == before
                report["sample_preview_unchanged"] = True
                locale_dir = Path(__import__("aethertune").__file__).with_name("locales")
                if locale_dir.is_dir():
                    report["bundled_locale_files"] = sorted(p.name for p in locale_dir.glob("*.json"))
                report["status"] = "passed"
                rc = 0
            finally:
                if app is None:
                    root.destroy()
                else:
                    app.close()
    except Exception:
        report["status"] = "failed"
        report["error"] = traceback.format_exc()
    with result_path.open("x", encoding="utf-8") as out:
        json.dump(report, out, ensure_ascii=True, indent=2)
        out.write("\n")
    return rc


def _hold_desktop_mutex():
    """Let Setup ask the user to close FramePreset before an upgrade."""
    import ctypes
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateMutexW
    create.argtypes = (ctypes.c_void_p, wintypes.BOOL, wintypes.LPCWSTR)
    create.restype = wintypes.HANDLE
    # Keep the handle alive for the process lifetime. This is not a
    # single-instance gate; the installer uses it only as an in-use signal.
    handle = create(None, False, r"Local\FramePresetDesktopMutex")
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    return handle


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--native-smoke":
        raise SystemExit(_native_smoke(Path(sys.argv[2])))
    if getattr(sys, "frozen", False):
        _desktop_mutex = _hold_desktop_mutex()
        # A windowed Windows bootloader has no console streams. Keep normal GUI
        # launch independent of whatever console settings the parent process used.
        for stream in ("stdin", "stdout", "stderr"):
            if getattr(sys, stream) is None:
                open_flags = "r" if stream == "stdin" else "w"
                setattr(sys, stream, open(os.devnull, open_flags, encoding="utf-8"))
    raise SystemExit(main())
