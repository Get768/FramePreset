"""Verify the official no-music Castout upload and observe an isolated game window."""
from hashlib import sha256
from http.cookiejar import CookieJar
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path
from shutil import copyfile
from urllib.parse import urlencode, urlsplit
import json
import sys
import tempfile
import zipfile


spec = spec_from_file_location("restricted_fixture", Path(__file__).with_name("test-official-itch-headless.py"))
probe = module_from_spec(spec)
spec.loader.exec_module(probe)
guest = probe.guest
need = probe.need
guest.ORIGIN = "https://securas.itch.io"
SIZE = 15812475
DIGEST = "854d463c2544a33ffd7a7ee5b11b23f72cf7b96eacd642b100c6f95beb7bfe5d"
LEAVES = {
    "castout.exe": (28345856, "cad61e55f73b033dc68d96f1a14b8927e8feb497d984b34db631acbef2519977"),
    "castout.pck": (14254836, "f5ca861e7efe6f5572f0eeac6851fe9720a6f996dee7c3837c18359efb1ff878"),
}


def original():
    session = guest.web.build_opener(guest.NoRedirect(), guest.web.HTTPCookieProcessor(CookieJar()))
    host = "securas.itch.io"
    page = guest.ORIGIN + "/castout"
    html = guest.fetch(session, page, host, 512_000)
    need(b'data-upload_id="1233750"' in html and b'No music or SFX' in html, "Public Windows upload changed")
    form = guest.page(html)
    body = urlencode({"csrf_token": form.token}).encode()
    endpoint = page + "/file/1233750?source=view_game&as_props=1&after_download_lightbox=true"
    release = json.loads(guest.fetch(session, endpoint, host, 64_000, body, page))
    info = str(release.get("lightbox") or "").lower()
    need(not any(release.get(k) for k in ("errors", "lightbox_type", "external"))
         and (not info or ("follow" in info and "download" in info))
         and not any(k in info for k in ("quarantine", "warning", "consent", "captcha", "verify")),
         "Guest flow stopped at an actionable notice")
    link = release.get("url", "")
    domain = urlsplit(link).hostname
    need(domain in {guest.CDN, "uploads.itch.zone", "cdn.itch.io", "w3g3a5v6.ssl.hwcdn.net"},
         "The signed file did not point to a recognized itch CDN")
    raw = guest.fetch(session, link, domain, SIZE)
    need(len(raw) == SIZE and sha256(raw).hexdigest() == DIGEST, "Official game ZIP differs from exact pin")
    return raw


def run(scratch, control):
    raw = original()
    with tempfile.TemporaryDirectory(prefix="FramePreset Castout ", dir=scratch) as area:
        root = Path(area)
        probe.prepare_owned_scratch(root, scratch)
        control_run = root / "Control"
        control_run.mkdir()
        copyfile(control, control_run / control.name)
        dll = "framepreset_control_dll.dll"
        copyfile(control.with_name(dll), control_run / dll)
        probe.sample(control_run / control.name, control_run, control=True)
        game = root / "Game"
        game.mkdir()
        archive = root / "castout.zip"
        archive.write_bytes(raw)
        with zipfile.ZipFile(archive) as z:
            need(sorted(z.namelist()) == sorted(LEAVES), "Unexpected Castout package layout")
            for name, (size, digest) in LEAVES.items():
                entry = z.getinfo(name)
                need(entry.file_size == size, "Castout leaf size mismatch")
                contents = z.read(entry)
                need(sha256(contents).hexdigest() == digest, "Castout leaf digest mismatch")
                (game / name).write_bytes(contents)
        probe.sample(game / "castout.exe", game, castout=True)


if __name__ == "__main__":
    run(*(Path(x).resolve() for x in sys.argv[1:]))
