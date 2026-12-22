# stave-plugins

Audio plugins built on [stave](https://github.com/bitdepth-audio/stave), a
from-scratch Rust plugin framework with hand-written CLAP and VST3
bindings.

Every plugin ships as native macOS `.vst3` + `.clap` bundles from one
cdylib and is held to the same gauntlet: stave's validation suite, the
Steinberg VST3 validator and clap-validator
(`scripts/validate-formats.sh` runs both locally).

## Plugins (`plugins/`)

**Stable** — feature-complete, with their own property suites:

| plugin | category | what it is |
|---|---|---|
| Forge | distortion | amp-topology saturation: two clipping stages with interstage memory, slew grit, iron hysteresis |
| Multiband | dynamics | 3-band compressor with Linkwitz-Riley crossover and external sidechain |
| Smear | resonator | Sympathetic Garden — self-tuning resonator field; smear blooms across pitches |
| Eddy | delay | a feedback delay whose read head breathes: four feedback laws, an in-loop diffusion field |

**In development** — usable, still moving:

| plugin | category | what it is |
|---|---|---|
| Saga | reverse / reverb | two time machines in series (reverse delays and reverbs) on a 32 kHz clock you can pull; see plugins/saga/docs/design.md |
| Heirloom | reverse / lo-fi | Saga's reverse machines played back off a worn record: platter wobble and a generation-loss wear stage |
| Ribbon | delay | an impossible tape echo: a tape loop modelled in tape coordinates, and an ERASE knob you can turn down |
| Worldline | time warp | a time warp you draw: sixteen steps of speed and jump set where in the past a granular playhead sits; DOPPLER runs from time stretch to tape |
| Undertow | bass | a pitch-tracking sub divided out of the input's own fundamental: in tune through bends, zero latency, exact-ratio intervals, a tube, a note-following bell |
| Lodestone | distortion | magnetic distortion: the wave is a ball on a spring over a floor of magnet wells; it sticks, tears free and rings, so slow waves step, quiet tails hold and loud notes rip (8× oversampled) |
| Meridian | utility | pan and stereo image: drag the sound between two speakers and pull its ends to set its width; pan laws, stereo pan or balance, time panning, mono-below and a vectorscope |
| Contour | eq | dynamic EQ with resonance control: draggable bands with per-band dynamics and M/S, plus an adaptive suppressor that finds and tames ringing peaks |
| Shiver | modulation | tremolo in many flavours: amplitude, bias (tube-style), harmonic (split-band), pan, and stranger ones; tempo-synced |
| Lucid | eq | automatic perception-driven mastering EQ: a hearing model finds what is masked and what dominates and steers a zero-latency 40-band EQ to recover and tame, with a plain-words readout |
| Vault | reverb | a synthesized room (live image-source early field) into a nonlinear Hadamard FDN tank |
| Engram | reverb | a reverb with associative memory: attention over remembered grains of your playing shapes the tail |
| Revenant | generative | an echo-state network that learns your playing online and keeps playing when you stop |
| Aeolian | resonator | a sympathetic string harp: twelve plucked-string voices that ring with what you play |
| Anvil | amp | a multiband metalcore amp head: parallel triode cascades, push-pull power, per-band saturation |
| Halo | amp | a high-headroom clean amp whose attack can stay cleaner than its sustain |
| Tolex | cabinet | a guitar cabinet built, not sampled: speaker motor, cone, box and air as a physical model |
| Alnico | instrument | a DI electric guitar and bass, physically modelled: waveguide strings on a real fretboard, a magnetic pickup and its circuit; dry, for Anvil/Halo + Tolex |
| Dynamo | synth | a physical-modelling synth built from machinery that never existed |
| Opal | synth | a 4-operator FM synth |
| Chime | synth | a polyphonic sine/saw synth with a modulation matrix |
| Fracture | synth | a formant choir: detuned saws over a sub, sung through an A-E-I-O-U vowel filter, then a stutter chopper, octave shimmer, a wavefolder and ping-pong scatter |
| Streak | granular | pixel sorting for sound: grains in a threshold mask re-laid by loudness, brightness, pitch or noise, the rest untouched |
| Splinter | drums | a sampled drum instrument of every stick hit but the head: rimshots, cross-sticks, rims, shells, hoops, stands, sticks, stick shots, buzzes, shoulder strokes on hats and crash, a bell (CC0 and CC BY 4.0 sources, see plugins/splinter/samples/CREDITS.md) |

`conformance/` holds the cross-plugin suites: plugin engines measured
against the framework's alias, zipper, invariance and preset contracts.

## Building

The framework is a cargo git dependency pinned to a stave release tag
(see `[workspace.dependencies]` in `Cargo.toml`), so a plain clone builds:

```sh
git clone https://github.com/bitdepth-audio/stave-plugins && cd stave-plugins

# Build + bundle + validate + install one plugin (fresh inodes —
# never cp -R over a loaded bundle):
bash scripts/install.sh stave-eddy-vst3 release

# Install stave's host tools at the same tag, then open the plugin:
cargo install --locked --git https://github.com/bitdepth-audio/stave --tag v0.1.0 stave-play stave-bench
stave-play build/StaveEddy.vst3
```

`scripts/bundle-all.sh` builds and installs every plugin.

Splinter bundles CC0 and CC BY 4.0 one-shots that are not in git (`*.wav` is ignored):
`scripts/splinter-samples.sh` rebuilds them, bit for bit, from their pinned
sources (`plugins/splinter/samples/origins.csv`), and its build refuses any
one-shot without an accepted-license row in `samples/manifest.csv`.

### Working on the framework at the same time

```sh
git clone https://github.com/bitdepth-audio/stave ../stave
scripts/link-framework.sh          # build against ../stave instead of the tag
scripts/link-framework.sh --off    # back to the pinned tag before committing
```

CI rejects a commit made while linked. To ship framework changes, cut a
release in stave (`scripts/release.sh 0.2.0`), then here run
`scripts/bump-framework.sh v0.2.0` and commit the result.

### CI access to the framework

While `bitdepth-audio/stave` is private, CI fetches it with a read-only
deploy key: `scripts/ci-framework-access.sh` creates (or rotates) it,
`--status` shows it, `--revoke` removes it once the framework is public.

## The gates

```sh
scripts/gates.sh            # tree rules, every test in parallel, doctests
scripts/gates.sh affected   # only the packages the change can reach
```

Tests run under [cargo-nextest](https://nexte.st). CI holds rustc and
clippy at zero warnings and runs both format validators on every plugin.
`docs/host-matrix.md` is the manual DAW checklist.

## Adding a plugin

```sh
bash scripts/new-plugin.sh myplugin
```

That stamps a complete, gate-passing plugin under `plugins/` — then read
stave's `docs/writing-a-plugin.md` with its `examples/tilt` beside it.

## Pre-built VST3/CLAP Installers & Live Browser Previews

Every plugin can be auditioned live in WebAssembly (with loudness-matched Dry/Wet renders) at **[bitdepth.audio/plugins](https://bitdepth.audio/plugins/)**.

Ready-built macOS (Apple Silicon), Windows and Linux plugins (zero DRM, no iLok) are available at **[shop.bitdepth.audio](https://shop.bitdepth.audio)**. Windows builds are not code-signed, so SmartScreen warns the first time (More info → Run anyway). How the macOS downloads are signed and notarized, and what has been verified, is in stave's [docs/shipping.md](https://github.com/bitdepth-audio/stave/blob/main/docs/shipping.md#what-the-downloads-are):
- **Standalone VST3 & CLAP plugins:** [$14.99–$19.99 each](https://shop.bitdepth.audio/collections/plugins)
- **Curated Studio Bundles (5–7 plugins):** [$29 each](https://shop.bitdepth.audio/collections/bundles)
- **Bloom DAW + All 31 Plugins (Early Access Founder Tier):** [$19](https://shop.bitdepth.audio/products/bloom) *(regularly $79, includes all updates through v1)*
- **Bitdepth Complete Studio (Bloom DAW + Halflife + All 31 Plugins):** [$39](https://shop.bitdepth.audio/products/complete-studio) *(regularly $149)*

## License

MIT, see [LICENSE](LICENSE).
