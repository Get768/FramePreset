"""Opt-in Normal -> Above normal for one verified game, never elevated.

No auto-selection, persistence, affinity changes, or process memory access. A
caller must present the preview to the user before requesting a confirmed change.
"""
from __future__ import annotations

import contextlib
import ctypes
from dataclasses import dataclass
import os
from pathlib import Path
import stat
import threading
import time

from . import games

NORMAL = 0x00000020
ABOVE_NORMAL = 0x00008000
_QUERY_LIMITED = 0x00001000
_SET_INFORMATION = 0x00000200
_SYNCHRONIZE = 0x00100000
_TOKEN_QUERY = 0x0008
_PROCESS_PROTECTION_LEVEL_INFO = 7
_PROTECTION_LEVEL_NONE = 0xFFFFFFFE
_LOAD_SYSTEM32 = 0x00000800
_TOKEN_USER, _TOKEN_SESSION_ID, _TOKEN_ELEVATION, _TOKEN_IS_APPCONTAINER = 1, 12, 20, 29
_LIMIT_SECONDS = 60.0
_SUPPORTED = {
    # Game name, exact Steam entry point, identification marker.
    "steam:1601580": ("Frostpunk 2", ("Frostpunk2", "Binaries", "Win64", "Frostpunk2-Win64-Shipping.exe"), ("Frostpunk2", "Content")),
    "steam:367520": ("Hollow Knight", ("hollow_knight.exe",), ("UnityPlayer.dll",)),
}


class PriorityError(RuntimeError):
    """Known scope/permission/identity problem. Never retry as administrator."""


class PriorityUnconfirmed(PriorityError):
    """The operation finished without a reliable priority read-back."""


class _Gone(PriorityError):
    """A held process handle became signaled."""


@dataclass(frozen=True)
class _Installed:
    game_id: str
    name: str
    directory: Path
    exe: Path
    file_id: tuple[int, int, int, int]


@dataclass(frozen=True)
class _Owner:
    sid: bytes
    session: int
    elevated: bool = False
    app_container: bool = False


@dataclass(frozen=True)
class _Identity:
    pid: int
    created: int
    exe: Path
    owner: _Owner
    critical: bool
    protected: bool


@dataclass(frozen=True)
class PriorityPreview:
    name: str
    path: Path
    pid: int
    before: int
    after: int
    _installed: _Installed
    _identity: _Identity
    _expires: float


@dataclass(frozen=True)
class PriorityReceipt:
    """Process-scoped record. It is not persisted across a FramePreset crash."""
    preview: PriorityPreview


def _span(path: Path) -> str:
    return os.path.normcase(os.fspath(path))


def supported_game(game) -> bool:
    """Cheap UI filter only. It never authorizes or inspects a process."""
    return (type(game) is games.Game and type(game.game_id) is str
            and game.game_id in _SUPPORTED and game.launcher == "Steam" and game.protected is False)


def expected_executable(game: games.Game) -> Path:
    """A suggested path; only preview can verify the installation and process."""
    if not supported_game(game):
        raise PriorityError("Only a supported, unprotected Steam installation is eligible.")
    return Path(game.path).joinpath(*_SUPPORTED[game.game_id][1])


def _file_id(path: Path) -> tuple[int, int, int, int]:
    if not games._file(path):
        raise PriorityError("The selected executable could not be verified as a regular local file.")
    leaf = path.lstat()
    if (not stat.S_ISREG(leaf.st_mode) or leaf.st_nlink != 1 or leaf.st_ino <= 0
            or leaf.st_size <= 0 or getattr(leaf, "st_file_attributes", 0) & 0x400):
        raise PriorityError("The selected executable could not be verified as a regular local file.")
    return leaf.st_dev, leaf.st_ino, leaf.st_size, leaf.st_mtime_ns


def _verified_install(game: games.Game, executable: Path) -> _Installed:
    if not supported_game(game):
        raise PriorityError("Only a supported, unprotected Steam installation is eligible.")
    name, file_parts, marker_parts = _SUPPORTED[game.game_id]
    root = Path(game.path)
    if (not games._directory(root) or root.parent.name.casefold() != "common"
            or root.parent.parent.name.casefold() != "steamapps"):
        raise PriorityError("The selected game is not in a verified Steam library.")
    manifest = root.parent.parent / ("appmanifest_" + game.game_id.split(":", 1)[1] + ".acf")
    state = games._vdf(games._read(manifest, 512 * 1024)).get("appstate")
    if not isinstance(state, dict):
        raise PriorityError("No matching Steam installation manifest was found.")
    appid, install, flags = state.get("appid"), state.get("installdir"), state.get("stateflags")
    if (appid != game.game_id.split(":", 1)[1] or not games._leaf(install)
            or install.casefold() != root.name.casefold()
            or not isinstance(flags, str) or not flags.isascii() or not flags.isdecimal()
            or len(flags) > 9 or not int(flags) & 4):
        raise PriorityError("The Steam manifest does not confirm the installed game.")
    exe = root.joinpath(*file_parts)
    marker = root.joinpath(*marker_parts)
    if _span(executable) != _span(exe) or not games._file(exe) or not (games._file(marker) or games._directory(marker)):
        raise PriorityError("Choose the verified game's exact executable, not a launcher or another file.")
    # Any known marker in the installation's inspected scope is a hard stop.
    probes = (root, exe.parent, root / "Frostpunk2" / "Plugins", root / "hollow_knight_Data" / "Plugins")
    if games._fingerprint(root)[3] or any(games._acl_marker(x.name.casefold() for x in games._children(folder, 128))
                                          for folder in dict.fromkeys(probes)):
        raise PriorityError("Known anti-cheat files were detected. Monitoring only.")
    return _Installed(game.game_id, name, root, exe, _file_id(exe))


class _Windows:
    """Minimal Win32 handle adapters; no ShellExecute/UAC or broad process rights."""
    def __init__(self):
        if os.name != "nt":
            raise PriorityError("Game process priority is available only on Windows.")
        from ctypes import wintypes as w
        self.w = w
        k = ctypes.WinDLL("kernel32", winmode=_LOAD_SYSTEM32, use_last_error=True)
        a = ctypes.WinDLL("advapi32", winmode=_LOAD_SYSTEM32, use_last_error=True)
        def bind(dll, name, args, rest):
            fn = getattr(dll, name)
            fn.argtypes, fn.restype = args, rest
            return fn
        H, D, B, P = w.HANDLE, w.DWORD, w.BOOL, ctypes.POINTER
        self._open = bind(k, "OpenProcess", [D, B, D], H)
        self._current = bind(k, "GetCurrentProcess", [], H)
        self._pid = bind(k, "GetProcessId", [H], D)
        self._close = bind(k, "CloseHandle", [H], B)
        self._wait = bind(k, "WaitForSingleObject", [H, D], D)
        self._times = bind(k, "GetProcessTimes", [H] + [P(w.FILETIME)] * 4, B)
        self._image = bind(k, "QueryFullProcessImageNameW", [H, D, w.LPWSTR, P(D)], B)
        self._critical = bind(k, "IsProcessCritical", [H, P(B)], B)
        self._info = bind(k, "GetProcessInformation", [H, ctypes.c_int, ctypes.c_void_p, D], B)
        self._open_token = bind(a, "OpenProcessToken", [H, D, P(H)], B)
        self._token_info = bind(a, "GetTokenInformation", [H, ctypes.c_int, ctypes.c_void_p, D, P(D)], B)
        self._sid_valid = bind(a, "IsValidSid", [ctypes.c_void_p], B)
        self._sid_length = bind(a, "GetLengthSid", [ctypes.c_void_p], D)
        self._get = bind(k, "GetPriorityClass", [H], D)
        self._set = bind(k, "SetPriorityClass", [H, D], B)

    @contextlib.contextmanager
    def open(self, pid, *, write=False):
        mask = _QUERY_LIMITED | _SYNCHRONIZE | (_SET_INFORMATION if write else 0)
        handle = self._open(mask, False, pid)
        if not handle:
            raise PriorityError("Windows denied access or this process no longer exists.")
        try:
            self.alive(handle)
            yield handle
        finally:
            self._close(handle)

    def alive(self, handle):
        status = self._wait(handle, 0)
        if status == 0:
            raise _Gone("The game process has ended.")
        if status != 0x00000102:  # WAIT_TIMEOUT: this non-blocking probe found a live process.
            raise PriorityError("Windows could not verify that the process is still running.")

    def _owner(self, handle):
        w = self.w
        token = w.HANDLE()
        if not self._open_token(handle, _TOKEN_QUERY, ctypes.byref(token)):
            raise PriorityError("Windows could not verify process token ownership.")
        try:
            def dword(kind):
                val, length = w.DWORD(), w.DWORD()
                if not self._token_info(token, kind, ctypes.byref(val), ctypes.sizeof(val), ctypes.byref(length)):
                    raise PriorityError("Windows could not verify process token ownership.")
                return val.value
            length = w.DWORD()
            self._token_info(token, _TOKEN_USER, None, 0, ctypes.byref(length))
            if not ctypes.sizeof(ctypes.c_void_p) < length.value <= 4096:
                raise PriorityError("Windows returned an invalid process token.")
            buf = ctypes.create_string_buffer(length.value)
            if not self._token_info(token, _TOKEN_USER, buf, len(buf), ctypes.byref(length)):
                raise PriorityError("Windows could not read the process user SID.")
            # TOKEN_USER begins with a SID_AND_ATTRIBUTES whose first field is PSID.
            sid = ctypes.c_void_p.from_buffer_copy(buf).value
            start = ctypes.addressof(buf)
            if not sid or not start <= sid <= start + len(buf) - 8:
                raise PriorityError("Windows returned an invalid process user SID.")
            # SID header has the count of DWORD subauthorities in byte 1.
            expected = 8 + ctypes.c_ubyte.from_address(sid+1).value * 4
            if expected > 68 or sid + expected > start + len(buf) or not self._sid_valid(sid):
                raise PriorityError("Windows returned an invalid process user SID.")
            size = self._sid_length(sid)
            if size != expected:
                raise PriorityError("Windows returned an invalid process user SID.")
            return _Owner(ctypes.string_at(sid, size), dword(_TOKEN_SESSION_ID),
                          bool(dword(_TOKEN_ELEVATION)), bool(dword(_TOKEN_IS_APPCONTAINER)))
        finally:
            self._close(token)

    def caller(self):
        return self._owner(self._current())

    def identity(self, handle):
        w = self.w
        pid = self._pid(handle)
        stamps = [w.FILETIME() for _ in range(4)]
        critical, protection = w.BOOL(), w.DWORD()
        buf = ctypes.create_unicode_buffer(32768)
        cap = w.DWORD(len(buf))
        if (not pid or not self._times(handle, *(ctypes.byref(x) for x in stamps))
                or not self._image(handle, 0, buf, ctypes.byref(cap)) or not 1 <= cap.value < len(buf)
                or not self._critical(handle, ctypes.byref(critical))
                or not self._info(handle, _PROCESS_PROTECTION_LEVEL_INFO, ctypes.byref(protection),
                                  ctypes.sizeof(protection))):
            raise PriorityError("Windows could not verify the process identity and protection level.")
        created = (stamps[0].dwHighDateTime << 32) | stamps[0].dwLowDateTime
        return _Identity(pid, created, Path(buf.value), self._owner(handle),
                         bool(critical.value), protection.value != _PROTECTION_LEVEL_NONE)

    def get(self, handle):
        value = self._get(handle)
        if not value:
            raise PriorityError("Windows did not report the process priority.")
        return value

    def change(self, handle, value):
        if type(value) is not int or value not in (NORMAL, ABOVE_NORMAL):
            raise ValueError("Priority changes are restricted to Normal and Above normal.")
        if not self._set(handle, value):
            raise PriorityError("Windows refused the game priority change. No elevation was requested.")


class GamePriority:
    """One explicit, temporary scheduling change for a single verified process."""

    def __init__(self, *, _api=None, _clock=time.monotonic):
        self._api, self._clock = _api, _clock
        self._lock = threading.RLock()
        self._preview = None
        self._receipt = None

    def _backend(self):
        if self._api is None:
            try:
                self._api = _Windows()
            except (OSError, AttributeError) as exc:
                raise PriorityError("The required Windows process checks are unavailable.") from exc
        return self._api

    def _identity(self, api, handle, pid, install):
        identity, caller = api.identity(handle), api.caller()
        if (identity.pid != pid or identity.created <= 0 or _span(identity.exe) != _span(install.exe)
                or not caller.sid or caller.session <= 0 or caller.elevated or caller.app_container
                or identity.owner != caller or identity.critical or identity.protected):
            raise PriorityError("The target is not the selected, ordinary same-user game process.")
        # A case-insensitive spelling match alone is insufficient on Windows
        # directories that have case sensitivity enabled.
        if _file_id(identity.exe) != install.file_id:
            raise PriorityError("The process image does not match the selected game file.")
        api.alive(handle)
        return identity

    @property
    def pending(self) -> PriorityReceipt | None:
        with self._lock:
            return self._receipt

    def preview(self, game: games.Game, executable: Path, pid: int) -> PriorityPreview:
        """Read-only; caller displays name, path, PID and exact priority change."""
        if type(pid) is not int or not 4 < pid <= 0xFFFFFFFF or pid == os.getpid():
            raise PriorityError("Enter the process ID of the selected running game.")
        with self._lock:
            self._preview = None
            if self._receipt is not None:
                raise PriorityError("Finish the previous priority session first.")
            install = _verified_install(game, Path(executable))
            api = self._backend()
            with api.open(pid) as handle:
                identity = self._identity(api, handle, pid, install)
                if api.get(handle) != NORMAL:
                    raise PriorityError("Only a game with Normal priority can use this adjustment.")
            self._preview = PriorityPreview(install.name, install.exe, pid, NORMAL, ABOVE_NORMAL,
                                            install, identity, self._clock() + _LIMIT_SECONDS)
            return self._preview

    def apply(self, preview: PriorityPreview, *, confirmed=False) -> PriorityReceipt:
        """One confirmed mutation, only while the matching game remains Normal."""
        with self._lock:
            if confirmed is not True:
                raise PriorityError("Confirm the specific priority change before applying it.")
            if (self._receipt is not None or not isinstance(preview, PriorityPreview)
                    or preview is not self._preview or self._clock() >= preview._expires):
                raise PriorityError("The priority preview is stale. Review the change again.")
            self._preview = None
            source = preview._installed
            install = _verified_install(games.Game(source.name, source.directory, "Steam", "",
                                                   "unknown", False, source.game_id), preview.path)
            if install != source:
                raise PriorityError("The selected game installation changed after the preview.")
            api = self._backend()
            with api.open(preview.pid, write=True) as handle:
                if (self._identity(api, handle, preview.pid, install) != preview._identity
                        or api.get(handle) != NORMAL):
                    raise PriorityError("The process or priority changed after the preview.")
                api.alive(handle)
                api.change(handle, ABOVE_NORMAL)  # Only an acknowledged write can create ownership.
                receipt = PriorityReceipt(preview)
                self._receipt = receipt
                self._verify_change(api, handle, ABOVE_NORMAL)
                return receipt

    def _verify_change(self, api, handle, expected):
        try:
            actual = api.get(handle)
            api.alive(handle)
        except _Gone:
            self._receipt = None
            raise
        except (PriorityError, OSError) as exc:
            # After an acknowledged apply, keep its receipt if read-back is temporarily unavailable.
            raise PriorityUnconfirmed("Windows could not confirm the requested game priority.") from exc
        if actual != expected:
            # An observed third-party change ends ownership. Never use our receipt to undo it.
            self._receipt = None
            raise PriorityUnconfirmed("Windows did not report the requested game priority.")

    def restore(self, receipt: PriorityReceipt) -> bool:
        """Only undo our transition, on the same live target, if undisturbed."""
        with self._lock:
            if not isinstance(receipt, PriorityReceipt) or receipt is not self._receipt:
                raise PriorityError("No matching temporary priority session exists.")
            preview = receipt.preview
            api = self._backend()
            try:
                with api.open(preview.pid, write=True) as handle:
                    if self._identity(api, handle, preview.pid, preview._installed) != preview._identity:
                        raise PriorityError("The original game process no longer matches. It was not changed.")
                    current = api.get(handle)
                    if current not in (NORMAL, ABOVE_NORMAL):
                        raise PriorityError("Another change altered the priority. FramePreset did not restore it.")
                    if current == ABOVE_NORMAL:
                        api.alive(handle)
                        api.change(handle, NORMAL)
                        # The acknowledged restore ends ownership; don't write Normal again.
                        self._receipt = None
                        self._verify_change(api, handle, NORMAL)
            except _Gone:
                self._receipt = None
                return False
            self._receipt = None
            return True

    def forget(self, receipt: PriorityReceipt, *, confirmed=False):
        """End local bookkeeping only. Does not touch the running process."""
        with self._lock:
            if (confirmed is not True or not isinstance(receipt, PriorityReceipt)
                    or receipt is not self._receipt):
                raise PriorityError("Confirm discarding the matching temporary priority session.")
            self._receipt = None
