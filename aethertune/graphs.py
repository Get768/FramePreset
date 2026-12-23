"""Small sample-index charts for real, bounded measurement histories."""
from __future__ import annotations

from dataclasses import dataclass
import math


@dataclass(frozen=True)
class Series:
    points: tuple[float, ...]
    limit: float
    left: int
    right: int
    top: int
    bottom: int


def layout(values, width: int, height: int, *, ceiling: float | None = None) -> Series:
    """Map sample order to x and measured values to y. Never invent samples."""
    usable=[]
    for value in values:
        if type(value) in (float,int) and math.isfinite(value) and value>=0:
            usable.append(float(value))
    usable=usable[-120:]
    left, right=10,max(12,width-9)
    top,bottom=15,max(17,height-13)
    peak=max(usable,default=0.0)
    maximum=max(1.0,ceiling if ceiling is not None else peak*1.1)
    points=tuple(coord for index,value in enumerate(usable) for coord in (
        left+(right-left)*index/max(1,len(usable)-1),
        bottom-(bottom-top)*min(maximum,value)/maximum))
    return Series(points, maximum, left, right, top, bottom)


def draw(canvas, values, *, ceiling: float | None = None,
         empty: str, suffix: str, line: str = "#48E7EF", fill: str = "#112C32"):
    """Draw the peak scale and data. A metric without samples shows only its status."""
    canvas.delete("all")
    w=max(canvas.winfo_width(),40)
    h=max(canvas.winfo_height(),32)
    series=layout(values,w,h,ceiling=ceiling)
    for i in range(5):
        y=series.top+(series.bottom-series.top)*i/4
        canvas.create_line(series.left,y,series.right,y,fill="#26313A",dash=(4,4))
    if len(series.points)<4:
        canvas.create_text(w/2,h/2,text=empty,fill="#AAB4BF",font=("Segoe UI",10),
                           width=max(25,w-25))
        return
    pts=series.points
    canvas.create_polygon(pts[0],series.bottom,*pts,pts[-2],series.bottom,
                          fill=fill,outline="")
    canvas.create_line(*pts,fill=line,width=2,capstyle="round",joinstyle="round")
    canvas.create_oval(pts[-2]-2,pts[-1]-2,pts[-2]+2,pts[-1]+2,fill=line,outline="")
    canvas.create_text(series.right-4,series.top-3,
                       text=f"{series.limit:.0f}{suffix}",fill="#B6C2CC",
                       anchor="se",font=("Consolas",8))
