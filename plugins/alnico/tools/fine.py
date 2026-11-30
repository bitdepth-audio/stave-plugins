import sys, numpy as np, soundfile as sf
from scipy.signal import welch
for p in sys.argv[1:]:
    x, sr = sf.read(p, always_2d=True)
    if x.shape[1]==2:
        s=x[:,0]-x[:,1]; m=x[:,0]+x[:,1]
        print("  side/mid dB", 10*np.log10((s**2).sum()/((m**2).sum()+1e-20)+1e-20))
    x=x.mean(1)
    f,P=welch(x,sr,nperseg=16384)
    cs=[63,100,160,250,400,630,1000,1600,2000,2500,3150,4000,5000,6300,8000,10000,12500]
    ref=None; out=[]
    for c in cs:
        m=(f>=c/2**(1/6))&(f<c*2**(1/6)); v=10*np.log10(P[m].mean()+1e-20)
        if c==400: ref=v
        out.append(v)
    print(p.split('/')[-1][:30], " ".join(f"{c}:{v-ref:+.0f}" for c,v in zip(cs,out)))
