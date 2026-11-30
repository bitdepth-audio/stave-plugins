import sys, numpy as np, os
from note2 import load, analyze, summary
L = os.path.expanduser("~/projects/stave-plugins/build/listen")
C = os.path.expanduser("~/projects/ai-enhanced-audio-book/src/Part4_NeuralFX/data/audio_audacity_dist/input/clean_signal.wav")
A = "/Volumes/Crucial X8/Sample Library/Instruments/One Shots/Ableton Core"
sets = {
 "guitar": [
   ("REF G2 (DI set, 26.3s)", C, 26.3, 1.9, 98.0),
   ("REF G2 (DI set, 38.3s)", C, 38.33, 1.9, 98.0),
   ("MODEL E2 mf", f"{L}/alnico-note-guitar-e2-mf.wav", None, None, 82.4),
   ("MODEL G2 mf", f"{L}/alnico-note-guitar-g2-mf.wav", None, None, 98.0),
   ("MODEL A2 mf", f"{L}/alnico-note-guitar-a2-mf.wav", None, None, 110.0),
   ("MODEL D3 mf", f"{L}/alnico-note-guitar-d3-mf.wav", None, None, 146.8),
 ],
 "palm": [
   ("REF C3 palm (Ableton Strat)", f"{A}/Guitar & Plucked/Guitar Strat Palm Mute C2.aif", None, None, 131.0),
   ("MODEL C3 palm", f"{L}/alnico-note-guitar-c3-palm.wav", None, None, 130.8),
 ],
 "bass": [
   ("REF C2 (Ableton Bass Electric Raw)", f"{A}/Bass/Bass Electric Raw C2.aif", None, None, 65.4),
   ("REF C1 (Ableton Electric Bass)", f"{A}/Bass/Electric Bass C1.aif", None, None, 32.7),
   ("REF A1 (Ableton Bass A1)", f"{A}/Bass/Bass A1.aif", None, None, 55.0),
   ("MODEL C2 finger", f"{L}/alnico-note-bass-c2-finger.wav", None, None, 65.4),
   ("MODEL C1 finger (5-str)", f"{L}/alnico-note-bass-c1-finger.wav", None, None, 32.7),
   ("MODEL A1 finger", f"{L}/alnico-note-bass-a1-finger.wav", None, None, 55.0),
 ],
}
keys = ["f0", "B", "dec_f0", "dec_k2_4", "dec_400_1k", "dec_1k_3k", "att_slope", "beat"]
for name, rows in sets.items():
    if len(sys.argv) > 1 and name not in sys.argv[1:]: continue
    print(f"--- {name}")
    print(f"{'':36s}" + "".join(f"{k:>11s}" for k in keys))
    for label, path, st, du, f0 in rows:
        try:
            x, sr = load(path, st, du)
            r = analyze(x, sr, f0=f0, lo=25)
            s = summary(r)
            print(f"{label:36s}" + "".join(f"{s[k]:11.2e}" if k == "B" else f"{s[k]:11.1f}" for k in keys))
        except Exception as e:
            print(label, "ERR", e)
