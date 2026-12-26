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
gdi = c.WinDLL("gdi32", use_last_error=True)
enum = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
size_t = c.c_size_t
specs = {
    "EnumWindows": ([enum, w.LPARAM], w.BOOL),
    "GetWindowThreadProcessId": ([w.HWND, c.POINTER(w.DWORD)], w.DWORD),
    "IsWindowVisible": ([w.HWND], w.BOOL),
    "GetClassNameW": ([w.HWND, w.LPWSTR, c.c_int], c.c_int),
    "GetDlgItem": ([w.HWND, c.c_int], w.HWND),
    "SendMessageTimeoutW": ([w.HWND, w.UINT, w.WPARAM, w.LPARAM, w.UINT, w.UINT, c.POINTER(size_t)], w.LPARAM),
    "GetDC": ([w.HWND], w.HDC),
    "ReleaseDC": ([w.HWND, w.HDC], c.c_int),
    "DrawTextW": ([w.HDC, w.LPWSTR, c.c_int, c.POINTER(w.RECT), w.UINT], c.c_int),
    "GetSystemMetricsForDpi": ([c.c_int, w.UINT], c.c_int),
    "GetClientRect": ([w.HWND, c.POINTER(w.RECT)], w.BOOL),
    "GetWindowRect": ([w.HWND, c.POINTER(w.RECT)], w.BOOL),
    "ScreenToClient": ([w.HWND, c.POINTER(w.POINT)], w.BOOL),
    "GetDpiForWindow": ([w.HWND], w.UINT),
    "SetWindowPos": ([w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT], w.BOOL),
    "PostMessageW": ([w.HWND, w.UINT, w.WPARAM, w.LPARAM], w.BOOL),
}
for name, (params, result) in specs.items():
    fn = getattr(u, name)
    fn.argtypes, fn.restype = params, result


gdi.SelectObject.argtypes = [w.HDC, w.HANDLE]
gdi.SelectObject.restype = w.HANDLE
gdi.DeleteObject.argtypes = [w.HANDLE]
gdi.DeleteObject.restype = w.BOOL
gdi.CreateFontW.argtypes = [c.c_int]*5 + [w.DWORD]*8 + [w.LPCWSTR]
gdi.CreateFontW.restype = w.HANDLE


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


def measure(hwnd, pid, caption, dpi, owner_drawn=False):
    dc = u.GetDC(hwnd)
    need(dc, "Could not obtain a measurement device context")
    font = None
    own_font = None
    previous = None
    try:
        if owner_drawn:
            # Mirror the dashboard's owner-drawn overlay action (Segoe UI 14dp, weight 650).
            own_font = gdi.CreateFontW(-((14*dpi+48)//96), 0, 0, 0, 650,
                                       0, 0, 0, 1, 0, 0, 5, 0, "Segoe UI")
            need(own_font, "Could not create the dashboard font")
            font = own_font
        else:
            font = send(hwnd, pid, 0x0031)   # WM_GETFONT for the native selector.
        if font:
            previous = gdi.SelectObject(dc, font)
            need(previous and previous != c.c_void_p(-1).value, "Could not select the control font")
        rect = w.RECT(0, 0, 4096, 200)
        buf = c.create_unicode_buffer(caption)
        need(u.DrawTextW(dc, buf, -1, c.byref(rect), 0x0C20) > 0,
             "Windows could not measure the control caption")
        return rect.right - rect.left
    finally:
        if previous and previous != c.c_void_p(-1).value:
            gdi.SelectObject(dc, previous)
        if own_font:
            gdi.DeleteObject(own_font)
        u.ReleaseDC(hwnd, dc)


def responsive(hwnd, button, selector, pid, title, caption, language, tag):
    dpi = u.GetDpiForWindow(hwnd)
    need(72 <= dpi <= 240, "Unexpected hosted dashboard DPI")
    origins = []
    for width, want_compact in ((760, True), (1100, False), (760, True)):
        need(owns(hwnd, pid) and u.SetWindowPos(hwnd, None, 0, 0, width*dpi//96, 660*dpi//96, 0x16),
             "Cannot resize the owned dashboard")
        send(hwnd, pid, 0)  # Drain the app's resize handling, no external window input.
        client = w.RECT()
        need(u.GetClientRect(hwnd, c.byref(client)) and client.bottom > 400,
             "Unexpected dashboard client size")
        need((client.right*96//dpi < 828) == want_compact, "Did not reach the expected layout breakpoint")
        positions = []
        for child in (button, selector):
            rect = w.RECT()
            need(owns(child, pid) and u.IsWindowVisible(child) and u.GetWindowRect(child, c.byref(rect)),
                 "Native control vanished during resize")
            left, right = w.POINT(rect.left, rect.top), w.POINT(rect.right, rect.bottom)
            need(u.ScreenToClient(hwnd, c.byref(left)) and u.ScreenToClient(hwnd, c.byref(right)),
                 "Could not map native control to the client")
            need(0 <= left.x < right.x <= client.right and 0 <= left.y < right.y <= client.bottom,
                 "Native control rectangle was clipped by the dashboard")
            positions.append((left.x, left.y, right.x, right.y))
        need(positions[1][3] < positions[0][1] and window_text(hwnd, pid) == title and
             window_text(button, pid) == caption, "Controls overlap or lost their localized captions")
        button_room = positions[0][2] - positions[0][0] - (8*dpi+95)//96
        selector_room = (positions[1][2] - positions[1][0] -
                         u.GetSystemMetricsForDpi(2, dpi) - (8*dpi+95)//96)
        button_fit = measure(button, pid, caption, dpi, owner_drawn=True) <= button_room
        selector_fit = measure(selector, pid, language, dpi) <= selector_room
        print(f"FRAMEPRESET_TEXT_FIT locale={tag} dp={client.right*96//dpi} "
              f"button={int(button_fit)} selector={int(selector_fit)}", flush=True)
        need(button_fit and selector_fit, f"{tag}: localized overlay or selector text needs more room")
        origins.append(positions[0][0])
    need(origins[1] > origins[0] and origins[2] == origins[0], "Sidebar did not restore the compact control position")


def assert_locale(exe, cwd, idx, locale):
    tag, language, title, start = locale
    with subprocess.Popen([exe, "--language", tag], cwd=cwd) as p:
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
            for item, language in enumerate(EXPECTED):
                n = send(selector, p.pid, 0x0149, item)
                need(0 < n < 128, f"{tag}: invalid native selector label length")
                buf = c.create_unicode_buffer(n+1)
                need(send(selector, p.pid, 0x0148, item, c.addressof(buf)) == n and buf.value == language[1],
                     f"{tag}: native selector label {item} differs")
            responsive(hwnd, button, selector, p.pid, title, start, language, tag)
            need(owns(hwnd, p.pid) and u.PostMessageW(hwnd, 0x0010, 0, 0), "Cannot close fixture window")
            need(p.wait(timeout=8) == 0, f"{tag}: installed application did not exit normally")
        finally:
            if p.poll() is None:
                p.kill()
                p.wait(timeout=5)
    print(f"FRAMEPRESET_INSTALLED_LOCALE_PASS {tag}", flush=True)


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
        try:
            subprocess.run([setup, *common, "/SP-", f"/DIR={target}"], check=True, timeout=90)
            exe = target / "FramePreset.exe"
            need(hashlib.sha256(exe.read_bytes()).hexdigest() == expected, "Installed EXE differs from build receipt")
            for i, locale in enumerate(EXPECTED):
                assert_locale(exe, cwd, i, locale)
            need(not list(cwd.iterdir()), "Dashboard wrote unexpected working-directory contents")
        finally:
            if target.is_dir():
                uninstall, = target.glob("unins*.exe")
                subprocess.run([uninstall, *common], check=True, timeout=90)
        need(not (target / "FramePreset.exe").exists(), "Installed executable remains")
        print("FRAMEPRESET_INSTALLED_LOCALE_TEXT_PASS 10/10 measured_font=yes transitions=3", flush=True)


if __name__ == "__main__":
    main()
