"""Verify the current-user installer with a non-elevated Windows token."""
from ctypes import Structure, POINTER, byref, c_ubyte, c_void_p, cast, create_unicode_buffer, get_last_error, sizeof, WinDLL
from ctypes import wintypes as w
from hashlib import sha256
from pathlib import Path
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import uuid
import winreg


def need(ok, what):
    if not ok:
        raise RuntimeError(what)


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
    need(elevated.value == 0, "Refusing to run the verification child with an elevated token")
    need(integrity_rid(token) <= 0x2000, "Refusing an above-medium integrity token")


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



KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{1EEF16F5-A058-4A81-8315-7B7B31E57010}_is1"


def registration(hive):
    results = set()
    for view in (winreg.KEY_WOW64_32KEY, winreg.KEY_WOW64_64KEY):
        try:
            with winreg.OpenKey(hive, KEY, 0, winreg.KEY_READ | view) as key:
                results.add(winreg.QueryValueEx(key, "InstallLocation")[0].rstrip("\\/"))
        except FileNotFoundError:
            pass
    return results


def run(setup, root, wanted):
    restricted, original = w.HANDLE(), w.HANDLE()
    desktop = None
    home = root / "Home"
    for path in (home, home / "Local", home / "Roaming", home / "Temp"):
        path.mkdir()
    system = os.environ["SystemRoot"]
    env = {"SystemRoot": system, "WINDIR": system, "PATH": system + "\\System32",
           "USERPROFILE": str(home), "APPDATA": str(home / "Roaming"),
           "LOCALAPPDATA": str(home / "Local"), "TEMP": str(home / "Temp"), "TMP": str(home / "Temp")}
    block = create_unicode_buffer("\0".join(f"{key}={value}" for key, value in sorted(env.items(), key=lambda p:p[0].lower())) + "\0\0")
    try:
        proc = fn(k, "GetCurrentProcess", [], w.HANDLE)()
        ok(open_token(proc, 0x008B, byref(original)), "Open own token")
        # DISABLE_MAX_PRIVILEGE | LUA_TOKEN, restricted child only.
        ok(restricted_token(original, 5, 0, None, 0, None, 0, None, byref(restricted)), "Create restricted token")
        lower_if_above_medium(restricted)
        medium_or_lower(restricted)
        name = "FramePresetQA_" + uuid.uuid4().hex
        desktop = create_desktop(name, None, None, 0, 0x01ff, None)
        ok(desktop, "Create disposable desktop")
        initial = Startup()
        initial.cb = sizeof(initial)
        initial.desktop = "WinSta0\\" + name
        def invoke(exe, options, test, timeout=50000):
            child, token = Child(), w.HANDLE()
            try:
                # Match the already-qualified private-desktop loader fixture:
                # create suspended with a Unicode environment, without CREATE_NO_WINDOW.
                args = create_unicode_buffer(subprocess.list2cmdline(
                    [str(exe), *options]))
                ok(create_process(restricted, str(exe), args, None, None, False, 0x404, block,
                                  str(root), byref(initial), byref(child)), "Start suspended test fixture")
                ok(open_token(child.process, 8, byref(token)), "Open fixture token")
                medium_or_lower(token)
                need(resume(child.thread) != 0xffffffff, "Resume fixture failed")
                need(poll(child.process, timeout) == 0, f"Fixture timed out: {test}")
                code = w.DWORD()
                ok(fn(k, "GetExitCodeProcess", [w.HANDLE, POINTER(w.DWORD)])(child.process, byref(code)),
                   "Read fixture exit status")
                need(code.value == 0, f"Fixture returned {code.value:#x}: {test}")
                print(f"FRAMEPRESET_RESTRICTED_INSTALLER_STEP_PASS {test}", flush=True)
            finally:
                if child.process:
                    if poll(child.process, 0) != 0:
                        terminate(child.process, 1)
                        poll(child.process, 3000)
                    close(child.process)
                if child.thread:
                    close(child.thread)
                if token:
                    close(token)
        installed = root / "Приложение 東京"
        flags = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
        current, machine = winreg.HKEY_CURRENT_USER, winreg.HKEY_LOCAL_MACHINE
        need(not registration(current) and not registration(machine), "Existing registration; refusing setup")
        try:
            invoke(setup, [*flags, "/SP-", f"/DIR={installed}"], "setup")
            image = installed / "FramePreset.exe"
            need(image.is_file() and sha256(image.read_bytes()).hexdigest() == wanted,
                 "Installed image differs from the exact build receipt")
            need(registration(current) == {str(installed)} and not registration(machine),
                 "Expected current-user registration only")
            invoke(image, ["--self-test"], "application")
            if os.environ.get("GITHUB_REF") == "refs/heads/rust-non-elevated-report-wip":
                recording = root / "Тестовая запись 東京.csv"
                copied = (Path(__file__).resolve().parents[2] / "examples/synthetic-frames.csv").read_bytes()
                need(0 < len(copied) < 1_000_000, "Unexpected owned synthetic CSV")
                recording.write_bytes(copied)
                invoke(image, ["--csv-gui-smoke", str(recording)], "open-synthetic-csv")
                for locale in ("en-US", "ru"):
                    invoke(image, ["--csv-export-gui-smoke", "--language", locale], "export-" + locale)
                need(recording.read_bytes() == copied, "Reading the synthetic CSV modified it")
                print("FRAMEPRESET_RESTRICTED_REPORT_PASS gui_save_control=yes synthetic=yes "
                      "locales=en-US,ru sources_unchanged=yes native_dialog=not_tested", flush=True)
            if os.environ.get("GITHUB_REF") == "refs/heads/rust-non-elevated-native-dialog-wip":
                shell = Path(os.environ["FRAMEPRESET_QA_PWSH"])
                need(shell.is_absolute() and shell.is_file() and shell.name.lower() == "pwsh.exe",
                     "Expected the workflow's trusted PowerShell host")
                modal = str(Path(__file__).with_name("test-non-elevated-dialog.ps1").resolve())
                locales = ("en-US", "ru", "es", "pt-BR", "de", "fr", "zh-Hans", "ja", "tr", "pl")
                for locale in locales:
                    invoke(shell, ["-NoLogo", "-NoProfile", "-File", modal, "-Installed", str(image),
                                   "-Scratch", str(root), "-Locale", locale],
                           "native-dialog-" + locale, timeout=90000)
                print("FRAMEPRESET_RESTRICTED_NATIVE_DIALOG_LOCALES_PASS locales=" + ",".join(locales),
                      flush=True)
            need(sha256(image.read_bytes()).hexdigest() == wanted, "Installed image was modified")
        finally:
            # Only uninstall a program registered to the new exact scratch path.
            if registration(current) == {str(installed)}:
                candidates = sorted(installed.glob("unins*.exe"))
                need(len(candidates) == 1 and not candidates[0].is_symlink(), "Expected one owned uninstaller")
                invoke(candidates[0], flags, "uninstall")
            # Run this wait even when the fixture fails so transient Inno
            # cleanup cannot replace the original diagnostic.
            temp = home / "Temp"
            until = time.monotonic() + 20
            while (installed.exists() or any(temp.iterdir())) and time.monotonic() < until:
                time.sleep(.1)
        need(not installed.exists(), "Application directory remains after uninstall")
        need(not registration(current) and not registration(machine), "Registration remains after uninstall")
        # The harness owns its private TEMP and cleans it on context exit.
        # Keep that distinct from what the uninstaller itself removed.
        return any(temp.iterdir())
    finally:
        if desktop:
            fn(u, "CloseDesktop", [w.HANDLE])(desktop)
        if restricted:
            close(restricted)
        if original:
            close(original)



def main(build, scratch):
    need(os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted" and
         os.environ.get("GITHUB_REPOSITORY") == "Get768/FramePreset" and
         os.environ.get("GITHUB_REF") in ("refs/heads/rust-non-elevated-installer-wip",
                                         "refs/heads/rust-non-elevated-report-wip",
                                         "refs/heads/rust-non-elevated-native-dialog-wip"),
         "Installer check is only for the disposable hosted test")
    record = json.loads((build / "build-receipt.json").read_text(encoding="utf-8-sig"))
    wanted = record.get("appExeSha256", "").lower()
    need(record.get("sourceCommit") == os.environ.get("GITHUB_SHA") and
         re.fullmatch(r"[a-f0-9]{64}", wanted), "Unexpected build receipt")
    candidates = list(build.glob("*-Setup.exe"))
    need(len(candidates) == 1 and not candidates[0].is_symlink(), "Expected one newly built setup image")
    with tempfile.TemporaryDirectory(prefix="FramePreset Setup ", dir=scratch) as area:
        root = Path(area)
        prepare_owned_scratch(root, scratch)
        setup = root / "Setup.exe"
        shutil.copyfile(candidates[0], setup)
        need(sha256(candidates[0].read_bytes()).digest() == sha256(setup.read_bytes()).digest(),
             "Setup image changed during copy")
        temp_residue = run(setup, root, wanted)
    need(not root.exists(), "Owned installer scratch was not removed")
    print("FRAMEPRESET_RESTRICTED_INSTALLER_PASS setup=yes installed_hash=yes app=yes uninstall=yes "
          f"hkcu_only=yes temporary_residue={int(temp_residue)} scratch_cleanup=harness", flush=True)


if __name__ == "__main__":
    main(*(Path(x).resolve(strict=True) for x in sys.argv[1:]))
