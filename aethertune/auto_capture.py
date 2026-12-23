"""Opt-in foreground following for the external FramePreset HUD."""
from __future__ import annotations

from dataclasses import dataclass
import ctypes
from ctypes import wintypes
from functools import lru_cache
import ntpath
import os
from pathlib import Path
import threading
import time

from .telemetry import Snapshot, TelemetryError, _read_verified

PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
_SYSTEM_WINDOW_CLASSES = frozenset({
    'progman', 'workerw', 'shell_traywnd', 'shell_secondarytraywnd',
    'multitaskingviewframe', 'taskswitchwnd', '#32768',
})
_SYSTEM_WINDOW_PROGRAMS = frozenset({
    'shellexperiencehost.exe', 'startmenuexperiencehost.exe',
    'searchhost.exe', 'searchapp.exe', 'lockapp.exe',
})
_PROVIDER_NAMES = ('PresentMon.exe', 'PresentMon-2.6.1-x64.exe', 'PresentMon-2.3.1-x64.exe')
_POLL = .25
_SETTLE = .65
_ABSENCE_GRACE = 2.25


@dataclass(frozen=True)
class ForegroundTarget:
    pid: int
    title: str  # Local display name derived from executable basename; not the window caption.
    exe: str | None = None  # Basename only. Device paths and window text are not retained.
    created: int = 0  # Win32 creation FILETIME; the PID can be reused.
    hwnd: int = 0  # Verified foreground handle, for monitor selection only.

    @property
    def identity(self) -> tuple[int, int]:
        return self.pid, self.created


class _ForegroundApi:
    def __init__(self):
        user = ctypes.WinDLL('user32', use_last_error=True)
        core = ctypes.WinDLL('kernel32', use_last_error=True)
        hwnd, dword, boolean = wintypes.HWND, wintypes.DWORD, wintypes.BOOL
        wbuf = ctypes.POINTER(ctypes.c_wchar)
        def bind(lib, name, args, rest):
            fn = getattr(lib, name)
            fn.argtypes, fn.restype = args, rest
            return fn
        self.foreground = bind(user, 'GetForegroundWindow', [], hwnd)
        self.shell = bind(user, 'GetShellWindow', [], hwnd)
        self.desktop = bind(user, 'GetDesktopWindow', [], hwnd)
        self.visible = bind(user, 'IsWindowVisible', [hwnd], boolean)
        self.minimized = bind(user, 'IsIconic', [hwnd], boolean)
        self.get_pid = bind(user, 'GetWindowThreadProcessId', [hwnd, ctypes.POINTER(dword)], dword)
        self.class_name = bind(user, 'GetClassNameW', [hwnd, wbuf, ctypes.c_int], ctypes.c_int)
        self.open = bind(core, 'OpenProcess', [dword, boolean, dword], wintypes.HANDLE)
        self.times = bind(core, 'GetProcessTimes', [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)]*4, boolean)
        self.get_exe = bind(core, 'QueryFullProcessImageNameW', [wintypes.HANDLE, dword, wbuf, ctypes.POINTER(dword)], boolean)
        self.close = bind(core, 'CloseHandle', [wintypes.HANDLE], boolean)

    def owner(self, hwnd):
        pid = wintypes.DWORD()
        return pid.value if self.get_pid(hwnd, ctypes.byref(pid)) else 0

    def image_identity(self, pid):
        proc = self.open(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
        if not proc:
            return None
        try:
            fields = [wintypes.FILETIME() for _ in range(4)]
            if not self.times(proc, *(ctypes.byref(x) for x in fields)):
                return None
            ticks = fields[0].dwHighDateTime << 32 | fields[0].dwLowDateTime
            if not ticks:
                return None
            buf = ctypes.create_unicode_buffer(2048)
            length = wintypes.DWORD(len(buf))
            exe = ntpath.basename(buf.value) if self.get_exe(proc, 0, buf, ctypes.byref(length)) else ''
            # Path can be longer than the small metadata buffer; PID-only display is valid.
            return ticks, exe[:160] or None
        finally:
            self.close(proc)

    def kind(self, hwnd):
        buf = ctypes.create_unicode_buffer(128)
        return buf.value.casefold() if self.class_name(hwnd, buf, len(buf)) else ''


@lru_cache(maxsize=1)
def _win_api():
    return _ForegroundApi()


def _read_target(api, own_pid):
    hwnd = api.foreground()
    if not hwnd or hwnd in (api.shell(), api.desktop()) or not api.visible(hwnd) or api.minimized(hwnd):
        return None
    pid = api.owner(hwnd)
    if not pid or pid <= 4 or pid == own_pid or api.kind(hwnd) in _SYSTEM_WINDOW_CLASSES:
        return None
    details = api.image_identity(pid)
    if not details:
        return None  # Access denied or target exited. Never try additional privileges.
    created, exe = details
    if exe and exe.casefold() in _SYSTEM_WINDOW_PROGRAMS:
        return None
    if api.foreground() != hwnd or api.owner(hwnd) != pid:
        return None  # Focus or window owner changed during the metadata read.
    return ForegroundTarget(pid, exe or f'PID {pid}', exe, created, int(hwnd))


def foreground_target(*, own_pid: int | None = None) -> ForegroundTarget | None:
    """Return the ordinary foreground window owner, without collecting its title."""
    if os.name != 'nt':
        return None
    try:
        return _read_target(_win_api(), own_pid if own_pid is not None else os.getpid())
    except (AttributeError, OSError):
        return None


def _provider_paths(explicit, app_root):
    return (Path(explicit),) if explicit is not None else tuple(app_root/'assets'/name for name in _PROVIDER_NAMES)


def discover_presentmon(explicit: str | Path | None = None, *, app_root: Path | None = None) -> Path | None:
    """Verify only a selected local provider or the exact names under app assets."""
    if os.name != 'nt':
        return None
    root = app_root if app_root is not None else Path(__file__).absolute().parents[1]
    for path in _provider_paths(explicit, root):
        try:
            _read_verified(path)  # Rejects nonlocal paths, redirects, and any unpinned digest.
        except (OSError, ValueError):
            continue
        return path
    return None


@dataclass
class _Focus:
    candidate: tuple[int, int] | None = None
    since: float = 0.
    count: int = 0

    def see(self, target, now: float):
        key = target.identity if target else None
        if self.candidate == key:
            self.count = min(3, self.count+1)
        else:
            self.candidate, self.since, self.count = key, now, 1
        return key is not None and self.count >= 3 and now - self.since >= _SETTLE


class AutoCapture:
    """One opt-in watcher. Exactly one owned provider session, fenced by PID and creation."""
    def __init__(self, capture, executable=None, *, own_pid=None, allow_provider=True,
                 finder=None, target_source=None, poll_interval=_POLL):
        self._capture, self._executable = capture, executable
        self._source = target_source if target_source is not None else lambda: foreground_target(own_pid=own_pid)
        self._find = finder if finder is not None else discover_presentmon
        self._allow_provider = allow_provider
        self._poll = max(.01, min(2., float(poll_interval)))
        self._lock = threading.RLock()
        self._worker = None
        self._event = None
        self._target = None
        self._live_key = None
        self._status = Snapshot('idle', 'Capture has not started.')

    @property
    def target(self) -> ForegroundTarget | None:
        with self._lock:
            return self._target

    def start(self, executable: str | Path | None = None) -> bool:
        with self._lock:
            if self._worker is not None and self._worker.is_alive():
                return not self._event.is_set()
            self._event = threading.Event()
            self._target = self._live_key = None
            self._status = Snapshot('waiting', 'Waiting for a foreground app.')
            path = executable if executable is not None else self._executable
            self._worker = threading.Thread(target=self._follow, args=(self._event, path),
                                            name='FramePreset-foreground', daemon=True)
            self._worker.start()
        return True

    def stop(self, *, wait: bool = False) -> bool:
        with self._lock:
            thread, event = self._worker, self._event
            if event is not None:
                event.set()
            self._target = self._live_key = None
            self._status = Snapshot('stopped', 'Capture stopped.')
        if wait and thread is not None and thread is not threading.current_thread():
            thread.join(8.5)
        return thread is None or not thread.is_alive()

    def reset(self):
        with self._lock:
            if self._live_key is not None:
                self._capture.reset()

    def view(self) -> tuple[Snapshot, ForegroundTarget | None]:
        """Return the sample and its foreground label atomically for UI rendering."""
        with self._lock:
            current = self._target
            if current is None or self._live_key != current.identity:
                return self._status, current
            sample = self._capture.snapshot()
            # Provider failures, restart, or unexpected rows are never allowed
            # to present old statistics for a different foreground owner.
            if sample.pid != current.pid:
                sample = Snapshot('waiting', 'Switching foreground app.', current.pid)
            return sample, current

    def snapshot(self) -> Snapshot:
        return self.view()[0]

    def _query(self):
        try:
            return self._source()
        except (OSError, AttributeError):
            return None

    def _follow(self, stop, explicit):
        active, failed_key, absent_since = None, None, None
        focus = _Focus()
        live_supported = os.name == 'nt' or self._find is not discover_presentmon
        try:
            try:
                provider = self._find(explicit) if self._allow_provider and live_supported else None
            except (OSError, ValueError):
                provider = None
            why_unavailable = ('System metrics only. PresentMon was not found.' if live_supported
                               else 'Live ETW capture is only available on Windows.')
            while not stop.is_set():
                target = self._query()
                key = target.identity if target else None
                now = time.monotonic()
                stable = focus.see(target, now)
                active_key = active.identity if active else None
                if key is None:
                    if absent_since is None:
                        absent_since = now
                else:
                    absent_since = None
                with self._lock:
                    if stop.is_set():
                        break
                    # Clear before a potentially slow provider stop or recheck.
                    self._target = target if stable or key is not None and key == active_key else None
                    self._live_key = active_key if key is not None and key == active_key else None
                    status, detail = ('waiting', 'Waiting for a foreground app.') if key is None else (
                                     'waiting', 'Switching foreground app.')
                    if not provider:
                        status, detail = 'error', why_unavailable
                    elif key is not None and key == failed_key:
                        status, detail = 'error', 'Automatic capture could not start.'
                    self._status = Snapshot(status, detail, self._target.pid if self._target else None)
                if active and (stable and key != active_key or absent_since is not None and now-absent_since >= _ABSENCE_GRACE):
                    self._capture.stop()
                    active = None
                if key != failed_key and stable:
                    failed_key = None
                if provider and stable and active is None and key != failed_key and not stop.is_set():
                    # No target is bound without re-sampling it after slow teardown.
                    check = self._query()
                    if check is not None and check.identity == key:
                        try:
                            self._capture.start(provider, check.pid, confirmed=True, continuous=True)
                        except (TelemetryError, OSError):
                            failed_key = key
                        else:
                            active = check
                            after = self._query()
                            with self._lock:
                                if not stop.is_set() and after is not None and after.identity == check.identity:
                                    self._target, self._live_key = check, key
                stop.wait(self._poll)
        finally:
            with self._lock:
                self._target = self._live_key = None
                if not stop.is_set():
                    self._status = Snapshot('error', 'Automatic capture could not start.')
            if active is not None:
                self._capture.stop()
