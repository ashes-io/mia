"""Interlocked blades: n congruent pieces around a free middle."""
from math import *
def poly(n,R,rot): return [(12+R*cos(rot+2*pi*i/n),12+R*sin(rot+2*pi*i/n)) for i in range(n)]
def hit(p,d,out):
    best=None
    for a,b in zip(out,out[1:]+out[:1]):
        ex,ey=b[0]-a[0],b[1]-a[1]; det=d[0]*-ey+d[1]*ex
        if abs(det)<1e-12: continue
        qx,qy=a[0]-p[0],a[1]-p[1]; t=(qx*-ey+qy*ex)/det; u=(d[0]*qy-d[1]*qx)/det
        if t>1e-6 and -1e-9<=u<=1+1e-9 and(best is None or t<best): best=t
    return p[0]+d[0]*best,p[1]+d[1]*best
def inset(pts,g):
    "move every side inwards by g"
    n=len(pts); area=sum(a[0]*b[1]-b[0]*a[1] for a,b in zip(pts,pts[1:]+pts[:1])); s=1 if area>0 else -1; L=[]
    for a,b in zip(pts,pts[1:]+pts[:1]):
        dx,dy=b[0]-a[0],b[1]-a[1]; l=hypot(dx,dy); nx,ny=-dy/l*s*g,dx/l*s*g; L.append(((a[0]+nx,a[1]+ny),(dx,dy)))
    o=[]
    for i in range(n):
        (p,d),(q,e)=L[i-1],L[i]; det=d[0]*e[1]-d[1]*e[0]
        if abs(det)<1e-9: o.append(q); continue
        t=((q[0]-p[0])*e[1]-(q[1]-p[1])*e[0])/det; o.append((p[0]+d[0]*t,p[1]+d[1]*t))
    return o
def blades(n,out,r,rot):
    T=poly(n,r,rot); ang=lambda p:atan2(p[1]-12,p[0]-12)%(2*pi); H=[]
    for i in range(n):
        a,b=T[i-1],T[i]; H.append(hit(b,(b[0]-a[0],b[1]-a[1]),out))
    P=[]
    for i in range(n):
        j=(i+1)%n; a0,a1=ang(H[i]),ang(H[j]); span=(a1-a0)%(2*pi)
        mid=sorted(((ang(v)-a0)%(2*pi),v) for v in out if 1e-6<(ang(v)-a0)%(2*pi)<span-1e-6)
        P.append([T[i],H[i]]+[v for _,v in mid]+[H[j],T[j]])
    return P
def path(pts): return 'M'+'L'.join(f'{x:.3f} {y:.3f}' for x,y in pts)+'Z'
def clean(pts):
    "drop points that lie on a straight line between their neighbours"
    o=[]
    for i,p in enumerate(pts):
        a,b=pts[i-1],pts[(i+1)%len(pts)]
        if abs((p[0]-a[0])*(b[1]-a[1])-(p[1]-a[1])*(b[0]-a[0]))>1e-6: o.append(p)
    return o
