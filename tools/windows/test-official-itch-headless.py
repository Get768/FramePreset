"""Launch the pinned real game with a non-elevated token on a disposable desktop."""
from ctypes import Structure, POINTER, WINFUNCTYPE, byref, c_size_t, c_ubyte, c_void_p, cast, create_unicode_buffer, get_last_error, sizeof, WinDLL
from ctypes import wintypes as w
from hashlib import sha256
from pathlib import Path, PurePosixPath
import os
import re
import stat
import subprocess
import sys
import tempfile
import time
import uuid
import zipfile

from importlib.util import module_from_spec, spec_from_file_location
spec = spec_from_file_location("itch_guest", Path(__file__).with_name("test-official-itch-classifier.py"))
guest = module_from_spec(spec)
spec.loader.exec_module(guest)
need = guest.need

k = WinDLL("kernel32", use_last_error=True)
a = WinDLL("advapi32", use_last_error=True)
u = WinDLL("user32", use_last_error=True)


def fn(dll, name, args, rest=w.BOOL):
    f = getattr(dll, name)
    f.argtypes, f.restype = args, rest
    return f


class Startup(Structure):
    _fields_ = [("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR), ("title", w.LPWSTR),
                ("x", w.DWORD), ("y", w.DWORD), ("width", w.DWORD), ("height", w.DWORD),
                ("cols", w.DWORD), ("rows", w.DWORD), ("fill", w.DWORD), ("flags", w.DWORD),
                ("show", w.WORD), ("reserved_bytes", w.WORD), ("reserved2", c_void_p),
                ("stdin", w.HANDLE), ("stdout", w.HANDLE), ("stderr", w.HANDLE)]


class Child(Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]


close = fn(k, "CloseHandle", [w.HANDLE])
open_token = fn(a, "OpenProcessToken", [w.HANDLE, w.DWORD, POINTER(w.HANDLE)])
token_info = fn(a, "GetTokenInformation", [w.HANDLE, w.DWORD, c_void_p, w.DWORD, POINTER(w.DWORD)])
restricted_token = fn(a, "CreateRestrictedToken", [w.HANDLE, w.DWORD, w.DWORD, c_void_p, w.DWORD, c_void_p,
                                                    w.DWORD, c_void_p, POINTER(w.HANDLE)])
get_count = fn(a, "GetSidSubAuthorityCount", [c_void_p], POINTER(c_ubyte))
get_rid = fn(a, "GetSidSubAuthority", [c_void_p, w.DWORD], POINTER(w.DWORD))
create_desktop = fn(u, "CreateDesktopW", [w.LPCWSTR, w.LPCWSTR, c_void_p, w.DWORD, w.DWORD, c_void_p], w.HANDLE)
create_process = fn(a, "CreateProcessAsUserW", [w.HANDLE, w.LPCWSTR, w.LPWSTR, c_void_p, c_void_p, w.BOOL,
                                                  w.DWORD, c_void_p, w.LPCWSTR, POINTER(Startup), POINTER(Child)])
poll = fn(k, "WaitForSingleObject", [w.HANDLE, w.DWORD], w.DWORD)
terminate = fn(k, "TerminateProcess", [w.HANDLE, w.UINT])
resume = fn(k, "ResumeThread", [w.HANDLE], w.DWORD)


def ok(value, label):
    need(value, f"{label} failed (Windows {get_last_error()})")


def integrity_rid(token):
    size = w.DWORD()
    token_info(token, 25, None, 0, byref(size))
    need(0 < size.value <= 4096, "Unexpected integrity label size")
    buffer = (c_ubyte * size.value)()
    ok(token_info(token, 25, byref(buffer), size, byref(size)), "TokenIntegrityLevel")
    sid = cast(buffer, POINTER(c_void_p))[0]
    count = get_count(sid)[0]
    need(count > 0, "Missing integrity SID subauthority")
    return get_rid(sid, count - 1)[0]


class MandatoryLabel(Structure):
    _fields_ = [("sid", c_void_p), ("attributes", w.DWORD)]


def lower_if_above_medium(token):
    if integrity_rid(token) <= 0x2000:
        return
    medium = c_void_p()
    convert = fn(a, "ConvertStringSidToSidW", [w.LPCWSTR, POINTER(c_void_p)])
    set_info = fn(a, "SetTokenInformation", [w.HANDLE, w.DWORD, c_void_p, w.DWORD])
    length_sid = fn(a, "GetLengthSid", [c_void_p], w.DWORD)
    release = fn(k, "LocalFree", [c_void_p], c_void_p)
    ok(convert("S-1-16-8192", byref(medium)), "Create medium integrity SID")
    try:
        # Restrict only this newly created token. Never touch the runner token.
        # https://learn.microsoft.com/windows/win32/api/securitybaseapi/nf-securitybaseapi-settokeninformation
        label = MandatoryLabel(medium, 0x20)
        ok(set_info(token, 25, byref(label), sizeof(label) + length_sid(medium)), "Lower restricted integrity")
    finally:
        release(medium)


def medium_or_lower(token):
    size = w.DWORD()
    elevated = w.DWORD()
    ok(token_info(token, 20, byref(elevated), sizeof(elevated), byref(size)), "TokenElevation")
    need(elevated.value == 0, "Refusing to run the game with an elevated token")
    need(integrity_rid(token) <= 0x2000, "Refusing an above-medium integrity token")


def owned_player_window(desktop, pid, window_class):
    callback = WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    windows = fn(u, "EnumDesktopWindows", [w.HANDLE, callback, w.LPARAM])
    owner = fn(u, "GetWindowThreadProcessId", [w.HWND, POINTER(w.DWORD)], w.DWORD)
    name = fn(u, "GetClassNameW", [w.HWND, w.LPWSTR, w.INT], w.INT)
    visible = fn(u, "IsWindowVisible", [w.HWND])
    rect = fn(u, "GetClientRect", [w.HWND, POINTER(w.RECT)])
    owned = []

    @callback
    def visit(hwnd, _):
        wp = w.DWORD()
        owner(hwnd, byref(wp))
        if wp.value == pid and visible(hwnd):
            kind = create_unicode_buffer(128)
            bounds = w.RECT()
            if name(hwnd, kind, len(kind)) and kind.value == window_class and rect(hwnd, byref(bounds)):
                if bounds.right - bounds.left >= 320 and bounds.bottom - bounds.top >= 200:
                    owned.append(hwnd)
        return True

    if not windows(desktop, visit, 0):
        return None
    return owned[0] if len(owned) == 1 else None


def sample(exe, root, control=False, castout=False):
    restricted, original, child_token = w.HANDLE(), w.HANDLE(), w.HANDLE()
    child = Child()
    desktop = None
    home = root / "Home"
    for path in [home, home / "Local", home / "Roaming", home / "Temp"]:
        path.mkdir()
    log = root / "Player.log"
    name = "FramePresetQA_" + uuid.uuid4().hex
    try:
        proc = fn(k, "GetCurrentProcess", [], w.HANDLE)()
        ok(open_token(proc, 0x008B, byref(original)), "Open own token")
        # DISABLE_MAX_PRIVILEGE | LUA_TOKEN. Never relax software restrictions.
        ok(restricted_token(original, 5, 0, None, 0, None, 0, None, byref(restricted)), "Create restricted token")
        lower_if_above_medium(restricted)
        medium_or_lower(restricted)
        desktop = create_desktop(name, None, None, 0, 0x01ff, None)
        ok(desktop, "Create disposable desktop")
        initial = Startup()
        initial.cb = sizeof(initial)
        initial.desktop = "WinSta0\\" + name
        system = os.environ["SystemRoot"]
        env = {"SystemRoot": system, "WINDIR": system, "PATH": system + "\\System32",
               "USERPROFILE": str(home), "APPDATA": str(home / "Roaming"),
               "LOCALAPPDATA": str(home / "Local"), "TEMP": str(home / "Temp"), "TMP": str(home / "Temp")}
        block = create_unicode_buffer("\0".join(f"{key}={value}" for key, value in sorted(env.items(), key=lambda p:p[0].lower())) + "\0\0")
        # Headless is retained only for the authored DLL/write control. The
        # exact game is asked for a normal windowed D3D11 startup in isolation.
        # https://docs.unity3d.com/Manual/PlayerCommandLineArguments.html
        mode = (["-batchmode", "-nographics"] if control else
                ["-force-d3d11", "-screen-fullscreen", "0", "-screen-width", "640", "-screen-height", "480"])
        if castout:
            # Godot 3.1's documented window flags; don't edit the game's files.
            # https://docs.godotengine.org/en/3.1/getting_started/editor/command_line_tutorial.html
            mode = ["--video-driver", "GLES2", "--windowed", "--resolution", "640x480"]
        cmd = [str(exe), *mode]
        if not castout:
            cmd += ["-logFile", str(log)]
        args = create_unicode_buffer(subprocess.list2cmdline(cmd))
        ok(create_process(restricted, str(exe), args, None, None, False, 0x404, block,
                          str(exe.parent), byref(initial), byref(child)), "Start restricted suspended game")
        ok(open_token(child.process, 8, byref(child_token)), "Open own child token")
        medium_or_lower(child_token)
        need(resume(child.thread) != 0xffffffff, "Resume exact game process failed")
        print("FRAMEPRESET_ITCH_RESTRICTED_RESUME non_elevated=yes integrity_at_most_medium=yes", flush=True)
        finish = time.monotonic() + 22
        exited = False
        for_final_read = False
        log_seen, content, engine, null_graphics = False, b"", False, False
        last_hwnd, since = None, 0
        while for_final_read or time.monotonic() < finish:
            log_seen = log.is_file()
            content = b""
            if log_seen:
                with log.open("rb") as stream:
                    content = stream.read(1_000_000)
            engine = b"Initialize engine version:" in content
            null_graphics = b"NullGfxDevice" in content or b"Renderer: Null" in content
            if control and content == b"FRAMEPRESET_ADJACENT_DLL_CONTROL\n":
                need(poll(child.process, 3000) == 0, "Loader control did not exit")
                result = w.DWORD()
                ok(fn(k, "GetExitCodeProcess", [w.HANDLE, POINTER(w.DWORD)])(child.process, byref(result)),
                   "Read control exit status")
                need(result.value == 0, "Loader control returned nonzero")
                print("FRAMEPRESET_RESTRICTED_LOADER_CONTROL_PASS adjacent_dll=yes file_write=yes", flush=True)
                return
            if not control and not for_final_read:
                hwnd = owned_player_window(desktop, child.pid, "Engine" if castout else "UnityWndClass")
                if hwnd != last_hwnd:
                    last_hwnd, since = hwnd, time.monotonic()
                elif hwnd and time.monotonic() - since >= 1.0 and (castout or (log_seen and len(content) > 0)):
                    marker = "FRAMEPRESET_CASTOUT_WINDOW_PASS" if castout else "FRAMEPRESET_ITCH_GAME_WINDOW_PASS"
                    print(marker + " official=yes non_elevated=yes owned_window=yes "
                          "desktop=isolated foreground=no gameplay=not_tested fps=not_tested", flush=True)
                    return
            if for_final_read:
                break
            state = poll(child.process, 100)
            if state == 0:
                exited = for_final_read = True  # Check the final log after buffers are flushed.
            else:
                need(state == 0x102, "Child wait failed")
        code = w.DWORD()
        ok(fn(k, "GetExitCodeProcess", [w.HANDLE, POINTER(w.DWORD)])(child.process, byref(code)),
           "Read exact child exit status")
        # No game output, runtime paths or environment values in CI logs.
        print(f"FRAMEPRESET_ITCH_BOOT_DIAGNOSTIC exited={int(exited)} code=0x{code.value:08x} "
              f"log={int(log_seen)} log_bytes={len(content)} engine={int(engine)} null={int(null_graphics)} "
              f"graphics_error={int(b'Failed to initialize graphics' in content)} "
              f"mono={int(b'Mono path' in content)} d3d11={int(b'Direct3D 11' in content)} "
              f"crash={int(b'Crash!!!' in content)} window={int(bool(last_hwnd))}", flush=True)
        raise RuntimeError("The restricted Unity lane did not reach its requested control or window marker")
    finally:
        if child.process:
            if poll(child.process, 0) == 0x102:
                terminate(child.process, 0)
                poll(child.process, 3000)
            close(child.process)
        for h in (child.thread, child_token, restricted, original):
            if h:
                close(h)
        if desktop:
            fn(u, "CloseDesktop", [w.HANDLE])(desktop)


def prepare_owned_scratch(root, scratch):
    # Only the brand-new disposable directory is changed. In particular do not
    # touch RUNNER_TEMP, user profiles, the installer or machine-wide policy.
    need(root.parent == scratch and root.is_dir() and not root.is_symlink() and not list(root.iterdir()),
         "Expected a new empty run directory")
    system = Path(os.environ["SystemRoot"]) / "System32"
    identity = subprocess.run([system / "whoami.exe", "/user", "/fo", "csv", "/nh"],
                              capture_output=True, timeout=5)
    sids = re.findall(rb'"(S-1-[0-9-]+)"', identity.stdout)
    need(identity.returncode == 0 and len(sids) == 1, "Cannot identify only the runner's user SID")
    user_sid = sids[0].decode("ascii")
    # Documented per-object integrity and inheritance, no recursive command and
    # no broad group grant. Descendants are created only after this succeeds.
    # https://learn.microsoft.com/windows-server/administration/windows-commands/icacls
    for args in (["/grant:r", f"*{user_sid}:(OI)(CI)M"], ["/setintegritylevel", "(OI)(CI)M"]):
        result = subprocess.run([system / "icacls.exe", root, *args], capture_output=True, timeout=8)
        need(result.returncode == 0, "Failed to make only the disposable sandbox writable")


def main(scratch, control):
    raw = guest.archive_bytes()
    need(len(raw) == guest.ARCHIVE_SIZE and sha256(raw).hexdigest() == guest.ARCHIVE,
         "Official archive failed its original pin")
    with tempfile.TemporaryDirectory(prefix="FramePreset restricted Unity ", dir=scratch) as area:
        root = Path(area)
        prepare_owned_scratch(root, scratch)
        control_run = root / "Control"
        control_run.mkdir()
        from shutil import copyfile
        local_control = control_run / control.name
        copyfile(control, local_control)
        control_dll = "framepreset_control_dll.dll"
        copyfile(control.with_name(control_dll), control_run / control_dll)
        sample(local_control, control_run, control=True)
        game = root / "Game"
        game.mkdir()
        archive = root / "game.zip"
        archive.write_bytes(raw)
        with zipfile.ZipFile(archive) as z:
            infos = z.infolist()
            need(len(infos) == 155 and sum(i.file_size for i in infos) < 100_000_000, "Unexpected ZIP layout")
            seen = set()
            for item in infos:
                parts = PurePosixPath(item.filename).parts
                need(parts and all(re.fullmatch(r"[A-Za-z0-9_. /()\-]+", part) and not part.endswith((".", " "))
                                   and part not in {".", ".."} for part in parts)
                     and not stat.S_ISLNK(item.external_attr >> 16)
                     and item.filename.casefold() not in seen, "Unexpected ZIP entry type or name")
                seen.add(item.filename.casefold())
                dst = game.joinpath(*parts)
                if item.is_dir():
                    dst.mkdir(parents=True, exist_ok=True)
                else:
                    dst.parent.mkdir(parents=True, exist_ok=True)
                    with dst.open("xb") as out:
                        out.write(z.read(item))
        for name, digest in guest.LEAVES.items():
            need(sha256((game / name).read_bytes()).hexdigest() == digest, "Game payload changed")
        sample(game / "ODJ1008.exe", root)


if __name__ == "__main__":
    main(*(Path(x).resolve() for x in sys.argv[1:]))
