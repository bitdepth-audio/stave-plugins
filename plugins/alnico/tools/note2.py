"""Robust isolated-note analysis. analyze(x, sr) on a segment starting near onset."""
import sys, numpy as np, soundfile as sf

def load(p, start=None, dur=None, ch=-1):
    x, sr = sf.read(p, always_2d=True); x = x.mean(1) if ch < 0 else x[:, ch]
    if start is not None: x = x[int(start*sr): int((start+(dur or 1e9))*sr)]
    return x, sr

def onset(x, sr):
    e = np.abs(x); return int(np.argmax(e > 0.1*e.max()))

def spectrum(x, sr, t0, t1, zp=8):
    seg = x[int(t0*sr):int(t1*sr)]
    seg = seg*np.hanning(len(seg))
    nfft = 1 << int(np.ceil(np.log2(len(seg)*zp)))
    S = np.abs(np.fft.rfft(seg, nfft)); return S, sr/nfft

def peak_near(S, df, f, tol):
    i0, i1 = int((f-tol)/df), int((f+tol)/df)+1
    i0 = max(i0, 1); i1 = min(i1, len(S)-2)
    if i1 <= i0: return None
    i = i0 + int(np.argmax(S[i0:i1]))
    a, b, c = np.log(S[i-1:i+2]+1e-20); d = a-2*b+c
    off = 0.5*(a-c)/d if d != 0 else 0
    return (i+off)*df, S[i]

def f0_search(S, df, lo, hi):
    best = (-1, None)
    for f in np.exp(np.linspace(np.log(lo), np.log(hi), 1500)):
        sc = 0
        for k in range(1, 9):
            r = peak_near(S, df, k*f, max(k*f*0.012, df*2))
            if r: sc += np.log10(r[1]+1e-12)+12
        if sc > best[0]: best = (sc, f)
    f = best[1]
    # octave check: prefer f*2 if fundamental region weak and evens dominate
    return f

def analyze(x, sr, f0=None, kmax=30, lo=28, hi=900, label="", t_an=(0.08, 1.2)):
    o = onset(x, sr); x = x[max(0, o-int(0.002*sr)):]
    S, df = spectrum(x, sr, t_an[0], min(t_an[1], len(x)/sr))
    if f0 is None: f0 = f0_search(S, df, lo, hi)
    parts = []; B = 0.0
    for k in range(1, kmax+1):
        base = parts[0][1] if parts else f0
        pred = k*base*np.sqrt((1+B*k*k)/(1+B))
        if pred > min(sr/2-500, 9000): break
        r = peak_near(S, df, pred, max(pred*0.006, 3*df))
        if r is None: break
        parts.append((k, r[0], 20*np.log10(r[1]+1e-20)))
        if len(parts) >= 5:
            ks = np.array([p[0] for p in parts], float); fs = np.array([p[1] for p in parts])
            amp = np.array([p[2] for p in parts])
            g = amp > amp.max()-45
            y = (fs/ks)**2; A = np.vstack([np.ones_like(ks), ks**2]).T
            c, *_ = np.linalg.lstsq(A[g], y[g], rcond=None); B = max(0.0, c[1]/c[0])
    ks = np.array([p[0] for p in parts]); fk = np.array([p[1] for p in parts]); amp = np.array([p[2] for p in parts])
    # purity: energy in harmonic peaks / total below 4k
    # decay per partial via heterodyne tracking
    hop = int(0.01*sr); win = 1 << int(np.ceil(np.log2(max(3*sr/fk[0], 0.03*sr))))
    n = (len(x)-win)//hop; hw = np.hanning(win)
    frames = np.stack([x[i*hop:i*hop+win]*hw for i in range(n)])
    dec, att, beat, t60 = [], [], [], []
    for k, f, a in parts:
        ph = np.exp(-2j*np.pi*f*np.arange(win)/sr)
        tr = 20*np.log10(np.abs(frames@ph)*2/hw.sum()+1e-12)
        pk = int(np.argmax(tr[:15]))
        seg = tr[pk+3: pk+300]
        floor = np.percentile(tr[-50:], 50) if n > 400 else -200
        lim = np.argmax(seg < max(tr[pk]-45, floor+6)) if np.any(seg < max(tr[pk]-45, floor+6)) else len(seg)
        seg = seg[:max(lim, 6)]
        if len(seg) < 6: dec.append(np.nan); att.append(tr[pk]); beat.append(np.nan); continue
        tt = np.arange(len(seg))*0.01; sl, ic = np.polyfit(tt, seg, 1)
        dec.append(-sl); att.append(tr[pk]); beat.append(np.std(seg-(sl*tt+ic)))
    att = np.array(att)
    return dict(label=label, f0=fk[0], B=B, ks=ks, fk=fk, amp=amp-amp[0], dec=np.array(dec), att=att-att[0], att_abs=att,
                beat=np.array(beat), cents=1200*np.log2(fk/(ks*fk[0])))

def summary(r):
    d = r['dec']; f = r['fk']; ok = np.isfinite(d)
    # decay(f) fit: dB/s = a + b*f  (low, high)
    lo = np.nanmedian(d[:2]); hi_m = (f > 1000) & ok
    s = dict(f0=r['f0'], B=r['B'], dec_f0=d[0], dec_k2_4=np.nanmedian(d[1:4]),
             dec_400_1k=np.nanmedian(d[(f>400)&(f<1000)&ok]) if np.any((f>400)&(f<1000)&ok) else np.nan,
             dec_1k_3k=np.nanmedian(d[(f>1000)&(f<3000)&ok]) if np.any((f>1000)&(f<3000)&ok) else np.nan,
             att_slope=np.polyfit(np.log2(r['ks'][:min(16,len(r['ks']))]), r['att'][:min(16,len(r['ks']))], 1)[0],
             beat=np.nanmedian(r['beat'][:8]))
    return s

def report(r):
    print(f"== {r['label']}: f1={r['f0']:.2f} Hz  B={r['B']:.2e}")
    print("  k   f(Hz)   cents  att(dB)  decay(dB/s)  beat")
    for i, k in enumerate(r['ks']):
        print(f" {k:3d} {r['fk'][i]:8.1f} {r['cents'][i]:+6.1f} {r['att'][i]:+7.1f} {r['dec'][i]:9.1f} {r['beat'][i]:6.2f}")
    print("  summary:", {k: round(float(v), 6 if k=='B' else 2) for k, v in summary(r).items()})

if __name__ == "__main__":
    p = sys.argv[1]; st = float(sys.argv[2]) if len(sys.argv) > 2 else None; du = float(sys.argv[3]) if len(sys.argv) > 3 else None
    f0 = float(sys.argv[4]) if len(sys.argv) > 4 else None
    x, sr = load(p, st, du); report(analyze(x, sr, f0=f0, label=p.split('/')[-1]+f"@{st}"))
