#!/usr/bin/env python3
"""The amp heads' factory cabinet impulse responses, generated from
parameters: three a head (`--set anvil`, `--set halo`).

    python3 crates/cab/tools/cab_irs.py --set anvil            # write them
    python3 crates/cab/tools/cab_irs.py --set anvil --plot DIR # and plot

ANVIL
-----

Every sample of the shipped files comes out of this script: each IR is a
parametric magnitude response (a resonant cabinet high-pass, a tightening
high-pass, peaking sections for the box, the cone and the presence, and a
steep low-pass over a breakup floor), made minimum phase by the real
cepstrum, plus a small back-wall reflection and a faint box tail from a
seeded noise source. No recorded IR is read, mixed or convolved here.

Where the numbers come from (2026-12-15, `cab_survey.py`): 1,202 4x12
close-mic and mix IRs at 48 kHz (York Audio MRSH MV30-Dual, 5153 VH20,
VH+ P50E, KW M25, MES OS, HWAT FN50, and the HiW and Sold 412 packs),
measured in 1/6-octave smoothing re the 500 Hz-2 kHz level. Three groups
were drawn from that pool by tilt (1.5-4 kHz against 150-500 Hz), fizz
(5-8 kHz against 1.5-4 kHz) and looseness (40-75 Hz against 100-250 Hz),
and a parametric model was least-squares fitted to each group's median.
Only the fitted parameters live here, and each was then voiced for
Anvil: a tight, downtuned high-gain head wants the 40-80 Hz region held
down (the drop-tuned fundamentals are already there and the cab's hump
sits above them), and the 5-8 kHz fizz band lower than the median cab.

The three voicings (names are the selector's):

* FORGE 412  - tight modern V30-style 4x12: the hump at 100 Hz over a
  third-order wall under 74 Hz, less 250 Hz mud than the fit, presence
  at 2.3 and 3.2 kHz, roll-off from 5 kHz, the breakup floor 6 dB down.
* SLAG 412   - darker and thicker: a broad +6.5 dB at 270 Hz, the hump
  at 92 Hz, softened presence, the roll-off from 4.3 kHz.
* SPARK 412  - brighter and cutting, mid-forward: the low-mid trimmed,
  a 1.1 kHz push, a broad upper presence around 3.6 kHz, roll-off from
  5.15 kHz, the fizz band still under the median.

Measured against their groups (dB re 0.5-2 kHz, 1/6 octave; sub =
40-75 Hz re 100-250 Hz, fizz = 5-8 kHz re 1.5-4 kHz):

                    sub    60 Hz   body    mid   presence  fizz    air
  tight median    -18.3    -9.7    4.0    -0.0     1.2    -16.6  -26.6
  FORGE 412       -23.9   -14.8    3.1    -0.2     0.7    -18.8  -34.2
  dark median     -16.0    -6.2    5.6    -0.2    -0.8    -17.2  -28.3
  SLAG 412        -18.5    -6.7    6.1    -0.4    -1.0    -18.4  -33.4
  bright median   -15.7    -8.6    2.7    -0.1     1.8    -16.1  -26.5
  SPARK 412       -21.0   -15.9   -0.6     0.5     1.1    -17.6  -33.3

HALO
----

Three clean cabinets, fitted to the survey's open-back (PRNC 110, VLUX
210, FTWN 212), alnico (YORK 212 M65 Cream, MTCH 212) and full (Sur 212,
YORK 212 DV77) groups, then voiced for a high-headroom clean head: the
top left open, the lows fuller than Anvil's but held under 50-60 Hz.

* LUMEN 112  - open-back American 1x12: the hump at 84 Hz, a 2nd-order
  wall at 58 Hz, the open-back scoop, sparkle at 4.4 kHz, a gentle
  roll-off that keeps the air.
* CORONA 212 - alnico 2x12: warmth at 230 Hz, the 1.4 kHz chime, a
  smooth top rolling off from 5.2 kHz.
* NIMBUS 212 - the fullest 2x12: the hump at 105 Hz, a 2.2/3.2 kHz
  presence, the roll-off from 5.4 kHz.

                    sub    body    mid   presence  fizz    air
  open median     -7.2     1.9    -0.2     0.3    -8.6   -19.1
  LUMEN 112       -9.1     1.7    -0.2     0.3    -8.1   -20.1
  alnico median   -8.3     2.6    -0.2    -1.1   -14.6   -28.8
  CORONA 212      -9.9     2.3    -0.3    -1.2   -13.3   -26.0
  full median    -15.6     3.0    -0.4    -0.2   -15.2   -26.2
  NIMBUS 212     -17.0     2.7    -0.7    -0.3   -14.5   -28.9

Output: 48 kHz mono, 24-bit PCM, 200 ms (the last 30 ms faded), peak
-1 dBFS (Anvil loudness-matches every IR when it loads it).
"""

import argparse
import os
import struct
import sys

import numpy as np

RATE = 48_000
LENGTH = int(0.200 * RATE)
FADE = int(0.030 * RATE)
NFFT = 1 << 16
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.join(HERE, "..", "..", "..")

# ----------------------------------------------------------------- model
#
# A voicing is a dict:
#   res      (Hz, Q)          resonant 2nd-order high-pass: the cab's hump
#   tight    (Hz, order)      Butterworth high-pass under it (the wall)
#   peaks    [(Hz, dB, Q)]    peaking sections (box, cone, presence)
#   lowpass  (Hz, order)      Butterworth low-pass: the roll-off
#   floor    (dB, Hz)         the breakup floor beside the low-pass, and
#                             where it rolls off (2nd order)
#   back     (ms, gain, Hz)   a back-wall reflection, low-passed (1-pole)
#   tail     (dB, ms)         the box's diffuse tail: its energy re the
#                             direct response's, and its T60
#   seed     int              the tail's noise


def highpass2(f, f0, q):
    s = 1j * f / f0
    return s * s / (s * s + s / q + 1)


def butter_mag(f, f0, order, high):
    r = (f / f0) if not high else (f0 / np.maximum(f, 1e-9))
    return 1.0 / np.sqrt(1.0 + r ** (2 * order))


def peaking(f, f0, gain_db, q):
    """RBJ peaking EQ, analog prototype (magnitude)."""
    a = 10 ** (gain_db / 40)
    s = 1j * f / f0
    return np.abs((s * s + s * (a / q) + 1) / (s * s + s / (a * q) + 1))


def magnitude(v, f):
    f = np.maximum(f, 1e-3)
    h = np.abs(highpass2(f, *v["res"]))
    h *= butter_mag(f, v["tight"][0], v["tight"][1], high=True)
    for f0, g, q in v["peaks"]:
        h *= peaking(f, f0, g, q)
    lp = butter_mag(f, *v["lowpass"], high=False)
    floor_db, floor_hz = v["floor"]
    floor = 10 ** (floor_db / 20) * np.abs(1 / (1 + 1j * f / floor_hz) ** 2)
    return h * np.maximum(lp, floor)


def minimum_phase(mag):
    """Minimum-phase spectrum of a magnitude on the rfft grid (cepstrum)."""
    n = 2 * (len(mag) - 1)
    log_mag = np.log(np.maximum(mag, 1e-8))
    cep = np.fft.irfft(log_mag, n)
    fold = np.zeros(n)
    fold[0] = cep[0]
    fold[1 : n // 2] = 2 * cep[1 : n // 2]
    fold[n // 2] = cep[n // 2]
    return np.exp(np.fft.rfft(fold))


def render(v):
    f = np.fft.rfftfreq(NFFT, 1 / RATE)
    h = np.fft.irfft(minimum_phase(magnitude(v, f)), NFFT)[: LENGTH * 2]
    # The back wall: a delayed, darker, quieter copy (min-phase: |g| < 1).
    ms, gain, hz = v["back"]
    d = int(round(ms * RATE / 1000))
    a = np.exp(-2 * np.pi * hz / RATE)
    echo = np.zeros_like(h)
    echo[d:] = gain * h[:-d]
    for i in range(1, len(echo)):
        echo[i] = (1 - a) * echo[i] + a * echo[i - 1]
    h = h + echo
    # The box tail: seeded noise decaying at T60, coloured by the
    # cabinet's own response (a diffuse field of the same box).
    level_db, t60 = v["tail"]
    rng = np.random.default_rng(v["seed"])
    t = np.arange(len(h)) / RATE
    env = 10 ** (-3 * t / (t60 / 1000)) * (1 - np.exp(-t / 0.002))
    noise = rng.standard_normal(len(h)) * env
    n = 2 * len(h)
    tail = np.fft.irfft(np.fft.rfft(noise, n) * np.fft.rfft(h, n), n)[: len(h)]
    tail *= np.sqrt(10 ** (level_db / 10) * np.sum(h ** 2) / np.sum(tail ** 2))
    h = h + tail
    h = h[:LENGTH]
    h[-FADE:] *= 0.5 * (1 + np.cos(np.pi * np.arange(1, FADE + 1) / FADE))
    return h / np.max(np.abs(h)) * 10 ** (-1 / 20)


# -------------------------------------------------------------- voicings
#
# The fitted medians (see the module doc), then Anvil's voicing moves,
# marked "voiced" where a value leaves the fit.

FORGE = dict(  # fitted to the 'tight' group: rms error 0.8 dB, 35 Hz-14 kHz
    res=(100.0, 1.15),  # voiced: fit (90, 1.29); the hump over a drop-tuned 2nd harmonic
    tight=(74.0, 3),    # voiced: fit (61, 2); the wall under 80 Hz
    peaks=[
        (148.0, 6.0, 1.5),     # the hump's shoulder
        (255.0, 4.0, 1.1),     # voiced: fit +5.3 dB; less low-mid mud
        (573.0, -12.0, 9.2),   # the 4x12's box notch
        (648.0, 8.8, 3.7),     # and the rebound over it
        (915.0, -0.7, 5.2),
        (1230.0, 5.5, 12.0),   # cone
        (1427.0, -1.6, 10.3),
        (2318.0, 5.6, 3.1),    # presence
        (2960.0, -3.6, 10.0),
        (3204.0, 3.8, 9.5),    # second presence peak
        (4830.0, 1.5, 0.8),    # voiced: fit +2.8 dB; under the fizz band
    ],
    lowpass=(4980.0, 8.4),     # voiced: fit (5094, 8.4)
    floor=(-21.0, 6000.0),     # voiced: fit (-15.2, 6000); 6 dB less fizz
    back=(1.6, 0.06, 1800.0),
    tail=(-30.0, 150.0),
    seed=412_001,
)

SLAG = dict(  # fitted to the 'dark' group: rms error 1.1 dB
    res=(92.0, 0.95),   # fit (90, 0.87)
    tight=(64.0, 3),    # voiced: fit (60, 2)
    peaks=[
        (136.0, 2.7, 2.6),
        (271.0, 6.5, 0.45),    # voiced: fit +5.5 dB; the thickness
        (422.0, -4.6, 1.4),
        (570.0, -8.9, 7.1),
        (634.0, 4.0, 3.5),
        (971.0, -4.2, 4.9),
        (1228.0, 3.2, 12.0),
        (1477.0, -7.3, 2.2),
        (2142.0, 2.7, 11.7),   # the softened presence
        (2465.0, -1.5, 12.0),
        (3012.0, -4.2, 12.0),
        (3763.0, -4.7, 6.6),
    ],
    lowpass=(4300.0, 6.4),     # the early roll-off; fit (4353, 6.4)
    floor=(-24.0, 6000.0),     # voiced: fit (-20.8, 6000)
    back=(1.9, 0.07, 1400.0),
    tail=(-27.0, 180.0),
    seed=412_002,
)

SPARK = dict(  # fitted to the 'bright' group: rms error 0.5 dB
    res=(100.0, 1.1),   # voiced: fit (84, 0.99); less boom under the cut
    tight=(72.0, 3),    # voiced: fit (57, 2)
    peaks=[
        (146.0, 4.5, 1.1),     # voiced: fit +6.3 dB
        (272.0, 1.5, 1.0),     # voiced: fit +3.6 dB; the low-mid trimmed
        (572.0, -12.0, 8.9),
        (636.0, 9.6, 5.0),
        (1100.0, 2.5, 1.2),    # voiced (not in the fit): the mid push
        (1228.0, 5.3, 10.3),
        (1397.0, -1.6, 10.7),
        (2217.0, 4.1, 12.0),
        (2874.0, -4.8, 12.0),
        (3571.0, 8.7, 0.9),    # the broad upper presence
        (4052.0, -4.1, 2.8),
    ],
    lowpass=(5150.0, 9.0),     # voiced: fit (5091, 8.4)
    floor=(-22.0, 7600.0),     # voiced: fit (-16.8, 7594)
    back=(1.4, 0.05, 2200.0),
    tail=(-31.0, 140.0),
    seed=412_003,
)

# ---- HALO: clean cabinets (fitted to the open-back, alnico and full
# 1x12/2x12 groups: PRNC 110, VLUX 210, FTWN 212 / YORK M65, MTCH 212 /
# Sur 212, YORK DV77), voiced for a high-headroom clean head: the top
# left open (the air and sparkle a clean amp keeps), the lows fuller
# than Anvil's but still held under 50-60 Hz.

LUMEN = dict(  # fitted to the 'open' group: rms error 0.6 dB
    res=(84.0, 1.16),
    tight=(58.0, 2),    # voiced: fit (47, 2); full, but no flab under the hump
    peaks=[
        (172.0, -2.9, 2.5),
        (340.0, 1.6, 2.7),
        (833.0, -1.8, 0.8),     # the open-back scoop
        (1238.0, -3.1, 6.8),
        (1722.0, -2.7, 5.7),
        (2510.0, -1.9, 5.5),
        (3474.0, -2.7, 7.7),
        (4428.0, 4.4, 3.7),     # sparkle
    ],
    lowpass=(4405.0, 3.2),      # a gentle roll-off: the top stays open
    floor=(-19.6, 7404.0),
    back=(1.2, 0.05, 2500.0),
    tail=(-30.0, 120.0),
    seed=112_001,
)

CORONA = dict(  # fitted to the 'alnico' group: rms error 0.8 dB
    res=(81.0, 0.83),
    tight=(55.0, 2),    # voiced: fit (39, 2)
    peaks=[
        (161.0, -2.4, 4.2),
        (230.0, 3.2, 2.3),      # warmth
        (644.0, -6.1, 3.0),
        (623.0, 6.6, 5.8),
        (849.0, 2.8, 8.4),
        (1359.0, 4.0, 9.5),     # the alnico chime
        (1440.0, -7.9, 4.1),
        (2074.0, -1.7, 8.4),
        (2774.0, -5.1, 7.7),
        (4370.0, -3.6, 2.8),
    ],
    lowpass=(5179.0, 9.6),
    floor=(-18.0, 7000.0),      # voiced: fit (-20.1, 6158); more air
    back=(1.5, 0.05, 2000.0),
    tail=(-29.0, 140.0),
    seed=212_001,
)

NIMBUS = dict(  # fitted to the 'full' group: rms error 1.2 dB
    res=(105.0, 1.29),
    tight=(60.0, 2),    # voiced: fit (47, 2)
    peaks=[
        (163.0, 1.8, 1.0),      # the fuller low end
        (243.0, 1.9, 0.9),
        (564.0, -7.7, 12.0),
        (649.0, 5.4, 3.0),
        (868.0, -2.7, 2.2),
        (1150.0, 3.0, 12.0),
        (1443.0, -3.2, 12.0),
        (2225.0, 3.0, 3.5),
        (3083.0, -5.3, 5.1),
        (3204.0, 5.2, 12.0),
    ],
    lowpass=(5415.0, 11.4),
    floor=(-17.0, 6000.0),
    back=(1.7, 0.06, 1800.0),
    tail=(-28.0, 150.0),
    seed=212_002,
)

# Each set: (file stem, voicing, the survey group it is plotted against).
SETS = {
    "anvil": [("forge_412", FORGE, "tight"), ("slag_412", SLAG, "dark"), ("spark_412", SPARK, "bright")],
    "halo": [("lumen_112", LUMEN, "open"), ("corona_212", CORONA, "alnico"), ("nimbus_212", NIMBUS, "full")],
}


# ------------------------------------------------------------------- io

def write_wav24(path, x):
    pcm = np.clip(np.round(x * 8_388_607), -8_388_608, 8_388_607).astype(np.int32)
    raw = b"".join(struct.pack("<i", int(s))[:3] for s in pcm)
    with open(path, "wb") as fh:
        fh.write(b"RIFF" + struct.pack("<I", 36 + len(raw)) + b"WAVE")
        fh.write(b"fmt " + struct.pack("<IHHIIHH", 16, 1, 1, RATE, RATE * 3, 3, 24))
        fh.write(b"data" + struct.pack("<I", len(raw)) + raw)


def smoothed_db(h, grid):
    spec = np.abs(np.fft.rfft(h, NFFT)) ** 2
    f = np.fft.rfftfreq(NFFT, 1 / RATE)
    out = []
    for fc in grid:
        m = (f >= fc * 2 ** (-1 / 12)) & (f <= fc * 2 ** (1 / 12))
        out.append(spec[m].mean() if m.any() else np.interp(fc, f, spec))
    db = 10 * np.log10(np.array(out) + 1e-20)
    ref = (grid >= 500) & (grid <= 2000)
    return db - db[ref].mean()


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--set", choices=sorted(SETS), required=True)
    ap.add_argument("--out", help="default: plugins/<set>/irs")
    ap.add_argument("--plot", metavar="DIR", help="also write responses.png there")
    ap.add_argument("--groups", help="groups.npz from cab_survey.py, drawn behind")
    args = ap.parse_args()
    voicings = SETS[args.set]
    args.out = args.out or os.path.join(REPO, "plugins", args.set, "irs")
    os.makedirs(args.out, exist_ok=True)
    grid = np.geomspace(20, 20000, 400)
    curves = {}
    for name, v, _ in voicings:
        h = render(v)
        write_wav24(os.path.join(args.out, f"{name}.wav"), h)
        curves[name] = smoothed_db(h, grid)
        print(f"{name}: {len(h)} samples, {len(h) / RATE * 1000:.0f} ms")
    if args.plot:
        import matplotlib

        matplotlib.use("Agg")
        import matplotlib.pyplot as plt

        groups = np.load(args.groups) if args.groups else None
        fig, axes = plt.subplots(3, 1, figsize=(11, 12), sharex=True)
        for ax, (name, _, key), col in zip(axes, voicings, ["C0", "C1", "C2"]):
            if groups is not None:
                p = groups[key]
                ax.fill_between(grid, p[0], p[4], color="0.85", label=f"measured '{key}' group, 10-90 %")
                ax.fill_between(grid, p[1], p[3], color="0.7", label="25-75 %")
                ax.semilogx(grid, p[2], "k:", label="median")
            ax.semilogx(grid, curves[name], col, lw=2, label=name.replace("_", " ").upper())
            ax.set_xlim(30, 16000)
            ax.set_ylim(-45, 15)
            ax.grid(True, which="both", alpha=0.3)
            ax.legend(fontsize=8, loc="lower left")
            ax.set_ylabel("dB re 0.5-2 kHz (1/6 oct)")
        axes[-1].set_xlabel("Hz")
        os.makedirs(args.plot, exist_ok=True)
        plt.savefig(os.path.join(args.plot, "responses.png"), dpi=110, bbox_inches="tight")
    return 0


if __name__ == "__main__":
    sys.exit(main())
