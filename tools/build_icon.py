"""Build the original FramePreset icon with no graphics dependencies."""
from __future__ import annotations

from pathlib import Path
import math
import struct
import zlib

SIZES = (16, 24, 32, 48, 64, 128, 256)
BLACK = (7, 10, 14)
LINE = (33, 54, 60)
CYAN = (48, 239, 249)
TEAL = (17, 119, 130)
WHITE = (237, 247, 251)

def distance(x, y, a, b):
    dx,dy=b[0]-a[0],b[1]-a[1]
    t=max(0.0,min(1.0,((x-a[0])*dx+(y-a[1])*dy)/(dx*dx+dy*dy)))
    return math.hypot(x-a[0]-t*dx,y-a[1]-t*dy)

def shade(x, y):
    edge=math.hypot(max(0,abs(x-32)-20),max(0,abs(y-32)-20))
    if edge>9:
        return (0,0,0,0)
    color=LINE if edge>7 or x<4.2 or y<4.2 or x>59.8 or y>59.8 else BLACK
    if 13<=x<=49 and (abs(y-26)<0.6 or abs(y-39)<0.6 or abs(y-49)<0.6):
        color=LINE
    if (12<=x<=21 and abs(y-15)<1.6) or (abs(x-13)<1.5 and 15<=y<=21):
        color=TEAL
    if (43<=x<=52 and abs(y-49)<1.6) or (abs(x-51)<1.5 and 43<=y<=49):
        color=TEAL
    path=((12,43),(23,33),(31,38),(46,20),(52,20))
    if any(distance(x,y,a,b)<=2 for a,b in zip(path,path[1:])):
        color=CYAN
    if math.hypot(x-51,y-20)<2.5:
        color=WHITE
    return (*color,255)

def png_chunk(tag, body):
    return struct.pack(">I",len(body))+tag+body+struct.pack(">I",zlib.crc32(tag+body))

def render(size):
    raw=bytearray()
    for y in range(size):
        raw.append(0)
        for x in range(size):
            samples=[shade((x+xx)*64/size,(y+yy)*64/size)
                     for yy in (0.25,0.75) for xx in (0.25,0.75)]
            colored=[p for p in samples if p[3]]
            if not colored:
                raw.extend((0,0,0,0))
            else:
                raw.extend(sum(p[i] for p in colored)//len(colored) for i in range(3))
                raw.append(255*len(colored)//4)
    header=struct.pack(">IIBBBBB",size,size,8,6,0,0,0)
    return (b"\x89PNG\r\n\x1a\n"+png_chunk(b"IHDR",header)
            +png_chunk(b"IDAT",zlib.compress(raw,9))+png_chunk(b"IEND",b""))

def icon():
    blocks=[render(size) for size in SIZES]
    offset=6+16*len(blocks)
    entries=[]
    for size,block in zip(SIZES,blocks):
        n=size if size<256 else 0
        entries.append(struct.pack("<BBBBHHII",n,n,0,0,1,32,len(block),offset))
        offset+=len(block)
    return struct.pack("<HHH",0,1,len(blocks))+b"".join(entries+blocks)

if __name__=="__main__":
    target=Path(__file__).resolve().parents[1]/"assets"/"framepreset.ico"
    target.parent.mkdir(exist_ok=True)
    target.write_bytes(icon())
    print(target)
