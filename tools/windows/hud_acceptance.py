"""Native foreground/one-click HUD check for a disposable Windows desktop.

This uses FramePreset's source desktop entry and real Windows foreground APIs.
The two application windows belong to separate inert Tk fixture processes. This
does not run PresentMon, change settings outside an owned temporary directory,
or exercise a real game. Exit 77 means a required desktop/focus prerequisite was
not available. Do not count it as a pass.
"""
from __future__ import annotations

import argparse
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import traceback


SKIP = 77
_TIMEOUT = 8.0


class NoDesktop(RuntimeError):
    """The desktop did not permit a meaningful foreground test."""


def checked(condition: bool, message: str) -> None:
    if not condition:
        raise AssertionError(message)


def write_json(path: Path, value: object) -> None:
    temp = path.with_suffix(".tmp")
    with temp.open("x", encoding="utf-8", newline="\n") as out:
        json.dump(value, out, ensure_ascii=True, indent=2)
        out.write("\n")
    os.replace(temp, path)


def read_json(path: Path) -> dict:
    with path.open(encoding="utf-8") as src:
        result = json.loads(src.read(8193))
    if type(result) is not dict:
        raise ValueError(f"Bad fixture JSON: {path.name}")
    return result


class Windows:
    def __init__(self) -> None:
        self.user = ctypes.WinDLL("user32", use_last_error=True)
        self.kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        self.fg = self._proc(self.user, "GetForegroundWindow", wintypes.HWND)
        self.pid = self._proc(
            self.user, "GetWindowThreadProcessId", wintypes.DWORD, wintypes.HWND,
            ctypes.POINTER(wintypes.DWORD),
        )
        self.ancestor = self._proc(self.user, "GetAncestor", wintypes.HWND, wintypes.HWND, wintypes.UINT)
        self.visible = self._proc(self.user, "IsWindowVisible", wintypes.BOOL, wintypes.HWND)
        self.activate = self._proc(self.user, "SetForegroundWindow", wintypes.BOOL, wintypes.HWND)
        self.grant = self._proc(self.user, "AllowSetForegroundWindow", wintypes.BOOL, wintypes.DWORD)
        self.input_desk = self._proc(
            self.user, "OpenInputDesktop", wintypes.HANDLE, wintypes.DWORD, wintypes.BOOL, wintypes.DWORD,
        )
        self.close_desk = self._proc(self.user, "CloseDesktop", wintypes.BOOL, wintypes.HANDLE)
        self.thread_desk = self._proc(self.user, "GetThreadDesktop", wintypes.HANDLE, wintypes.DWORD)
        self.thread_id = self._proc(self.kernel, "GetCurrentThreadId", wintypes.DWORD)
        self.info = self._proc(
            self.user, "GetUserObjectInformationW", wintypes.BOOL, wintypes.HANDLE,
            ctypes.c_int, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(wintypes.DWORD),
        )

    @staticmethod
    def _proc(dll, name, result, *args):
        f = getattr(dll, name)
        f.restype, f.argtypes = result, args
        return f

    def window_pid(self, hwnd: int | None) -> int:
        value = wintypes.DWORD()
        if hwnd:
            self.pid(hwnd, ctypes.byref(value))
        return value.value

    def foreground(self) -> tuple[int, int]:
        hwnd = int(self.fg() or 0)
        return hwnd, self.window_pid(hwnd)

    def root_window(self, tkinter_id: int) -> int:
        return int(self.ancestor(tkinter_id, 2) or tkinter_id)

    def _desktop_name(self, handle) -> str:
        value = ctypes.create_unicode_buffer(256)
        size = wintypes.DWORD()
        if handle and self.info(handle, 2, value, ctypes.sizeof(value), ctypes.byref(size)):
            return value.value
        return ""

    def require_input(self) -> None:
        # DESKTOP_READOBJECTS only. This check never switches an OS desktop.
        handle = self.input_desk(0, False, 0x0001)
        if not handle:
            raise NoDesktop("Windows did not provide an accessible input desktop.")
        try:
            expected = self._desktop_name(handle)
            actual = self._desktop_name(self.thread_desk(self.thread_id()))
            if not expected or actual.casefold() != expected.casefold():
                raise NoDesktop("The process is not on the active input desktop.")
        finally:
            self.close_desk(handle)
        # A newly started interactive desktop can report no foreground HWND
        # until the application maps. The actual focus gate runs after that.


def fixture(directory: Path, number: int) -> int:
    import tkinter as tk

    api = Windows()
    root = tk.Tk()
    root.title(f"FramePreset acceptance fixture {number}")
    root.geometry(f"900x620+{35+number*32}+{28+number*18}")
    tk.Label(root, text=f"FramePreset acceptance fixture {number}", font=("Segoe UI", 26)).pack(
        expand=True, fill="both",
    )
    root.update()
    hwnd = api.root_window(root.winfo_id())
    checked(api.window_pid(hwnd) == os.getpid() and api.visible(hwnd), "Fixture is not a visible owned window.")
    write_json(directory / "ready.json", {"hwnd": hwnd, "pid": os.getpid()})
    last = -1

    def poll() -> None:
        nonlocal last
        request = directory / "command.json"
        if request.is_file():
            item = read_json(request)
            seq = item.get("seq")
            if type(seq) is int and seq > last:
                last = seq
                op = item.get("op")
                if op == "grant":
                    pid = item.get("pid")
                    checked(type(pid) is int and 0 < pid < 0xffffffff, "Invalid owned next-fixture PID.")
                    success = bool(api.grant(pid))
                elif op == "activate":
                    success = bool(api.activate(hwnd))
                elif op == "quit":
                    root.destroy()
                    return
                else:
                    raise RuntimeError("Unknown fixture command.")
                write_json(directory / f"response-{seq}.json", {"ok": success})
        root.after(30, poll)

    root.after(30, poll)
    root.mainloop()
    return 0


def wait_for(root, condition, message: str, *, transient: bool = False):
    until = time.monotonic() + _TIMEOUT
    while time.monotonic() < until:
        root.update()
        value = condition()
        if value:
            return value
        time.sleep(0.03)
    if transient:
        raise NoDesktop(message)
    raise AssertionError(message)


class Fixture:
    def __init__(self, base: Path, number: int) -> None:
        self.directory = base / f"fixture-{number}"
        self.directory.mkdir()
        self.seq = 0
        # The Windows venv launcher spawns a second process. Start the same
        # pinned base interpreter directly so Popen.pid is the GUI owner PID.
        self.executable = Path(getattr(sys, "_base_executable", sys.executable)).resolve()
        checked(self.executable.is_absolute() and self.executable.is_file(),
                "Could not resolve the pinned base Python for the synthetic process.")
        with (self.directory / "fixture.log").open("xb") as log:
            self.process = subprocess.Popen(
                [str(self.executable), "-E", "-s", "-B", str(Path(__file__).resolve()),
                 "--fixture", str(self.directory), "--number", str(number)],
                stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
                cwd=self.directory, creationflags=subprocess.CREATE_NO_WINDOW,
            )
        self.pid = self.process.pid
        self.hwnd = 0

    def ready(self, root, api: Windows) -> None:
        def outcome():
            path = self.directory / "ready.json"
            if self.process.poll() is not None:
                raise RuntimeError("A synthetic GUI process exited before mapping its window.")
            return read_json(path) if path.is_file() else None
        values = wait_for(root, outcome, "A synthetic GUI process did not map its window.")
        self.hwnd = values["hwnd"]
        checked(values["pid"] == self.pid and api.window_pid(self.hwnd) == self.pid and api.visible(self.hwnd),
                "Synthetic window identity does not match the launched child process.")

    def tell(self, root, mode: str, *, pid: int | None = None) -> bool:
        self.seq += 1
        write_json(self.directory / "command.json", {"seq": self.seq, "op": mode, "pid": pid})
        if mode == "quit":
            return True

        def response():
            path = self.directory / f"response-{self.seq}.json"
            if self.process.poll() is not None:
                raise RuntimeError("A synthetic GUI process exited during the foreground test.")
            return read_json(path) if path.is_file() else None
        return bool(wait_for(root, response, "The synthetic GUI process did not answer.")["ok"])

    def close(self, root) -> None:
        if self.process.poll() is not None:
            return
        try:
            self.tell(root, "quit")
            self.process.wait(timeout=2)
        except (OSError, RuntimeError, subprocess.TimeoutExpired):
            self.process.terminate()
            try:
                self.process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait(timeout=3)


class Flow:
    def __init__(self, app, directory: Path, api: Windows) -> None:
        self.app, self.root, self.directory, self.api = app, app.root, directory, api
        self.report: dict = {"status": "failed", "mode": "native Win32 source-entry acceptance"}
        self.fixtures: list[Fixture] = []
        self.focused: Fixture | None = None

    def activate(self, fixture: Fixture) -> None:
        # Grant only to next known child, using whichever owned window actually
        # holds foreground rights. No thread attachment or fake input.
        current_window, current_pid = self.api.foreground()
        if self.focused and (current_window, current_pid) == (self.focused.hwnd, self.focused.pid):
            self.focused.tell(self.root, "grant", pid=fixture.pid)
        elif current_pid == os.getpid():
            self.api.grant(fixture.pid)
        fixture.tell(self.root, "activate")
        wait_for(
            self.root, lambda: self.api.foreground() == (fixture.hwnd, fixture.pid),
            "Windows focus policy did not activate an owned synthetic window.",
            transient=True,
        )
        self.focused = fixture

    def target_pid(self) -> int | None:
        target = self.app.auto_capture.target
        return getattr(target, "pid", None)

    def click_hud(self, caption: str) -> str:
        self.app.page("osd")
        self.root.update()
        control = self.app.page_widgets.get("overlay_toggle")
        checked(control is not None and control.cget("text") == self.app.tr(caption),
                "The production Start/Stop overlay button was not available.")
        control.invoke()
        return "production button widget"

    def run(self) -> None:
        app, root, api = self.app, self.root, self.api
        try:
            root.update()
            own = api.root_window(root.winfo_id())
            api.activate(own)
            wait_for(root, lambda: api.foreground() == (own, os.getpid()),
                     "FramePreset could not own foreground on this desktop.", transient=True)
            checked(not app.prefs.values["presentmon_path"], "An existing collector path leaked into the test.")
            checked(not getattr(app.auto_capture, "_allow_provider", True),
                    "The QA instance did not explicitly disable provider discovery.")
            self.report["start_mode"] = self.click_hud("Start overlay")
            wait_for(root, lambda: app.auto_hud_active, "One-click HUD did not enter active state.")
            wait_for(root, lambda: app.overlay.window is not None and app.overlay.window.winfo_viewable(),
                     "One-click HUD did not map before any test game window was started.")
            checked(app.auto_capture.snapshot().fps is None, "Invented an FPS sample with no game or provider.")
            checked(self.target_pid() is None, "The application's own PIDs must not become the target.")
            self.report["started_without_game_or_provider"] = True

            for number in (1, 2):
                helper = Fixture(self.directory, number)
                self.fixtures.append(helper)
                helper.ready(root, api)
                self.activate(helper)
                wait_for(root, lambda: self.target_pid() == helper.pid,
                         f"Real foreground sample did not target fixture {number}.")
                checked(app.auto_capture.snapshot().fps is None, "Invented an FPS sample without a provider.")
                detected = app.auto_capture.target
                checked(detected is not None and detected.identity[0] == helper.pid and detected.created > 0,
                        "The production capture did not retain the owned PID/creation identity.")
                checked(detected.exe is not None and detected.exe.casefold() == helper.executable.name.casefold(),
                        "The foreground executable was not the actual synthetic child executable.")
                self.report.setdefault("observed_synthetic_pids", []).append(helper.pid)
            checked(self.fixtures[0].pid != self.fixtures[1].pid, "Foreground fixtures unexpectedly share a PID.")

            worker = getattr(app.auto_capture, "_worker", None)
            checked(worker is not None and worker.is_alive(), "The real foreground watcher was not running.")
            self.report["stop_mode"] = self.click_hud("Stop overlay")
            wait_for(root, lambda: not app.auto_hud_active, "Stop did not leave active HUD state.")
            wait_for(root, lambda: self.target_pid() is None, "Stop did not clear the tracked PID.")
            wait_for(root, lambda: not worker.is_alive(), "The production Stop action left the watcher running.")
            checked(app.auto_capture.snapshot().fps is None, "Stop left an unexpected FPS sample.")
            checked(app.overlay.window is None or not app.overlay.window.winfo_viewable(),
                    "Stop left the overlay visible.")
            self.report.update(status="passed", stopped_cleanly=True, presentmon_launched=False)
        except NoDesktop as exc:
            self.report.update(status="skipped", reason=str(exc))
        except Exception as exc:
            self.report.update(status="failed", reason=str(exc) or type(exc).__name__)
        finally:
            for helper in reversed(self.fixtures):
                try:
                    helper.close(root)
                except (OSError, RuntimeError, subprocess.TimeoutExpired) as exc:
                    self.report.update(status="failed", reason="Could not stop the synthetic test process.",
                                       detail=type(exc).__name__)
            try:
                app.close()
            except Exception:
                self.report.update(status="failed", reason="The application did not close cleanly.")
                try:
                    root.destroy()
                except Exception:
                    pass


def run_acceptance(source: Path, report: Path) -> int:
    if sys.platform != "win32":
        write_json(report, {"status": "skipped", "reason": "The check requires native Windows."})
        return SKIP

    api = Windows()
    try:
        api.require_input()
    except NoDesktop as error:
        write_json(report, {"status": "skipped", "reason": str(error)})
        return SKIP

    from unittest.mock import patch
    sys.path.insert(0, str(source))
    from aethertune.__main__ import main as launch
    import aethertune.ui as ui
    from aethertune.telemetry import PresentMonCapture

    outcome: dict = {"status": "failed", "reason": "Desktop entry did not execute the acceptance flow."}
    with tempfile.TemporaryDirectory(prefix="FramePreset-HUD-QA-", dir=report.parent) as temp:
        directory = Path(temp)
        original = ui.App

        class AcceptanceApp(original):
            def __init__(self, root, *_args, **_kwargs):
                super().__init__(root, directory / "state", qa=True)
                root.after(90, start_flow, self)

        def start_flow(app):
            test = Flow(app, directory, api)
            test.run()
            outcome.clear()
            outcome.update(test.report)

        capture_attempts: list[bool] = []

        def refuse_capture(*_args, **_kwargs):
            capture_attempts.append(True)
            raise RuntimeError("The no-provider HUD test must not start PresentMon.")

        try:
            with patch.object(ui, "App", AcceptanceApp), patch.object(PresentMonCapture, "start", refuse_capture):
                rc = launch([])
            if rc is not None and rc != 0 and outcome["status"] != "skipped":
                outcome.update(status="failed", reason=f"Source desktop entry exited with code {rc}.")
            if capture_attempts:
                outcome.update(status="failed", reason="The no-provider app attempted an external capture.")
        except Exception:
            outcome.update(status="failed", reason=traceback.format_exc(limit=5))
    write_json(report, outcome)
    return 0 if outcome["status"] == "passed" else SKIP if outcome["status"] == "skipped" else 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, help="reviewed FramePreset project root")
    parser.add_argument("--report", type=Path, help="new report file in an existing test directory")
    parser.add_argument("--fixture", type=Path, help=argparse.SUPPRESS)
    parser.add_argument("--number", type=int, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.fixture is not None:
        if sys.platform != "win32" or args.number not in (1, 2):
            parser.error("This fixture needs Windows and a fixture number of 1 or 2.")
        return fixture(args.fixture, args.number)
    if args.source is None or args.report is None:
        parser.error("--source and --report are required.")
    source = args.source.resolve()
    report = args.report.resolve()
    if not (source / "aethertune" / "__main__.py").is_file() or report.exists() or not report.parent.is_dir():
        parser.error("Use a source root and a new report file in an existing directory.")
    return run_acceptance(source, report)


if __name__ == "__main__":
    raise SystemExit(main())
