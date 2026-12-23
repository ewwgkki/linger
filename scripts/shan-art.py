"""Draws the torn-paper scenery of the 山水 theme (desktop: ui/css/shan.css, phone: ui/css/mobile-shan.css) into ui/img/shan/:
torn-paper mountains, a watercolour branch, the paper grain tiles, the torn edges of the sidebar and the
player bar, brushed swatches for the current item, the torn cover frame and the picture songs without a
cover get. Everything is generated from fixed seeds, no source pictures.
Run from the repository root: python scripts/shan-art.py (needs numpy, scipy and Pillow)."""
import numpy as np, math
from PIL import Image
from scipy.ndimage import gaussian_filter as G, zoom, map_coordinates
OUT='ui/img/shan/'
def rs(s): return np.random.RandomState(abs(int(s))%2**31)
def norm(a): return (a-a.min())/(a.max()-a.min()+1e-9)
def n2(h,w,sc,seed,wrap=False):
    H=max(2,int(round(h/sc)))+1; W=max(2,int(round(w/sc)))+1
    if wrap:
        s=rs(seed).rand(H-1,W-1); s=np.pad(s,((3,4),(3,4)),mode='wrap')
        yy=np.arange(h)/h*(H-1)+3; xx=np.arange(w)/w*(W-1)+3
        return map_coordinates(s,np.meshgrid(yy,xx,indexing='ij'),order=3)
    s=rs(seed).rand(H+3,W+3)
    im=Image.fromarray(s.astype(np.float32)).resize((int((W+3)*w/(W-1))+1,int((H+3)*h/(H-1))+1),Image.BICUBIC)
    a=np.asarray(im); return a[2:2+h,2:2+w].astype(np.float32)
def fbm2(h,w,sc,seed,o=5,wrap=False):
    t=0;k=1;z=0
    for i in range(o):
        if sc/2**i<1.2: break
        t=t+k*n2(h,w,sc/2**i,seed+i*17,wrap); z+=k; k*=.55
    return t/z-.5
def f1(n,sc,seed,o=6,g=.55):
    t=np.zeros(n);k=1
    for i in range(o):
        c=int(n/sc*2**i)+4; p=rs(seed+i*13).rand(c+4)-.5
        x=np.arange(n)/n*(c-1)+1; j=x.astype(int); f=x-j; f=f*f*(3-2*f)
        t+=k*(p[j]*(1-f)+p[j+1]*f); k*=g
    return t
def C(h): h=h.lstrip('#'); return np.array([int(h[i:i+2],16) for i in (0,2,4)],np.float32)
def write(im,name,size=None,q=84):
    if size: im=im.resize(size,Image.LANCZOS)
    im.save(OUT+name+'.webp',quality=q,alpha_quality=min(90,q+6),method=6)
def save(rgb,a,name,size=None,q=84):
    arr=np.dstack([np.clip(rgb,0,255),np.clip(a,0,1)*255]).round().astype(np.uint8)
    write(Image.fromarray(arr,'RGBA'),name,size,q)
# shared rough paper grain, lit from the top left
def grain(h,w,seed,amt=1,wrap=False):
    a=.55*fbm2(h,w,7,seed,3,wrap)+.45*fbm2(h,w,22,seed+5,4,wrap)
    e=(np.roll(a,-1,0)-np.roll(a,1,0))+(np.roll(a,-1,1)-np.roll(a,1,1))
    return e/ e.std()*amt
def over(dst,da,src,sa):
    sa=sa[...,None] if sa.ndim==2 else sa; o=sa+da*(1-sa)
    c=(src*sa+dst*da*(1-sa))/np.maximum(o,1e-6); return c,o
def wash(h,w,seed,cols,edge=None):
    """watercolour pigment: mix of colours, blooms, granulation"""
    m=norm(fbm2(h,w,260,seed,5)); g=fbm2(h,w,6,seed+3,3); b=norm(fbm2(h,w,90,seed+9,5))
    c=cols[0]*(1-m[...,None])+cols[1]*m[...,None]
    blo=np.exp(-((b-.5)/.03)**2)
    c=c*(1-.03*blo[...,None])
    c=c+ (g[...,None]*46) + (b[...,None]-.5)*26
    return c

# ---------- 1. torn-paper mountains ----------
def mountains(name,layers,W=2600,H=1000,left=True):
    dst=np.zeros((H,W,3),np.float32); da=np.zeros((H,W,1),np.float32)
    yy=np.arange(H,dtype=np.float32)[:,None]; xx=np.arange(W)
    for k,L in enumerate(layers):
        s=L['seed']; ridge=np.interp(xx/W,[p[0] for p in L['pts']],[p[1] for p in L['pts']])
        ridge=G(ridge,L.get('sm',26))*H + f1(W,190,s,7,.52)*L['r'] 
        core=ridge+np.abs(f1(W,70,s+3,7,.72))*L['tear']+L['tear']*.22      # where the coloured face starts
        fib=fbm2(H,W,9,s+4,4)*9
        A=np.clip((yy+fib-ridge[None])/1.6+.5,0,1); F=np.clip((yy+fib*.8-core[None])/1.4+.5,0,1)
        sh=G(np.roll(np.roll(A,-10,0),-4,1),13)*L['sh']*(1-A)
        dst,da=over(dst,da,np.full((H,W,3),L['shc'],np.float32),sh*np.ones_like(sh))
        face=wash(H,W,s+20,L['cols'])
        d=np.clip((yy-core[None])/H,0,None)
        face=face*(1-np.exp(-d*28)[...,None]*L.get('edge',.10))
        t=np.clip(d/L['mist'],0,1)[...,None]**1.2
        face=face*(1-t)+L['mistc']*t
        gr=grain(H,W,s+30,L['gr'])[...,None]; face=face+gr
        raw=L['raw']+gr*1.4+fbm2(H,W,14,s+40,4)[...,None]*26
        # tiny shade where the face peels off the white core
        lip=np.exp(-((yy-core[None])/3.5)**2)[...,None]; raw=raw*(1-.10*lip)
        col=raw*(1-F[...,None])+face*F[...,None]
        dst,da=over(dst,da,col,A)
    a=da[...,0]
    a=a*np.clip((H-yy)/ (H*.30),0,1)**1.3            # bottom melts into the page
    if left: a=a*np.clip((xx[None]-0)/(W*.16),0,1)**1.4        # left too
    save(dst,a,name)
P=lambda *a:a
sh1=[P(0,.93),P(.12,.90),P(.24,.80),P(.33,.70),P(.42,.60),P(.50,.50),P(.565,.40),P(.62,.44),P(.69,.33),P(.76,.36),P(.84,.20),P(.92,.13),P(.97,.05),P(1,.06)]
sh2=[P(0,1),P(.2,.95),P(.34,.86),P(.42,.80),P(.50,.76),P(.56,.80),P(.63,.68),P(.68,.63),P(.75,.70),P(.83,.60),P(.9,.52),P(.96,.44),P(1,.41)]
sh3=[P(0,1),P(.25,.985),P(.4,.93),P(.5,.90),P(.6,.93),P(.7,.86),P(.8,.88),P(.9,.79),P(1,.74)]
mountains('mtn-light',[
 dict(seed=11,pts=sh1,r=46,tear=26,sh=.20,shc=C('6b4a2c'),cols=[C('ead6b8'),C('e0c5a0')],raw=C('faf3e6'),mist=.62,mistc=C('efe2cc'),gr=3.2),
 dict(seed=23,pts=sh2,r=50,tear=22,sh=.30,shc=C('5a4634'),cols=[C('8f9f9f'),C('b3b6a8')],raw=C('f8f1e4'),mist=.42,mistc=C('d8d3c2'),gr=3.6,edge=.16),
 dict(seed=37,pts=sh3,r=34,tear=20,sh=.24,shc=C('5a4634'),cols=[C('efe2cb'),C('e8d6b8')],raw=C('fbf5ea'),mist=.3,mistc=C('f1e6d3'),gr=3.2)])
mountains('mtn-dark',[
 dict(seed=11,pts=sh1,r=46,tear=26,sh=.55,shc=C('0a0c0e'),cols=[C('3d434a'),C('4a4a48')],raw=C('8b8374'),mist=.62,mistc=C('2b2e33'),gr=2.6),
 dict(seed=23,pts=sh2,r=50,tear=22,sh=.6,shc=C('07090b'),cols=[C('2c4450'),C('3b5358')],raw=C('958c7b'),mist=.42,mistc=C('262d33'),gr=2.8,edge=.2),
 dict(seed=37,pts=sh3,r=34,tear=20,sh=.55,shc=C('07090b'),cols=[C('33363b'),C('3b3b3b')],raw=C('7d766a'),mist=.3,mistc=C('272a2f'),gr=2.4)])

# phone play page: a valley, high at both sides and low in the middle, where the record hangs in front of it
va=[P(0,.16),P(.07,.10),P(.14,.24),P(.24,.36),P(.36,.50),P(.5,.56),P(.62,.46),P(.72,.34),P(.80,.26),P(.88,.12),P(.95,.05),P(1,.10)]
vb=[P(0,.40),P(.1,.46),P(.2,.42),P(.32,.58),P(.45,.66),P(.56,.70),P(.68,.60),P(.78,.52),P(.86,.56),P(.94,.44),P(1,.40)]
vc=[P(0,.66),P(.15,.62),P(.3,.72),P(.5,.80),P(.65,.76),P(.8,.74),P(.92,.66),P(1,.62)]
VW,VH=1400,760
def valley(d): return [dict(seed=q[0],pts=p,r=q[1],tear=q[2],sm=18,**z) for q,p,z in zip([(211,34,20),(223,34,17),(237,24,15)],(va,vb,vc),d)]
mountains('valley-light',valley([
 dict(sh=.20,shc=C('6b4a2c'),cols=[C('ead6b8'),C('e0c5a0')],raw=C('faf3e6'),mist=.62,mistc=C('efe2cc'),gr=3.2),
 dict(sh=.30,shc=C('5a4634'),cols=[C('8f9f9f'),C('b3b6a8')],raw=C('f8f1e4'),mist=.5,mistc=C('d8d3c2'),gr=3.6,edge=.16),
 dict(sh=.24,shc=C('5a4634'),cols=[C('efe2cb'),C('e8d6b8')],raw=C('fbf5ea'),mist=.3,mistc=C('f1e6d3'),gr=3.2)]),VW,VH,left=False)
mountains('valley-dark',valley([
 dict(sh=.55,shc=C('0a0c0e'),cols=[C('3d434a'),C('4a4a48')],raw=C('8b8374'),mist=.62,mistc=C('2b2e33'),gr=2.6),
 dict(sh=.6,shc=C('07090b'),cols=[C('2c4450'),C('3b5358')],raw=C('958c7b'),mist=.5,mistc=C('262d33'),gr=2.8,edge=.2),
 dict(sh=.55,shc=C('07090b'),cols=[C('33363b'),C('3b3b3b')],raw=C('7d766a'),mist=.3,mistc=C('272a2f'),gr=2.4)]),VW,VH,left=False)

# ---------- 2. watercolour branch ----------
def branch(name,pal,stem,W=1240,H=760,op=1):
    dst=np.zeros((H,W,3),np.float32); da=np.zeros((H,W,1),np.float32)
    Y,X=np.mgrid[0:H,0:W].astype(np.float32)
    wob=fbm2(H,W,40,5,4)*9
    def line(pts,w0,w1):
        nonlocal dst,da
        n=len(pts); m=np.zeros((H,W),np.float32)
        for i in range(n-1):
            (x0,y0),(x1,y1)=pts[i],pts[i+1]; w=w0+(w1-w0)*i/n
            bx0,bx1=int(max(0,min(x0,x1)-12)),int(min(W,max(x0,x1)+12)); by0,by1=int(max(0,min(y0,y1)-12)),int(min(H,max(y0,y1)+12))
            if bx1<=bx0 or by1<=by0: continue
            xs,ys=X[by0:by1,bx0:bx1],Y[by0:by1,bx0:bx1]
            t=np.clip(((xs-x0)*(x1-x0)+(ys-y0)*(y1-y0))/((x1-x0)**2+(y1-y0)**2+1e-6),0,1)
            d=np.hypot(xs-x0-t*(x1-x0),ys-y0-t*(y1-y0)); m[by0:by1,bx0:bx1]=np.maximum(m[by0:by1,bx0:bx1],np.clip(w-d+.5,0,1))
        c=stem+fbm2(H,W,30,71,3)[...,None]*60
        dst,da=over(dst,da,c,m*.88)
    def bez(p0,p1,p2,p3,n=60):
        t=np.linspace(0,1,n)[:,None]; p0,p1,p2,p3=map(np.array,(p0,p1,p2,p3))
        return (1-t)**3*p0+3*(1-t)**2*t*p1+3*(1-t)*t*t*p2+t**3*p3
    def leaf(x,y,ang,L,wd,seed,cols):
        nonlocal dst,da
        ca,sa=math.cos(ang),math.sin(ang)
        dx,dy=X+wob*.25-x,Y+wob*.25-y
        u=(dx*ca+dy*sa)/L; v=(-dx*sa+dy*ca)/L
        v=v-.10*np.sin(np.clip(u,0,1)*math.pi)*(1 if seed%2 else -1)
        uc=np.clip(u,0,1); prof=wd*(np.sin(math.pi*uc**.72)**.85)*(1-.25*uc)
        av=np.abs(v); tooth=((uc*15-av*8)%1)*.020*np.clip(prof/wd*1.6,0,1)
        e=(prof+tooth-av)*L                                   # px inside the edge
        m=np.clip(e/1.5,0,1)*((u>0)&(u<1))
        q=norm(fbm2(H,W,120,seed*3,4)); q2=fbm2(H,W,26,seed*3+1,4); gr=fbm2(H,W,5,seed+2,2)
        c=cols[0]*(1-q[...,None])+cols[1]*q[...,None]
        c=c+q2[...,None]*70+gr[...,None]*26
        c=c*(1-.24*np.exp(-np.clip(e,0,None)/3.2))[...,None]       # pigment gathers at the edge
        c=np.where((v>0)[...,None],c*1.05,c*.955)
        mid=np.exp(-(av*L/1.5)**2); r=(uc*7.5-av*4.6)%1; side=np.exp(-((r-.5)/.055)**2)*(av*L>2)*(e>2)*.55
        c=c*(1-(.36*mid+.30*side))[...,None]
        a=m*(.80+.30*q2+.12*(1-np.exp(-np.clip(e,0,None)/10))*-1)
        dst,da=over(dst,da,c,np.clip(a,0,.95))
    main=bez((700,-20),(640,190),(520,250),(372,620)); line(main,4.2,1.3)
    b2=bez((640,150),(560,190),(430,200),(270,350)); line(b2,2.8,1.1)
    b3=bez((700,-10),(800,60),(850,90),(1010,150)); line(b3,3,1.2)
    b4=bez((560,300),(600,380),(600,430),(575,520)); line(b4,2,1)
    b5=bez((690,20),(540,30),(420,20),(270,60)); line(b5,2.4,1)
    def at(b,t,side,L,wd,s,k,da_=.75):
        i=int(t*(len(b)-2)); p=b[i]; d=b[i+1]-b[i]; an=math.atan2(d[1],d[0])+side*da_
        leaf(p[0],p[1],an,L,wd,s,pal[k%len(pal)])
    s=1
    for b,ts in ((b5,[(.35,-1,120,.25),(.55,1,150,.24),(.8,-1,120,.25),(.97,0,160,.24)]),
                 (b3,[(.3,1,190,.25),(.5,-1,130,.24),(.72,1,170,.26),(.97,0,170,.23)]),
                 (b2,[(.35,-1,170,.26),(.5,1,150,.24),(.72,-1,165,.25),(.8,1,130,.23),(.98,0,175,.24)]),
                 (main,[(.28,1,170,.27),(.42,-1,190,.27),(.62,1,130,.24),(.76,-1,135,.25),(.82,1,140,.24),(.98,0,165,.25)]),
                 (b4,[(.5,-1,105,.25),(.98,0,150,.25)])):
        for t,sd,L,wd in ts: at(b,t,sd,L,wd,s*7+3,s*5//2+s); s+=1
    save(dst,da[...,0]*op,name)
branch('leaf-light',[(C('b99a5c'),C('8c8a5a')),(C('a9a37e'),C('c8a869')),(C('c08f4d'),C('d2b27a')),(C('8f957a'),C('b5a06a'))],C('7a5a38'))
branch('leaf-dark',[(C('8e7440'),C('5f6a55')),(C('6d7663'),C('8f7a4c')),(C('94693a'),C('86734a')),(C('5b6a66'),C('7d7450'))],C('8a6f4e'),op=.9)

# ---------- 3. paper tile (alpha only: dark and light grain) ----------
for nm,amt,bl in (('tile-light',.048,.05),('tile-dark',.042,.045)):
    N=640; g=grain(N,N,3,1,True); m=fbm2(N,N,213,8,4,True)
    v=g*amt*.42+m*bl*2.2
    if nm=='tile-dark': v=v*.75
    rgb=np.where(v[...,None]>0,C('fffaf0'),C('6a4422') if nm=='tile-light' else C('000000'))
    save(rgb,np.abs(v)*(1.0 if nm=='tile-light' else .9)*np.where(v>0,1.5 if nm=='tile-light' else .45,1),nm,q=45)

# ---------- 4. torn strips: sidebar right edge, player top edge ----------
def strip(name,n,th,face,raw,shc,sh,vertical,seed,gr=3):
    """a sheet that ends in a torn edge; drawn horizontal (sheet at the bottom), rotated for the sidebar"""
    H,W=th,n; yy=np.arange(H,dtype=np.float32)[:,None]
    r=G(f1(W,240,seed,7,.6),1.0); r=r-r.mean(); r=H*.52+r*17
    c=r+np.abs(f1(W,60,seed+3,7,.72))*13+4
    fib=fbm2(H,W,8,seed+4,3)*6
    A=np.clip((yy+fib-r[None])/1.5+.5,0,1); F=np.clip((yy+fib*.8-c[None])/1.3+.5,0,1)
    s_=G(np.pad(A,((0,40),(0,0)),mode='edge'),(9,9))[4:H+4]*sh*(1-A)
    g=grain(H,W,seed+9,gr)[...,None]
    col=(raw+g*1.3)*(1-F[...,None])+(face+g)*F[...,None]
    # face fades to transparent so the css colour takes over
    fa=1-np.clip((yy-c[None]-6)/(H-c.max()-8),0,1)
    a=A*np.where(F>.5,fa,1)
    dst,da=over(np.full((H,W,3),shc,np.float32),s_[...,None],col,a)
    arr=np.dstack([np.clip(dst,0,255),np.clip(da[...,0],0,1)*255]).astype(np.uint8)
    im=Image.fromarray(arr,'RGBA')
    if vertical: im=im.transpose(Image.ROTATE_270)
    write(im,name)
strip('side-light',2600,96,C('f0e2cb'),C('fdf7ec'),C('6b4a2c'),.42,True,51)
strip('side-dark',2600,96,C('2b2f35'),C('857c6d'),C('000000'),.75,True,51,2.4)
strip('bar-light',3600,84,C('f3e7d3'),C('fdf7ec'),C('6b4a2c'),.36,False,77)
strip('bar-dark',3600,84,C('2a2e33'),C('857c6d'),C('000000'),.7,False,77,2.4)

# ---------- 5. masks: brushed paper swatch (border-image) and torn square ----------
def swatch(name,W,H,seed,pad=10,amp=7):
    Y,X=np.mgrid[0:H,0:W].astype(np.float32)
    n=fbm2(H,W,46,seed,6)*amp*2.2+fbm2(H,W,8,seed+1,3)*amp*.7
    d=np.minimum(np.minimum(X,W-1-X),np.minimum(Y,H-1-Y))-pad+n
    rr=16; cx=np.maximum(rr+pad-np.minimum(X,W-1-X),0); cy=np.maximum(rr+pad-np.minimum(Y,H-1-Y),0)
    d=np.minimum(d,rr-np.hypot(cx,cy)+n)
    A=np.clip(d/1.4+.5,0,1)
    p=.80+.55*fbm2(H,W,120,seed+5,5)+.10*fbm2(H,W,5,seed+6,2)+.30*np.exp(-np.clip(d,0,None)/3)
    save(np.zeros((H,W,3)),A*p,name)
swatch('sw',560,96,91,8,5); swatch('sw-row',2400,140,95,8,5); swatch('sw-btn',360,112,97,8,4)
# torn square: opaque mask + the white rim drawn on top
def torn(seed=121,N=640):
    Y,X=np.mgrid[0:N,0:N].astype(np.float32)
    n=fbm2(N,N,90,seed,7)*20+fbm2(N,N,10,seed+1,3)*6
    d=np.minimum(np.minimum(X,N-1-X),np.minimum(Y,N-1-Y))-16+n; A=np.clip(d/1.6+.5,0,1)
    F=np.clip((d-9-np.abs(fbm2(N,N,60,seed+7,7))*42)/1.5+.5,0,1); g=grain(N,N,seed+3,3.2)[...,None]
    for nm,raw in (('rim-light',C('fbf4e6')),('rim-dark',C('b3a996'))):
        save(raw+g*1.2,A*(1-F),nm)
    save(np.zeros((N,N,3)),A,'torn')
torn()

# ---------- 6. watercolour pictures (placeholder cover) ----------
def picture(name,sky,ridges,ground,seed,trees=(),sun=None,N=700,tree=C('3c4a4c')):
    Y,X=np.mgrid[0:N,0:N].astype(np.float32); xx=np.arange(N)
    im=wash(N,N,seed,[C(sky[0]),C(sky[1])])
    if sun:
        d=np.hypot(X-sun[0]*N,Y-sun[1]*N)+fbm2(N,N,40,seed+2,4)*9; m=np.clip((sun[2]*N-d)/2,0,1)*.85
        im=im*(1-m[...,None])+(C(sun[3])+fbm2(N,N,50,seed+4,4)[...,None]*40)*m[...,None]
    for k,(pts,c0,c1,mist,r) in enumerate(ridges):
        rd=np.interp(xx/N,[p[0] for p in pts],[p[1] for p in pts]); rd=G(rd,4)*N+f1(N,120,seed+k*31,7,.6)*r
        e=Y+fbm2(N,N,10,seed+k,3)*5-rd[None]; m=np.clip(e/1.8+.5,0,1)
        t=np.clip(e/N/mist,0,1); c=wash(N,N,seed+50+k*9,[C(c0),C(c1)])
        fac=fbm2(N,N,70,seed+k*7+90,6); fac2=np.clip((fac+.02)/.06,0,1)       # facets: lit and shaded slopes
        c=c*(1-.16*fac2*(1-t))[...,None]*(1-.22*np.exp(-np.clip(e,0,None)/4))[...,None]
        a=m*(1-.92*t**1.1)*.94
        im=im*(1-a[...,None])+c*a[...,None]
    if ground:
        e=Y-(.90*N+f1(N,120,seed+77,6)*40)[None]; a=np.clip(e/14,0,1)*np.clip(.65+fbm2(N,N,24,seed+78,5)*1.7,0,1)
        im=im*(1-a[...,None])+wash(N,N,seed+79,[C(ground[0]),C(ground[1])])*a[...,None]
    R=rs(seed+5)
    for (tx,ty,h,shade) in trees:
        m=np.zeros((N,N),np.float32); x0=tx*N; y1=ty*N; hh=h*N
        u=np.clip((Y-(y1-hh))/hh,0,1); ins=(Y>y1-hh)&(Y<y1)
        tiers=11; q=(u*tiers)%1; half=hh*.23*(u**.85)*(.52+.60*q)
        half=half*(1+fbm2(N,N,7,int(tx*999)+seed,3)*1.5)
        m=np.clip((half-np.abs(X-x0)-1)/1.6+.5,0,1)*ins; m=np.maximum(m,np.clip(1.8-np.abs(X-x0),0,1)*ins)
        c=(tree*(1-shade)+C('8a9a95')*shade)+fbm2(N,N,40,seed+int(tx*100),4)[...,None]*50
        a=m*(.93-.35*np.clip((u-.72)/.28,0,1))
        im=im*(1-a[...,None])+c*a[...,None]
    im=im+grain(N,N,seed+8,3)[...,None]
    write(Image.fromarray(np.clip(im,0,255).astype(np.uint8)),name,(480,480))
pk=[((0,.55),(.18,.46),(.34,.40),(.46,.30),(.55,.20),(.64,.29),(.76,.36),(.88,.31),(1,.42)),
    ((0,.62),(.2,.58),(.4,.60),(.6,.55),(.8,.47),(.92,.42),(1,.40)),
    ((0,.78),(.3,.74),(.55,.72),(.8,.62),(1,.55))]
picture('cover',('efe3cd','e6d3b4'),[(pk[0],'a9b7bd','8fa3ad',.5,16),(pk[1],'8fa0a4','788e96',.38,16),(pk[2],'7c8f90','66797c',.36,16)],('c98f3f','a8773a'),5,
  trees=[(.12,.95,.58,.0),(.27,.97,.44,.12),(.39,.97,.33,.2),(.03,.98,.40,.08),(.50,.98,.24,.3)])
