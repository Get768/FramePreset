"""Installed dashboard locale contract; reads only the process it starts."""
EXPECTED = (
    ('en-US', 'English', 'FramePreset Rust Preview', 'Start overlay'),
    ('ru', 'Русский', 'FramePreset — версия на Rust', 'Запустить оверлей'),
    ('es', 'Español', 'FramePreset Rust (versión preliminar)', 'Iniciar superposición'),
    ('pt-BR', 'Português (Brasil)', 'FramePreset Rust (prévia)', 'Iniciar overlay'),
    ('de', 'Deutsch', 'FramePreset Rust (Vorschau)', 'Overlay starten'),
    ('fr', 'Français', 'FramePreset Rust (aperçu)', 'Démarrer la superposition'),
    ('zh-Hans', '简体中文', 'FramePreset Rust 预览版', '启动悬浮窗'),
    ('ja', '日本語', 'FramePreset Rust プレビュー', 'オーバーレイを起動'),
    ('tr', 'Türkçe', 'FramePreset Rust Önizleme', 'Ekran katmanını başlat'),
    ('pl', 'Polski', 'FramePreset Rust (wersja próbna)', 'Uruchom nakładkę'),
)

import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

u = c.WinDLL("user32", use_last_error=True)
enum = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
size_t = c.c_size_t
specs = {
    "EnumWindows": ([enum, w.LPARAM], w.BOOL),
    "GetWindowThreadProcessId": ([w.HWND, c.POINTER(w.DWORD)], w.DWORD),
    "IsWindowVisible": ([w.HWND], w.BOOL),
    "GetClassNameW": ([w.HWND, w.LPWSTR, c.c_int], c.c_int),
    "GetDlgItem": ([w.HWND, c.c_int], w.HWND),
    "SendMessageTimeoutW": ([w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, c.POINTER(size_t)], w.LPARAM),
    "PostMessageW": ([w.HWND, w.UINT, w.WPARAM, w.LPARAM], w.BOOL),
}
for name, (params, result) in specs.items():
    fn = getattr(u, name)
    fn.argtypes, fn.restype = params, result


def need(test, what):
    if not test:
        raise RuntimeError(what)


def owns(hwnd, pid):
    owner = w.DWORD()
    return bool(hwnd and u.GetWindowThreadProcessId(hwnd, c.byref(owner)) and owner.value == pid)


def class_is(hwnd, expected):
    value = c.create_unicode_buffer(80)
    return bool(u.GetClassNameW(hwnd, value, len(value)) and value.value.casefold() == expected.casefold())


def send(hwnd, pid, msg, first=0, second=0):
    need(owns(hwnd, pid), "Lost ownership of fixture window")
    value = size_t()
    need(u.SendMessageTimeoutW(hwnd, msg, first, second, 2, 2000, c.byref(value)),
         f"Native message {msg:#x} did not complete")
    return c.c_ssize_t(value.value).value


def window_text(hwnd, pid):
    buf = c.create_unicode_buffer(256)
    n = send(hwnd, pid, 0x000D, len(buf), c.addressof(buf))
    need(0 < n < len(buf) - 1, "Invalid native control text length")
    return buf.value


def assert_locale(exe, cwd, idx, locale, explicit=True, first_arrow=False, one_arrow=False):
    tag, _, title, start = locale
    args = [exe, "--language", tag] if explicit else [exe]
    with subprocess.Popen(args, cwd=cwd) as p:
        found = []

        @enum
        def visitor(hwnd, _):
            if owns(hwnd, p.pid) and u.IsWindowVisible(hwnd):
                button = u.GetDlgItem(hwnd, 101)
                selector = u.GetDlgItem(hwnd, 102)
                if owns(button, p.pid) and owns(selector, p.pid) and class_is(button, "Button") and class_is(selector, "ComboBox"):
                    found.append((hwnd, button, selector))
            return True

        try:
            end = time.monotonic() + 12
            while not found and p.poll() is None and time.monotonic() < end:
                need(u.EnumWindows(visitor, 0), "Cannot enumerate installed dashboard")
                if not found:
                    time.sleep(.04)
            need(len(found) == 1, f"{tag}: installed dashboard not found")
            hwnd, button, selector = found[0]
            need(window_text(hwnd, p.pid) == title and window_text(button, p.pid) == start,
                 f"{tag}: native dashboard title or overlay action differs")
            need(send(selector, p.pid, 0x0146) == len(EXPECTED) and send(selector, p.pid, 0x0147) == idx,
                 f"{tag}: wrong native selector state")
            if one_arrow:
                send(selector, p.pid, 0x0100, 0x28, 0x01500001)
                send(selector, p.pid, 0x0101, 0x28, c.c_ssize_t(0xC1500001).value)
                need(send(selector, p.pid, 0x0147) == 1 and
                     window_text(hwnd, p.pid) == EXPECTED[1][2] and
                     window_text(button, p.pid) == EXPECTED[1][3],
                     "Down did not apply Russian to the current session")
            if first_arrow:
                # Walk by native arrow transitions without forging the selection-change notification.
                for wanted, virtual, scan in [
                    *((i, 0x28, 0x50) for i in range(1, len(EXPECTED))),
                    *((i, 0x26, 0x48) for i in range(len(EXPECTED) - 2, 0, -1)),
                ]:
                    press = 0x01000001 | (scan << 16)
                    send(selector, p.pid, 0x0100, virtual, press)
                    send(selector, p.pid, 0x0101, virtual, c.c_ssize_t(press | 0xC0000000).value)
                    selected, _, new_title, new_start = EXPECTED[wanted]
                    need(send(selector, p.pid, 0x0147) == wanted and
                         window_text(hwnd, p.pid) == new_title and
                         window_text(button, p.pid) == new_start,
                         f"Native arrow did not select and apply {selected}")
                    live = preferences_directory() / "preferences-v1.txt"
                    need(live.read_bytes() == f"FRAMEPRESET-RUST-PREFS 1\nlanguage={selected}\n".encode("ascii"),
                         f"Native selection did not persist {selected}")
                    print(f"FRAMEPRESET_KEYBOARD_TRANSITION {selected} vk={virtual:#x}", flush=True)
            for item, language in enumerate(EXPECTED):
                n = send(selector, p.pid, 0x0149, item)
                need(0 < n < 128, f"{tag}: invalid native selector label length")
                buf = c.create_unicode_buffer(n+1)
                need(send(selector, p.pid, 0x0148, item, c.addressof(buf)) == n and buf.value == language[1],
                     f"{tag}: native selector label {item} differs")
            need(owns(hwnd, p.pid) and u.PostMessageW(hwnd, 0x0010, 0, 0), "Cannot close fixture window")
            need(p.wait(timeout=8) == 0, f"{tag}: installed application did not exit normally")
        finally:
            if p.poll() is None:
                p.kill()
                p.wait(timeout=5)
    print(f"FRAMEPRESET_LOCALE_CASE_PASS {tag} explicit={explicit}", flush=True)


def preferences_directory():
    shell = c.WinDLL("shell32")
    known = shell.SHGetFolderPathW
    known.argtypes = [w.HWND, c.c_int, w.HANDLE, w.DWORD, w.LPWSTR]
    known.restype = c.c_long
    path = c.create_unicode_buffer(260)
    need(known(None, 0x1C, None, 0, path) == 0, "Cannot resolve the native local app data path")
    base = Path(path.value)
    need(base.is_absolute() and base.is_dir(), "No ordinary local app data folder")
    return base / "FramePresetRustPreview"


def main():
    dist = Path("dist/rust-windows-x64").resolve()
    setup, = dist.glob("*-Setup.exe")
    expected = json.loads((dist / "build-receipt.json").read_text(encoding="utf-8-sig"))["appExeSha256"].lower()
    with tempfile.TemporaryDirectory(prefix="FramePreset locale ", dir=os.environ["RUNNER_TEMP"]) as folder:
        root = Path(folder)
        target = root / "Install"
        cwd = root / "Profile probe"
        cwd.mkdir()
        common = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
        prefs = preferences_directory()
        need(os.environ.get("GITHUB_ACTIONS") == "true" and not os.path.lexists(prefs),
             "Disposable Actions desktop without previous FramePreset preferences required")
        try:
            subprocess.run([setup, *common, "/SP-", f"/DIR={target}"], check=True, timeout=90)
            exe = target / "FramePreset.exe"
            need(hashlib.sha256(exe.read_bytes()).hexdigest() == expected, "Installed EXE differs from build receipt")
            need(not os.path.lexists(prefs), "Installer unexpectedly created preferences")
            assert_locale(exe, cwd, 0, EXPECTED[0], explicit=False)
            need(not os.path.lexists(prefs), "Read-only startup created preference storage")
            prefs.mkdir()
            file = prefs / "preferences-v1.txt"
            valid = b"FRAMEPRESET-RUST-PREFS 1\nlanguage=ru\n"
            for name, fixture, repair in (
                ("unknown-version", b"FRAMEPRESET-RUST-PREFS 2\nlocale=ja\n", False),
                ("oversize", b"x" * 129, False),
                ("malformed-current", b"FRAMEPRESET-RUST-PREFS 1\nlanguage=invalid\n", True),
            ):
                file.write_bytes(fixture)
                initial = (file.stat().st_mtime_ns, file.read_bytes())
                assert_locale(exe, cwd, 0, EXPECTED[0], explicit=False)
                need((file.stat().st_mtime_ns, file.read_bytes()) == initial, "Fallback wrote preferences")
                assert_locale(exe, cwd, 0, EXPECTED[0], explicit=False, one_arrow=True)
                need(file.read_bytes() == (valid if repair else fixture), "Unexpected recovery write")
                if not repair:
                    need((file.stat().st_mtime_ns, file.read_bytes()) == initial, "Refusal rewrote preferences")
                assert_locale(exe, cwd, int(repair), EXPECTED[int(repair)], explicit=False)
                need({p.name for p in prefs.iterdir()} <= {"preferences-v1.txt", "preferences.lock"},
                     "Unexpected files after installed recovery")
                print(f"FRAMEPRESET_INSTALLED_PREF_RECOVERY_CASE {name} repair={int(repair)}", flush=True)
            file = prefs / "preferences-v1.txt"
            expected_prefs = b"FRAMEPRESET-RUST-PREFS 1\nlanguage=ru\n"
            need(file.read_bytes() == expected_prefs, "Committed language has unexpected bytes")
            saved = (file.stat().st_mtime_ns, file.read_bytes())
            assert_locale(exe, cwd, 7, EXPECTED[7])
            assert_locale(exe, cwd, 1, EXPECTED[1], explicit=False)
            need((file.stat().st_mtime_ns, file.read_bytes()) == saved,
                 "Read-only startup or temporary explicit override changed preference")
            # Keep the existing known-good Polish preference while one writer owns the lock.
            polish = b"FRAMEPRESET-RUST-PREFS 1\nlanguage=pl\n"
            file.write_bytes(polish)
            before = (file.stat().st_mtime_ns, file.read_bytes())
            k = c.WinDLL("kernel32", use_last_error=True)
            create = k.CreateFileW
            create.argtypes = [w.LPCWSTR, w.DWORD, w.DWORD, w.LPVOID, w.DWORD, w.DWORD, w.HANDLE]
            create.restype = w.HANDLE
            close = k.CloseHandle
            close.argtypes, close.restype = [w.HANDLE], w.BOOL
            lock = prefs / "preferences.lock"
            token = create(str(lock), 0x80000000, 0, None, 3, 0x00200000, None)
            need(token not in (None, c.c_void_p(-1).value), "Could not hold the fixture's exclusive lock")
            try:
                contender = create(str(lock), 0x80000000, 0, None, 3, 0x00200000, None)
                error = c.get_last_error()
                if contender not in (None, c.c_void_p(-1).value):
                    close(contender)
                    raise RuntimeError("Independent control unexpectedly acquired the lock")
                need(error == 32, f"Expected a sharing violation, got {error}")
                assert_locale(exe, cwd, 0, EXPECTED[0], one_arrow=True)
                need((file.stat().st_mtime_ns, file.read_bytes()) == before,
                     "Contention changed the previously saved language")
                need({p.name for p in prefs.iterdir()} == {"preferences-v1.txt", "preferences.lock"},
                     "Contention left a staging file")
            finally:
                need(close(token), "Could not release the fixture lock")
            assert_locale(exe, cwd, 9, EXPECTED[9], explicit=False)
            assert_locale(exe, cwd, 0, EXPECTED[0], one_arrow=True)
            need(file.read_bytes() == expected_prefs, "Language did not save after lock release")
            assert_locale(exe, cwd, 1, EXPECTED[1], explicit=False)
            print("FRAMEPRESET_INSTALLED_PREF_LOCK_PASS session_change=yes original_preserved=yes "
                  "post_release_saved=yes cold_restart=yes", flush=True)
            need(not list(cwd.iterdir()), "Dashboard wrote unexpected working-directory contents")
        finally:
            if target.is_dir():
                uninstall, = target.glob("unins*.exe")
                subprocess.run([uninstall, *common], check=True, timeout=90)
        need(not (target / "FramePreset.exe").exists(), "Installed executable remains")
        print("FRAMEPRESET_INSTALLED_PREF_RECOVERY_PASS cases=3 readonly_start=yes native_arrow=yes restart=yes", flush=True)


if __name__ == "__main__":
    main()
