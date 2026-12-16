#!/usr/bin/env python3
"""Draws the ink plum (墨梅) masks for the Paper theme: ui/img/ink/plum-branch.webp, plum-flowers.webp, seal.webp.
Usage: python3 scripts/ink-plum.py <path to Noto Serif SC .ttf>   (needs numpy, scipy, pillow)
The branch and blossoms are alpha-only masks; ui/css/paper.css colours them with --plum-ink and --plum."""
import sys, os
import numpy as np, math, random
from PIL import Image, ImageDraw, ImageFilter
from scipy.ndimage import gaussian_filter, zoom
OUT=os.path.join(os.path.dirname(__file__),'..','ui','img','ink')+os.sep
rs=np.random.RandomState(7)

def fbm1(n, octaves, seed, base=8):
    r=np.random.RandomState(seed); out=np.zeros(n)
    for o in range(octaves):
        k=base*2**o; pts=r.rand(k+3)
        xs=np.linspace(0,k,n); i=xs.astype(int); f=xs-i; f=f*f*(3-2*f)
        out+=(pts[i]*(1-f)+pts[i+1]*f)/2**o
    return out/ (2-2**(1-octaves))

def noise2(h,w,scale,seed):
    seed=abs(int(seed))%(2**31)
    r=np.random.RandomState(seed); s=r.rand(max(2,h//scale+2),max(2,w//scale+2))
    z=zoom(s,(h/(s.shape[0]-1)*1.0,w/(s.shape[1]-1)),order=3)[:h,:w]
    return (z-z.min())/(z.max()-z.min()+1e-9)

def save_mask(a,name):
    a=np.clip(a,0,1); h,w=a.shape
    rgba=np.zeros((h,w,4),np.uint8); rgba[...,:3]=0; rgba[...,3]=(a*255).astype(np.uint8)
    Image.fromarray(rgba,'RGBA').save(OUT+name+'.webp',quality=82,method=6)

# ---------- brush stroke helpers ----------
def stroke(arr, pts, w0, w1, dens=1.0, dry=0.0, seed=0, ss=2):
    H,W=arr.shape; r=np.random.RandomState(abs(seed)%(2**31))
    img=Image.new('L',(W*ss,H*ss),0); d=ImageDraw.Draw(img)
    n=len(pts); nb=max(5,int(max(w0,w1)*1.6))
    offs=np.linspace(-1,1,nb); balpha=0.86+0.14*r.rand(nb)
    noise=[fbm1(n,4,r.randint(1e9),base=max(2,n//25)) for _ in range(nb)]
    for j in range(nb):
        prev=None
        for i in range(n):
            t=i/max(1,n-1); w=w0+(w1-w0)*t
            if i>0 and i<n-1:
                (x0,y0),(x1,y1)=pts[i-1],pts[i+1]
            else:
                (x0,y0),(x1,y1)=pts[max(0,i-1)],pts[min(n-1,i+1)]
            L=math.hypot(x1-x0,y1-y0)+1e-9; nx,ny=-(y1-y0)/L,(x1-x0)/L
            x=pts[i][0]+nx*offs[j]*w; y=pts[i][1]+ny*offs[j]*w
            keep = noise[j][i] > dry*(0.3+0.7*t)*(0.5+0.8*abs(offs[j]))
            if prev and keep:
                d.line([prev[0]*ss,prev[1]*ss,x*ss,y*ss],fill=int(255*balpha[j]),width=max(2,int(2*w*ss/nb)+2))
            prev=(x,y)
    m=np.asarray(img.resize((W,H),Image.LANCZOS),float)/255
    m=gaussian_filter(m,1.0)*(0.85+0.15*noise2(H,W,5,seed))
    np.maximum(arr,m*dens,out=arr)

def polyline(pts,step=2.0,jit=0.6,seed=0):
    r=random.Random(seed); out=[]
    for (a,b) in zip(pts,pts[1:]):
        L=math.hypot(b[0]-a[0],b[1]-a[1]); n=max(2,int(L/step))
        for i in range(n):
            t=i/n; out.append((a[0]+(b[0]-a[0])*t+r.uniform(-jit,jit),a[1]+(b[1]-a[1])*t+r.uniform(-jit,jit)))
    out.append(pts[-1]); 
    # smooth a little
    sm=[out[0]]+[((out[i-1][0]+out[i][0]+out[i+1][0])/3,(out[i-1][1]+out[i][1]+out[i+1][1])/3) for i in range(1,len(out)-1)]+[out[-1]]
    return sm

def path(x,y,ang,length,curv,step=2.0,seed=0):
    r=random.Random(seed); pts=[]
    for i in range(int(length/step)):
        pts.append((x,y)); ang+=curv+r.uniform(-0.006,0.006)
        x+=math.cos(ang)*step; y+=math.sin(ang)*step
    return pts,ang

# ---------- plum ----------
def plum(W=1400,H=1000,seed=3,name='plum'):
    br=np.zeros((H,W)); rnd=random.Random(seed)
    fl=Image.new('L',(W*2,H*2),0); fd=ImageDraw.Draw(fl); st=Image.new('L',(W*2,H*2),0); sd=ImageDraw.Draw(st)
    trunk=[(-40,110),(250,215),(430,200),(650,330),(830,318),(1010,440),(1120,470)]
    stroke(br,polyline(trunk,seed=1),30,9,dens=0.95,dry=0.45,seed=11)
    twigs=[([(430,200),(520,120),(690,62)],9,3), ([(650,330),(700,470),(770,560),(905,600)],10,3),
           ([(830,318),(905,220),(1050,170)],8,2.5), ([(250,215),(300,330),(280,420)],8,2.5),
           ([(520,120),(560,30)],4,1.8), ([(700,470),(640,560)],4,1.6), ([(905,220),(990,250)],3.5,1.5),
           ([(1010,440),(1060,360)],4,1.6), ([(770,560),(800,680)],4,1.5), ([(1050,170),(1150,140)],3,1.2)]
    for i,(p,a,b) in enumerate(twigs): stroke(br,polyline(p,seed=i+20),a,b,dens=0.9,dry=0.35,seed=30+i)
    blossoms=[(560,128,24),(690,62,20),(612,90,15),(470,175,22),(730,520,25),(905,600,22),(830,585,16),(640,560,14),
              (905,222,23),(1000,190,20),(1050,170,13),(1150,140,11),(300,330,22),(280,420,16),(1060,360,19),(800,680,13),(560,30,11),(990,250,12)]
    for (x,y,r) in blossoms:
        x*=2;y*=2;r*=2
        if r<28:
            fd.ellipse([x-r*0.5,y-r*0.55,x+r*0.5,y+r*0.55],fill=225); continue
        a0=rnd.uniform(0,6.28)
        for p in range(5):
            a=a0+p*1.2566+rnd.uniform(-.12,.12); cx=x+math.cos(a)*r*0.52; cy=y+math.sin(a)*r*0.52; pr=r*rnd.uniform(0.46,0.54)
            fd.ellipse([cx-pr,cy-pr,cx+pr,cy+pr],fill=rnd.randint(165,215))
        for p in range(9):
            a=rnd.uniform(0,6.28); L=r*rnd.uniform(0.35,0.62)
            ex,ey=x+math.cos(a)*L,y+math.sin(a)*L
            sd.line([x,y,ex,ey],fill=210,width=2); sd.ellipse([ex-3.5,ey-3.5,ex+3.5,ey+3.5],fill=240)
        sd.ellipse([x-r*.12,y-r*.12,x+r*.12,y+r*.12],fill=120)
    f=np.asarray(fl.resize((W,H),Image.LANCZOS),float)/255
    f=gaussian_filter(f,1.1)*(0.7+0.3*noise2(H,W,7,seed+9))
    s=np.asarray(st.resize((W,H),Image.LANCZOS),float)/255
    br=br*(1-0.85*np.clip(f*1.5,0,1)); br=np.maximum(br,s*0.85)
    save_mask(br,name+'-branch'); save_mask(f,name+'-flowers')


from PIL import ImageFont
def seal(text, out, size=240, cols=1, white=True):
    S=size*2; img=Image.new('L',(S,S),0); d=ImageDraw.Draw(img)
    d.rounded_rectangle([10,10,S-10,S-10],radius=26,fill=255)
    f=ImageFont.truetype(sys.argv[1], int(S*0.40) if len(text)>1 else int(S*0.66)); f.set_variation_by_axes([900])
    txt=Image.new('L',(S,S),0); td=ImageDraw.Draw(txt)
    if len(text)==2:   # stacked, read top to bottom
        for i,ch in enumerate(text):
            td.text((S/2,S*(0.30+0.40*i)),ch,font=f,fill=255,anchor='mm',stroke_width=5,stroke_fill=255)
    else:
        td.text((S/2,S*0.5),text,font=f,fill=255,anchor='mm',stroke_width=5,stroke_fill=255)
    t=np.asarray(txt,float)/255; t=t if white else t
    m=np.asarray(img,float)/255
    # inner border line for 朱文 frame feel
    fr=Image.new('L',(S,S),0); ImageDraw.Draw(fr).rounded_rectangle([34,34,S-34,S-34],radius=14,outline=255,width=7)
    fr=np.asarray(fr,float)/255
    r=np.random.RandomState(len(text)+3)
    nz=gaussian_filter(r.rand(S,S),2.2); nz=(nz-nz.min())/(nz.max()-nz.min())
    big=gaussian_filter(r.rand(S//8,S//8),1.5); big=np.kron(big,np.ones((8,8)))[:S,:S]; big=(big-big.min())/(big.max()-big.min())
    alpha=m*(1-np.clip(t*1.0,0,1))*(1-fr*0.95)
    alpha*=np.clip((nz*0.6+big*0.4-0.18)*3,0,1)**0.5   # worn ink
    alpha=np.clip(alpha*0.95,0,1)
    a=Image.fromarray((alpha*255).astype(np.uint8)).resize((size,size),Image.LANCZOS)
    rgba=Image.new('RGBA',(size,size),(178,52,38,0)); rgba.putalpha(a)
    rgba.resize((120,120),Image.LANCZOS).save(out,quality=88,method=6)

if __name__ == '__main__':
    plum()
    seal('余音', OUT + 'seal.webp')
