"""Limited UAC boundary: Windows powercfg, one command, three stock scheme IDs."""
from __future__ import annotations

import ctypes
import os
from pathlib import PureWindowsPath
from .i18n import Message

STANDARD_SCHEMES = frozenset({
    "381b4222-f694-41f0-9685-ff5bb260df2e",  # Balanced
    "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c",  # High performance
    "a1841308-3541-4fab-bc81-f71556f20b4a",  # Power saver
})
LIMITED = "Administrator mode is limited to installed Windows Balanced, High performance, and Power saver plans."
CANCELED = "The Windows administrator request was canceled."
NOT_STARTED = "Windows did not start the approved administrator action."
UNCONFIRMED = "The administrator action could not be verified. Wait for it to finish and check the active plan in Windows before discarding this recovery entry."
EXIT_ERROR = "The Windows administrator action ended with error {code}."
_LOAD_SYSTEM32 = 0x00000800


class ElevationNotStarted(RuntimeError):
    """The broker did not start a helper; no delayed write remains."""


class ElevationUncertain(RuntimeError):
    """The approved command may have started, but its result was not verified."""


class ElevationExited(RuntimeError):
    """The helper is known to have ended, with a nonzero exit status."""


def _system_dll(name):
    return ctypes.WinDLL(name, winmode=_LOAD_SYSTEM32, use_last_error=True)


def system_directory():
    """Ask the OS for its protected system directory, never PATH or SystemRoot."""
    if os.name!="nt":
        raise RuntimeError("Power plan changes are available on Windows.")
    from ctypes import wintypes
    kernel = _system_dll("kernel32")
    get_dir = kernel.GetSystemDirectoryW
    get_dir.argtypes = [wintypes.LPWSTR, wintypes.UINT]
    get_dir.restype = wintypes.UINT
    buf = ctypes.create_unicode_buffer(32768)
    count = get_dir(buf,len(buf))
    p = PureWindowsPath(buf.value)
    if (not 0<count<len(buf) or not p.is_absolute() or
        len(p.drive)!=2 or not p.drive[0].isascii() or not p.drive[0].isalpha() or
        p.drive[1]!=":" or ".." in p.parts or p.name.casefold()!="system32"):
        raise RuntimeError("Could not locate the Windows system directory.")
    return p


def scheme_parameters(scheme):
    if type(scheme) is not str or scheme not in STANDARD_SCHEMES:
        raise ValueError(LIMITED)
    return "/setactive " + scheme


def elevate_standard_scheme(scheme):
    """Single fixed operation. Wait for the broker and never terminate its process."""
    args = scheme_parameters(scheme)
    try:
        folder = system_directory()
        kernel, shell, ole = (_system_dll(name) for name in ("kernel32","shell32","ole32"))
        from ctypes import wintypes as w
        class ShellInfo(ctypes.Structure):
            _fields_ = [
                ("cbSize", w.DWORD), ("fMask", w.ULONG), ("hwnd", w.HWND),
                ("lpVerb", w.LPCWSTR), ("lpFile", w.LPCWSTR),
                ("lpParameters", w.LPCWSTR), ("lpDirectory", w.LPCWSTR),
                ("nShow", ctypes.c_int), ("hInstApp", w.HINSTANCE),
                ("lpIDList", ctypes.c_void_p), ("lpClass", w.LPCWSTR),
                ("hkeyClass", w.HKEY), ("dwHotKey", w.DWORD),
                ("hIconOrMonitor", w.HANDLE), ("hProcess", w.HANDLE),
            ]
        execute = shell.ShellExecuteExW
        execute.argtypes = [ctypes.POINTER(ShellInfo)]
        execute.restype = w.BOOL
        wait = kernel.WaitForSingleObject
        wait.argtypes = [w.HANDLE, w.DWORD]
        wait.restype = w.DWORD
        exit_code = kernel.GetExitCodeProcess
        exit_code.argtypes = [w.HANDLE, ctypes.POINTER(w.DWORD)]
        exit_code.restype = w.BOOL
        close = kernel.CloseHandle
        close.argtypes = [w.HANDLE]
        close.restype = w.BOOL
        init = ole.CoInitializeEx
        init.argtypes = [ctypes.c_void_p,w.DWORD]
        init.restype = ctypes.c_long
        uninit = ole.CoUninitialize
        uninit.argtypes = []
        uninit.restype = None
        info = ShellInfo()
        info.cbSize = ctypes.sizeof(info)
        info.fMask = 0x40 | 0x100  # SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC
        info.lpVerb = "runas"
        info.lpFile = str(folder/"powercfg.exe")
        info.lpParameters = args
        info.lpDirectory = str(folder)
        info.nShow = 0  # SW_HIDE for the command window, not the Windows UAC prompt.
        initialized = init(None,0x2 | 0x4)  # Apartment thread; disable legacy OLE1 DDE.
    except (OSError,ValueError,RuntimeError,AttributeError) as exc:
        raise ElevationNotStarted(NOT_STARTED) from exc
    if initialized < 0:
        raise ElevationNotStarted(NOT_STARTED)
    try:
        ctypes.set_last_error(0)
        if not execute(ctypes.byref(info)):
            if ctypes.get_last_error()==1223:  # ERROR_CANCELLED
                raise ElevationNotStarted(CANCELED)
            # Other shell failure states may not establish that no helper was started.
            raise ElevationUncertain(UNCONFIRMED)
        if not info.hProcess or wait(info.hProcess, 20000)!=0:  # WAIT_OBJECT_0
            raise ElevationUncertain(UNCONFIRMED)
        code = w.DWORD()
        if not exit_code(info.hProcess,ctypes.byref(code)):
            raise ElevationUncertain(UNCONFIRMED)
        if code.value:
            raise ElevationExited(Message(EXIT_ERROR,code=code.value))
    finally:
        if info.hProcess:
            close(info.hProcess)
        uninit()
