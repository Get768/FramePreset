"""Acquire the public guest Windows upload without storing its signed download URL."""
from hashlib import sha256
from html.parser import HTMLParser
from http.cookiejar import CookieJar
from pathlib import Path
import json
import subprocess
import sys
import tempfile
from urllib.parse import urlencode, urljoin, urlsplit
import urllib.request as web
import zipfile

ORIGIN = "https://cookiera.itch.io"
CDN = "itchio-mirror.cb031a832f44726753d6267436f3b414.r2.cloudflarestorage.com"
ARCHIVE_SIZE = 23_853_459
ARCHIVE = "a1b81b26bb7f9262c27365ee69b2d25f01442f75601be9c65e7ec8a8e9bdab4b"
LEAVES = {
    "ODJ1008.exe": "e97a83f857a6521333f610e039aa7029e0b8762c83386ac413dfc42881daec6d",
    "UnityPlayer.dll": "73ad936118b0091a1228466c952671ed5920881622ed4c06ab3602e026d694f5",
    "ODJ1008_Data/boot.config": "25202c8f0caa8139d220c1db829ac0445de52047059b03c920c7d145ddfeb4ba",
}


def need(ok, what):
    if not ok:
        raise RuntimeError(what)


def allowed(url, host):
    p = urlsplit(url)
    return p.scheme == "https" and p.netloc == host and not p.fragment


class NoRedirect(web.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


class Page(HTMLParser):
    token = None
    windows_upload = False

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if tag == "meta" and values.get("name") == "csrf_token":
            self.token = values.get("value")
        if tag == "a" and values.get("data-upload_id") == "6315135" and "download_btn" in values.get("class", "").split():
            self.windows_upload = True


def fetch(guest, url, host, cap, data=None, referer=None):
    need(allowed(url, host), "Unexpected download host")
    headers = {"User-Agent": "FramePreset fixture qualification"}
    if data is not None:
        headers |= {"Referer": referer, "X-Requested-With": "XMLHttpRequest", "Origin": ORIGIN}
    try:
        req = web.Request(url, data=data, headers=headers)
        with guest.open(req, timeout=30) as reply:
            need(reply.status == 200 and allowed(reply.url, host), "Guest endpoint did not return HTTP 200")
            body = reply.read(cap + 1)
    except OSError:
        raise RuntimeError("The official guest endpoint was unavailable") from None
    need(len(body) <= cap, "Unexpected response size")
    return body


def page(body):
    p = Page()
    p.feed(body.decode("utf-8"))
    need(p.token and len(p.token) < 1024, "Missing guest form token")
    return p


def archive_bytes():
    guest = web.build_opener(NoRedirect(), web.HTTPCookieProcessor(CookieJar()))
    purchase = ORIGIN + "/simple/purchase"
    entry = page(fetch(guest, purchase, "cookiera.itch.io", 512_000))
    response = json.loads(fetch(guest, ORIGIN + "/simple/download_url", "cookiera.itch.io", 32_000,
                                urlencode({"csrf_token": entry.token}).encode(), purchase))
    url = urljoin(purchase, response.get("url", ""))
    need(allowed(url, "cookiera.itch.io") and urlsplit(url).path.startswith("/simple/download/"),
         "Expected the published free guest download page")
    files = page(fetch(guest, url, "cookiera.itch.io", 512_000))
    need(files.windows_upload, "Pinned Windows release is not offered")
    release = json.loads(fetch(guest, ORIGIN + "/simple/file/6315135?source=game_download",
                               "cookiera.itch.io", 32_000, urlencode({"csrf_token": files.token}).encode(), url))
    need(not any(release.get(k) for k in ("errors", "lightbox", "lightbox_type", "external")),
         "Guest download stopped instead of dismissing the site's notice")
    return fetch(guest, release.get("url", ""), CDN, ARCHIVE_SIZE)


def main(app, scratch):
    data = archive_bytes()
    need(len(data) == ARCHIVE_SIZE and sha256(data).hexdigest() == ARCHIVE, "Official game ZIP differs from its pin")
    with tempfile.TemporaryDirectory(prefix="FramePreset itch ", dir=scratch) as area:
        root = Path(area)
        archive = root / "odj.zip"
        archive.write_bytes(data)
        game = root / "Проверка 東京"
        game.mkdir()
        entries = {}
        with zipfile.ZipFile(archive) as z:
            need(len(z.infolist()) == 155 and sum(not item.is_dir() for item in z.infolist()) == 141, "Official archive layout changed")
            for name, digest in LEAVES.items():
                entry = z.getinfo(name)
                need(0 < entry.file_size <= 35_000_000, "Selected file exceeds the bound")
                content = z.read(entry)
                need(sha256(content).hexdigest() == digest, "Official file differs from its pin")
                out = game / name
                out.parent.mkdir(exist_ok=True)
                out.write_bytes(content)
                entries[out] = (digest, out.stat().st_mtime_ns)
        args = [app, "--standalone-unity-check", game / "ODJ1008.exe"]
        result = subprocess.run(args, cwd=root, capture_output=True, timeout=15)
        need(result.returncode == 0 and b"Unity standalone x64: monitoring only" in result.stdout,
             "Real published Windows executable did not classify as monitor-only")
        need(all((sha256(p.read_bytes()).hexdigest(), p.stat().st_mtime_ns) == before
                 for p, before in entries.items()), "Game files changed during classification")
        need({p for p in game.rglob("*") if p.is_file()} == set(entries), "Unexpected game directory writes")
    print("FRAMEPRESET_OFFICIAL_ITCH_CLASSIFIER_PASS game=Simple real_windows_files=yes monitoring_only=yes files_unchanged=yes launched_game=no")


if __name__ == "__main__":
    main(*(Path(x).resolve() for x in sys.argv[1:]))
