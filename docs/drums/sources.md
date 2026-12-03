# Drum products: where every sound comes from

Bitdepth's drum products (the acoustic kit and the synthesized and sampled drum
machines) ship only sound we may redistribute inside an instrument. "Free" or
"royalty-free" packs are licensed for making music, not for resale inside
another product, so they are never used as material. Commercial libraries we
own (Toontrack, GetGood, Samples From Mars, Ableton) are **reference only**: we
measure them (spectra, decays, velocity response, round-robin variance, mic
bleed) to set targets; none of their audio enters a build, transformed or not.

## Accepted licenses

| License | Allowed | Obligation |
|---|---|---|
| CC0 1.0 / public domain | yes | none (credit anyway) |
| CC BY 4.0 | yes | credit in the product's About and in `CREDITS.md` |
| CC BY-SA | no | share-alike would bind the whole library |
| Royalty-free, "free use", unspecified | no | (music-making licenses) |
| Our own synthesis and recordings | yes | none |

## Candidate sources (each verified at its origin before use)

| Source | License (catalog) | Use |
|---|---|---|
| Karoryfer Big Rusty Drums, Unruly Drums, Swirly Drums, Frankensnare | CC0 1.0 | acoustic kit material |
| SM Drums | public domain | acoustic kit material |
| Naked Drums | CC BY 4.0 | multi-mic, 10 round robins, 5 velocities |
| DrumGizmo DRSKit, MuldjordKit | CC BY 4.0 | multi-mic acoustic kits |
| FreePats Electric & Synthesizer Percussion | CC0 1.0 | drum-machine material |
| FreePats World & Rare Percussion | CC0 1.0 | percussion |
| VCSL (Versilian Community Sample Library) | CC0 1.0 | percussion |
| Signals Audio SCC Drums | "Creative Commons / public domain" (exact license to confirm) | pending |
| Freesound | per file; CC0 only | one-shots |

## Manifest

Every source file has one row in `docs/drums/manifest.csv`:
`path, source, url, license, author, sha256, retrieved_at`. A build refuses an
input without a row whose license is accepted above; `CREDITS.md` is generated
from it.
