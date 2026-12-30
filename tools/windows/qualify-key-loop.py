import hashlib, http.cookiejar, json, os, re, html, urllib.parse, urllib.request, zipfile, io
from pathlib import Path, PurePosixPath
assert os.environ.get("GITHUB_REPOSITORY")=="Get768/FramePreset"
assert os.environ.get("GITHUB_REF")=="refs/heads/rust-key-loop-launch-qa-wip"
assert os.environ.get("RUNNER_ENVIRONMENT")=="github-hosted"
u="https://sengimah.itch.io/key-loop"
jar=http.cookiejar.CookieJar()
op=urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
page=op.open(u,timeout=30).read().decode()
token=html.unescape(re.search(r'name="csrf_token" value="([^"]+)',page)[1])
assert re.search(r'data-upload_id="14533482" class="button download_btn"',page)
req=urllib.request.Request(u+"/file/14533482?source=game_download",data=urllib.parse.urlencode({"csrf_token":token}).encode(),headers={"X-Requested-With":"XMLHttpRequest","Referer":u})
response=json.load(op.open(req,timeout=30))
assert not response.get("external") and response.get("url","").startswith("https://")
data=op.open(response["url"],timeout=90).read(80*1024*1024+1)
assert len(data)<=80*1024*1024 and hashlib.sha256(data).hexdigest()=="65a5afd340233b5d79a978c0a07177470fe23828b6f849fcbb37d3d3f0dc7efd"
root=Path(os.environ["RUNNER_TEMP"])/"fp-key-loop"
assert not root.exists()
root.mkdir()
with zipfile.ZipFile(io.BytesIO(data)) as z:
    seen=set()
    assert sum(i.file_size for i in z.infolist())<512*1024*1024
    for i in z.infolist():
        p=PurePosixPath(i.filename)
        assert not p.is_absolute() and ".." not in p.parts and ":" not in i.filename and "\\" not in i.filename
        assert p.parts and p.parts[0]=="Key Loop"
        key=i.filename.lower()
        assert key not in seen; seen.add(key)
    z.extractall(root)
exe=root/"Key Loop"/"Key Loop.exe"
assert exe.is_file() and (exe.parent/"UnityPlayer.dll").is_file() and (exe.parent/"Key Loop_Data").is_dir()
print("FRAMEPRESET_ITCH_ARCHIVE_PASS sha256=65a5afd340233b5d79a978c0a07177470fe23828b6f849fcbb37d3d3f0dc7efd unity_files=yes")
