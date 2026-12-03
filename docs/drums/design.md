# Drum products: design

Three products on one engine. Sound sources are in `sources.md`; the reference
libraries we own (SD3, GetGood, Samples From Mars) are measured, never shipped.

| Product | What it is | Sound |
|---|---|---|
| **Kiln** | a realistic acoustic kit (the SD3 / GetGood competitor): kit pieces, articulations, multi-mic mixer with bleed, grooves | sample sets built by the Foundry from accepted sources, plus modelled cymbals and articulations |
| **Rivet** | a synthesized drum machine: classic analogue voices (bridged-T kick, noise snare, six-square metal) and impossible ones | pure synthesis, no samples |
| **Stamp** | a sampled drum machine: one-shot slots, pitch/decay/drive per voice, choke groups | Foundry-made one-shots |

## The engine (`drumcore`, shared)

* **Voices.** A drum voice is a `stave::dsp::Voice`: a `SampleVoice` (velocity
  layers × round robins × mics) or a `ModelVoice` (synthesis). Every voice takes
  the same hit: `(piece, articulation, velocity, position, seed)`.
* **Round robin that never repeats.** Recorded round robins rotate without
  immediate repeats; on top, every hit gets a seeded micro-variation (pitch ±a few
  cents, onset jitter, spectral tilt, decay) so even one sample never machine-guns.
  A modelled voice varies by its own physics (strike position, tension, force).
* **Velocity.** Layers crossfade by velocity; within a layer, gain and brightness
  follow a measured curve (fit from the reference libraries' velocity response).
* **Mics and bleed.** Each piece renders to close, overhead and room busses, plus
  bleed into other close mics at measured ratios and delays; the mixer exposes
  per-mic level, pan, phase and send, like SD3's.
* **Choke and articulations.** Hi-hat openness as a continuous controller (pedal
  CC4) across tight/closed/half/open/pedal; choke groups; cymbal grabs.
* **Maps.** General MIDI and an SD3-compatible map, so existing grooves play.

## The Foundry (offline, remote)

A build tool that turns accepted sources into product sample sets: it reads
`manifest.csv`, refuses unaccepted inputs, then edits, layers and transforms
(re-pitching, shell/head re-modelling, transient shaping, our own plugins as
processors) into new multi-velocity, round-robin, multi-mic sets, and writes
`CREDITS.md`. It runs on a ctrl build box, never on the laptop.

## Order of work

1. Sources fetched and verified (in progress); measure the references.
2. `drumcore` voices: model drums first (they need no samples), then the sample voice.
3. **Rivet** (synthesis only) ships first.
4. Foundry → **Stamp** one-shots, then **Kiln** kits.
