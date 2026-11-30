# Alnico against real DI recordings

How "sounds like a DI guitar / bass" is measured, and where the model
stands (2026-11-30). The references are the owner's recordings, used
for analysis only (never shipped):

- **guitar notes**: isolated single notes from a clean DI test take
  (`audio_audacity_dist/input/clean_signal.wav`, the clean input of a
  neural-amp dataset) — G2 at 26.3 s and 38.3 s;
- **palm mute**: Ableton Core `Guitar Strat Palm Mute C2.aif`;
- **bass notes**: Ableton Core `Bass Electric Raw C2`, `Electric Bass C1`,
  `Bass A1`;
- **long-term spectra**: `EV GTR CLEAN.wav` and `BASS CLEAN.wav` (a band's
  clean guitar and bass stems), the GuitarML HT1 input `guitar.wav`;
- **note-to-note variation**: eight repeated low notes in `EV GTR CLEAN.wav`
  (53.7–55.1 s).

Renders come from `tests/listen.rs` (`reference_notes`, `audition`). The
scripts in `tools/` (numpy/scipy/soundfile) do the measuring:
`compare.py` (per-note), `fine.py` (1/3-octave long-term spectrum re
400 Hz), `rr.py` (repeated-note spread).

## Per note (`tools/compare.py`)

Decay rates in dB/s of partial groups (heterodyne-tracked partials,
fitted from the attack peak down 45 dB), inharmonicity `B` (least squares
on `f_k = k f₀ √(1 + B k²)`), the harmonic slope of the first 16 partials
(dB/octave), and the residual of the decay fit (beating, dB rms).

| | B | f₀ | k2–4 | 400–1k | 1–3k | slope | beat |
|---|---|---|---|---|---|---|---|
| REF G2 (26.3 s) | — | 1.9 | 3.9 | 3.7 | 14.0 | −8.3 | 2.0 |
| REF G2 (38.3 s) | — | 2.0 | 3.2 | 10.2 | 37.2 | −3.9 | 1.9 |
| Alnico E2 mf | 6.8e-5 | 2.9 | 4.9 | 6.8 | 22.0 | −4.1 | 2.0 |
| Alnico G2 mf | 9.1e-5 | 3.3 | 5.0 | 7.1 | 32.2 | −6.3 | 2.2 |
| Alnico A2 mf | 7.5e-5 | 3.4 | 3.7 | 6.9 | 25.1 | −2.7 | 1.8 |
| Alnico D3 mf | 4.4e-5 | 4.4 | 4.6 | 6.1 | 28.8 | −2.1 | 2.4 |
| REF C3 palm mute | 1.5e-4 | 14.7 | 63.2 | 95.8 | 94.8 | −12.9 | 2.1 |
| Alnico C3 palm | 1.2e-4 | 18.6 | 49.0 | 117.0 | 450 | −10.2 | 0.3 |
| REF bass C2 (raw) | 1.5e-4 | 2.6 | 8.0 | 13.3 | 29.7 | −14.7 | 1.2 |
| REF bass C1 | 1.2e-4 | 5.7 | 4.3 | 11.2 | 21.0 | −8.6 | 1.0 |
| REF bass A1 | 5.9e-4 | 5.7 | 12.0 | 38.9 | 33.1 | −13.7 | 2.7 |
| Alnico bass C2 finger | 2.0e-4 | 4.5 | 9.0 | 7.6 | 29.3 | −7.2 | 4.0 |
| Alnico bass C1 finger | 1.3e-4 | 3.6 | 4.9 | 9.0 | 12.8 | −7.5 | 1.3 |
| Alnico bass A1 finger | 8.8e-5 | 4.1 | 6.9 | 20.3 | 18.9 | −7.4 | 2.4 |

(The guitar references' `B` did not fit: the partials above the 10th
were too weak to track.) The first renders decayed ~4× too fast (f₀ 8–9,
1–3 kHz 60–80 dB/s); the T60 targets in `engine/fretboard.rs` were
raised to the table above.

## Long-term spectra (`tools/fine.py`, dB re 400 Hz)

| | 1k | 1.6k | 2.5k | 4k | 6.3k | 8k |
|---|---|---|---|---|---|---|
| REF EV GTR CLEAN | −13 | −21 | −24 | −48 | −66 | −71 |
| REF HT1 DI guitar | −15 | −18 | −13 | −33 | −44 | −51 |
| REF JUCE guitar_amp | −4 | −11 | −9 | −15 | −25 | −29 |
| Alnico riff, bridge humbucker | +1 | +3 | −1 | −15 | −29 | −42 |
| Alnico riff, neck single | −2 | −3 | −7 | −18 | −27 | −37 |
| REF BASS CLEAN (pick, metal) | −6 | −1 | −3 | −4 | −24 | −33 |
| Alnico bass line, pick, bridge | −15 | −17 | −22 | −28 | −39 | −48 |

The guitar falls inside the spread of real DIs above 4 kHz; the riff is
played higher than the references, which lifts its 1–2.5 kHz. The pick
bass is 15–25 dB short of the reference's 1.5–4 kHz.

## Repeated notes (`tools/rr.py`)

| | peak s.d. | rms s.d. | attack centroid s.d. |
|---|---|---|---|
| REF (8 low notes, EV GTR CLEAN) | 1.3 dB | 0.6 dB | 22 % |
| Alnico (8 × A2, one velocity) | 1.5 dB | 1.6 dB | 3–6 % |

## Pickup circuit (analytic, `engine/pickup.rs`)

Loaded resonance peaks: guitar single coil 4.4 kHz +3.2 dB (10 m cable:
2.9 kHz +5.8), humbucker 3.5 kHz +5.3 dB (10 m: 2.2 kHz +7.5), bass
single 3.6 kHz, bass humbucker 2.7 kHz; tone at 3 pulls each down to a
flat lowpass.
