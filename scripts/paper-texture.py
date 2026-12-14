"""Makes the paper fibre tiles for the desktop Paper theme (ui/css/paper.css):
ui/img/paper-light.webp (brown fibres for the cream paper) and ui/img/paper-dark.webp (pale fibres for the
dark brown paper). 512px tiles that wrap at the edges; only alpha varies, the page colour shows through.
Run from the repository root: python scripts/paper-texture.py (needs numpy and Pillow)."""
import numpy as np, math, random
from PIL import Image, ImageDraw, ImageFilter
N=512; rng=np.random.default_rng(7); random.seed(7)
def mottle(cells):
    g=rng.random((cells,cells))
    g=np.tile(g,(3,3))
    im=Image.fromarray((g*255).astype('uint8')).resize((N*3,N*3),Image.BICUBIC)
    a=np.asarray(im,dtype=np.float32)[N:2*N,N:2*N]/255
    return a
m=0.6*mottle(6)+0.4*mottle(14)
m=(m-m.min())/(m.max()-m.min())
def fibres(count, lmin, lmax, amin, amax, width=1):
    im=Image.new('L',(N,N),0); d=ImageDraw.Draw(im)
    for _ in range(count):
        x,y=random.random()*N,random.random()*N; ang=random.random()*math.pi; L=random.uniform(lmin,lmax)
        a=int(random.uniform(amin,amax)); bend=random.uniform(-.4,.4)
        pts=[]; 
        for k in range(6):
            t=k/5; an=ang+bend*t
            pts.append((x+math.cos(an)*L*t, y+math.sin(an)*L*t))
        for dx in (-N,0,N):
            for dy in (-N,0,N):
                d.line([(p[0]+dx,p[1]+dy) for p in pts],fill=a,width=width)
    return np.asarray(im.filter(ImageFilter.GaussianBlur(.5)),dtype=np.float32)/255
fine=fibres(2200,4,18,40,110)
long=fibres(260,20,60,30,80)
def save(name,rgb,ma,fa,la):
    alpha=np.clip(m*ma + fine*fa + long*la,0,1)
    arr=np.zeros((N,N,4),np.uint8); arr[...,:3]=rgb; arr[...,3]=(alpha*255).astype(np.uint8)
    Image.fromarray(arr,'RGBA').save(f'ui/img/{name}.webp',quality=80,method=6)
save('paper-light',(110,80,50),.07,.15,.12)
save('paper-dark',(235,215,185),.03,.08,.07)
