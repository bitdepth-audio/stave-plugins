import sys, numpy as np, soundfile as sf
def notes(p, onsets, dur, ch=-1):
    x,sr=sf.read(p,always_2d=True); x=x.mean(1) if ch<0 else x[:,ch]
    out=[]
    for t in onsets:
        s=x[int(t*sr):int((t+dur)*sr)]
        o=np.argmax(np.abs(s)>0.3*np.abs(s).max()); s=s[o:o+int(0.12*sr)]
        S=np.abs(np.fft.rfft(s*np.hanning(len(s)),8192)); f=np.fft.rfftfreq(8192,1/sr)
        m=f<8000; cent=(S[m]*f[m]).sum()/S[m].sum()
        out.append((20*np.log10(np.abs(s).max()), 20*np.log10(np.sqrt((s**2).mean())), cent))
    a=np.array(out); 
    print(f"{p.split('/')[-1][:30]:30s} n={len(a)} peak sd {a[:,0].std():.2f} dB, rms sd {a[:,1].std():.2f} dB, centroid {a[:,2].mean():.0f} Hz sd {a[:,2].std()/a[:,2].mean()*100:.1f}%")
D="/Volumes/Crucial X8/Sample Library/Stems/DIMENSIONAL BLEED STEMS 4 DISCORD/GUITARS/EV GTR CLEAN.wav"
notes(D,[53.70,53.81,53.99,54.25,54.39,54.64,54.80,55.07],0.1,0)
notes(D,[61.43,61.52,61.60,61.72,62.12],0.08,0)
import os
L=os.path.expanduser("~/projects/stave-plugins/build/listen/alnico-repeat-guitar-a2.wav")
notes(L,[0.1+0.5*i for i in range(8)],0.45)
