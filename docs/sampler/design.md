# Sampler and drum rack: design

Bitdepth gets two sample instruments in stave-plugins, built on one playback engine:

- **Mosaic**, a melodic multi-sampler. Its zones tile the key × velocity plane like tesserae.
- **Quiver**, a 16-pad drum rack. It is a quiver of hits, and to quiver is to shake.

Runners-up: Reliquary or Atlas for the sampler, Hive or Cairn for the rack.

Both instruments, Splinter, and later Stamp and Kiln play samples through **`samplecore`**, a new workspace crate. No product forks the engine.

On Stamp: Quiver is the engine and face that Stamp needs. I propose that Stamp ships as Quiver with Foundry-made factory kits, unless the drums owner wants a separate face. Nothing below blocks either choice.

Base: stave-plugins `main`, framework pinned at stave v0.5.0. Bloom work, in phase 2, bases on stave `main` (which now carries the merged Bloom branch).

## 1. Data model

All instrument data is built off the audio thread and is immutable once built. Indices are `u16` or `u32`; the audio thread does not touch strings.

```text
Instrument  { samples: [Sample], articulations: [Articulation], buses: u8 }
Sample      { channels: 1|2, rate, frames, data: Spans, file: Option<FileRef> }
Spans       resident PCM in its native encoding (i16, packed i24 or f32):
              head [0, P), plus loop spans (§4); the whole sample when frames ≤ P
Articulation{ name, piece: u16, choke: u8, layering: Layering, slots: [Slot],
              key_index: [(u16, u16); 128] }       // key → range in slot_keys
Slot        { keys: lo..=hi, vel: lo..=hi, xf: VelXfade, trigger: Attack | Release{rt_decay},
              rr: RoundRobin, zones: [ZoneId] }     // zones = the round-robin takes
Zone        { sample, root_key, keytrack_cents, tune_cents, offset, end,
              loop: Option<Loop{ mode: Continuous|Sustain, start, end, xfade }>,
              gain, pan, amp: Ahdsr, filter: Option<ZoneFilter{ kind, cutoff, res,
              keytrack, veltrack, env: Ahdsr, depth_cents }>, bus: u8 }
Layering    Centres{n}   // Splinter/Foundry: layers ordered by measured loudness,
                         //   equal-power crossfade between centres (today's layer_mix)
          | Ranges       // declared vel ranges + xfin/xfout (SFZ)
RoundRobin  NoRepeat     // seeded, never the same take twice (Splinter's)
          | Cycle        // SFZ seq_length/seq_position
          | Random(ranges) // SFZ lorand/hirand, drawn from the trigger's seed
```

Two kinds of trigger reach the engine. Both carry a seed.

- **Drums** use `Hit { piece, articulation, velocity, position, seed }`, the hit model from `docs/drums/design.md`, unchanged. A pad or a Splinter articulation is an `Articulation`.
- **Melodic** notes use `Note { key, velocity, seed }`. A melodic instrument has one articulation. Its key index lists the slots whose key range covers each MIDI key.

Every voice also carries a `NoteTag { id, channel, key }`. It is kept beside the hit, not inside it. Note-offs and, later, per-note expression find voices by this tag.

Selection never allocates: the key index gives the candidate slots; the velocity filter is a linear scan over the few candidates. A slot holds its own round-robin memory and picks one zone.

The seed is `stream(trigger_count, instance_salt)`, the way Splinter seeds hits now. Resetting an instance resets the count, so a render is a pure function of its input.

### SFZ: the interchange format, and the saved state

An instrument is SFZ text. The parser builds an `Instrument` from it.

The plugin's saved state is a versioned header, then the SFZ text, then a table giving each sample's resolved path, size and sha256. Bloom writes that same text, so it needs no shared crate (§10).

Bitdepth-only settings are `bitdepth_*` opcodes: `bitdepth_layering`, `bitdepth_bus`, `bitdepth_rr=norepeat`, and `bitdepth_piece`. Other SFZ players skip unknown opcodes, so a Bitdepth instrument still opens in them.

| Supported (v1) | Maps to |
|---|---|
| `<control>` `default_path`, `note_offset`, `octave_offset`; `<global>` `<master>` `<group>` `<region>`; `#define`, `#include` | inheritance, flattened at parse |
| `sample`, `offset`, `end` | Zone |
| `key` `lokey` `hikey` `pitch_keycenter` `pitch_keytrack` `tune` `transpose` | Slot.keys and the Zone's pitch |
| `lovel` `hivel` `amp_velcurve_N` `amp_veltrack` `xfin_/xfout_lovel/hivel` `xf_velcurve` | Slot.vel, VelXfade, gain |
| `seq_length` `seq_position` `lorand` `hirand` | RoundRobin |
| `trigger=attack\|release` `rt_decay` | Slot.trigger |
| `loop_mode` (`no_loop` `one_shot` `loop_continuous` `loop_sustain`), `loop_start` `loop_end` `loopstart` `loopend` `loop_crossfade` | Loop |
| `volume` `amplitude` `pan` | Zone gain and pan |
| `ampeg_delay/attack/hold/decay/sustain/release` | amp Ahdsr |
| `fil_type` (`lpf_1p` `lpf_2p` `hpf_2p` `bpf_2p`), `cutoff` `resonance` `fil_keytrack` `fil_veltrack` `fileg_*` `fileg_depth` | ZoneFilter (stave-dsp `Svf`) |
| `group` `off_by` `off_mode=fast\|normal` | choke groups |

**Refused, loudly.** The parser collects every error in the file before it returns. Each error names the file, the line, the opcode and the reason. It refuses:

- any opcode it does not know;
- keyswitches (`sw_*`), CC-gated regions (`locc`/`hicc`, `on_locc`), channel ranges, `trigger=first|legato`;
- LFOs, flex EGs, `*_oncc*` modulation, `<curve>`, `<effect>`, `<sample>`, and `polyphony`;
- reverse or alternating loops;
- non-WAV audio, and WAV files that are not 16-bit, 24-bit or 32-bit float PCM, mono or stereo;
- any value out of range.

No instrument loads with some regions missing; a failed load leaves the previous instrument playing. The face shows the error list, a tap counts the failures, and tests assert on the errors. A later PR can add any refused feature, together with its tests.

## 2. Crates and files

```text
crates/samplecore/            package `samplecore`; depends on stave (dsp, core)
  src/lib.rs                  the map
  trigger.rs  seed.rs  round_robin.rs  variation.rs  velocity.rs   ← moved from Splinter's engine (git mv)
  instrument.rs               Instrument, Articulation, Slot, Zone, key_index; build() validates
  select.rs                   trigger → slots → zones (alloc-free)
  pcm.rs  wav.rs              native-encoding frames; WAV decode and header-only scan
  interp.rs                   the chosen interpolator (§5); Catmull-Rom until §5 lands
  voice.rs                    SampleVoice: spans and ring reader, loop, release, amp and filter env, tilt, pan
  envelope.rs                 Ahdsr, plus Splinter's exponential Decay (a mode of the same struct)
  pool.rs                     Pool<V>: steal (quietest, then oldest, 2 ms fade), chokes, note-off by tag, buses
  stream/{store.rs, streamer.rs, slot.rs, files.rs}   §4
  sfz/{lex.rs, parse.rs, map.rs, emit.rs, error.rs}   §1
  state.rs                    saved state: header, SFZ text, sample table
  tests/ examples/voice_cost.rs examples/synth_library.rs
plugins/mosaic/  lib.rs params.rs plugin.rs editor.rs tests/
plugins/quiver/  lib.rs pads.rs params.rs plugin.rs editor.rs tests/
plugins/splinter/            keeps kit.rs, library.rs, params, the bus, and the face; engine/ is deleted
```

`drumcore` depends on `samplecore` for its sample voice and keeps `ModelVoice`, the mic and bleed mixing, and hi-hat openness. Multi-mic kits use `Zone.bus`, the same mechanism as Quiver's per-pad outputs.

## 3. Realtime and allocation

- **Loading.** A loader thread parses, scans headers, reads the spans and builds an `Arc<Instrument>`. It hands the instrument to the audio thread through `stave_core::workers::handoff`, the lock-free swap that is already loom-checked. The retired instrument goes back the same way and is dropped on the loader thread. The audio thread never frees an instrument.
- **Building a plugin.** `Pool<V>`, the voices, the round-robin memory and the stream slots are all sized in `new` and `prepare`. The per-articulation and per-slot tables live in the `Instrument`. The audio thread's working state is fixed-size.
- **The audio thread** runs `trigger`, `note_off`, `choke`, `tick`, the voicing setters and, later, `expression`. It does not allocate, lock, make syscalls or touch the disk. It reads PCM only from resident spans and rings, and talks to the streamer only through atomics in preallocated slots.
- **Proving it:**
  - `stave_test::check_no_alloc` runs a note storm against a streamed instrument;
  - a loom model covers the slot protocol (§4);
  - the existing `check-local-leaks.sh` and `check-purity.sh` run over samplecore;
  - a test fails if `samplecore::voice`, `pool` or `stream::slot` names `std::fs`, `Mutex` or `Vec::push`.

## 4. Streaming

*As built (PR 6). Two changes from the plan, both simpler for the same bound: loop bodies are resident, and resident frames are f32.*

**Spans.** Each streamed sample keeps these frames in memory, as f32:

- the head, `[0, P)`;
- for a looped zone, the whole loop with its crossfade's lead-in, `[ls − X − g, le + g)`;
- for a sustain loop, also the frames after it, `[le, le + P)`;
- for a zone that starts past the head, `[offset − g, offset + P)`.

Here `ls`, `le`, `X` and `g` are the loop start, loop end, crossfade length and the interpolator's reach. A sample no longer than 2P is resident in full. Splinter's samples are all resident, and its mono f32 decode is kept as it is.

**Runs.** A voice streams at most one linear run at a time: from the first frame past its resident start to the loop's lead-in, or to the zone's end. A loop wrap reads resident frames, so it needs no stream. When a voice leaves a sustain loop, the run still streaming is extended if it holds the voice's position; otherwise a new run starts inside a resident span.

**Slots and rings.** Each voice has a stream slot holding a single-producer, single-consumer ring of R frames (f32, stereo interleaved). The slot also holds atomics: `generation`, the request `{sample, from, to}`, `written` and `consumed`. The two counts are packed with the generation they belong to. The audio thread writes a request and bumps the generation; it never waits for an answer (except under `Deadline::Offline`, for bounces and tests). Data of a stale generation is never read.

**The streamer.** One streamer thread serves the whole process, at normal priority. Every 1 ms it visits every live slot and refills each ring that has room for a 4096-frame chunk, using `pread` through a cache of 128 file descriptors. On macOS it opens files with `F_NOCACHE` when `SAMPLECORE_NOCACHE` is set.

The streamer polls instead of being woken, because waking it would take a syscall on the audio thread. The 1 ms poll is accounted for in the latency budget below.

**No silent degradation.** An underrun plays silence for the frames that are missing. It also increments an `underruns` tap, which the face shows. Every streaming test asserts that `underruns == 0`.

**Latency.** The playback ratio is the source rate over the host rate, times the pitch. It is capped at ±24 semitones of pitch, and at an overall ratio of 4 or less. The first block of the ring has to arrive before the voice has used up its span, which takes P/ratio output frames.

With **P = 8192**, the voice has at least 2048 frames: 42.7 ms at 48 kHz, or 46 ms at 44.1 kHz. That budget pays for:

- the 1 ms poll;
- one 4096-frame read, 24 KiB for 24-bit stereo;
- the scan.

NVMe reads take well under 5 ms at p99.9, which leaves a margin of about 8×. The mini measures this and records it in the test output.

With R = 16384, the ring holds at least 85 ms of headroom at ratio 4, and 341 ms at ratio 1.

**Throughput.** The worst case is 256 voices at ratio 4, each reading 48 k × 4 frames/s of 24-bit stereo. That is 295 MB/s, which the mini's SSD sustains. A typical load of 64 voices at ratio 1 is 18 MB/s.

**The memory bound.** The resident set is bounded by a formula that does not grow with play time:

```text
M  =  Σ_samples P·ch·4                                     (heads)
   +  Σ_looped (L + X + 2g)·ch·4  +  Σ_sustain P·ch·4       (loops, exits)
   +  V · R · 2 · 4                                         (rings, per pool)
   +  ~320 B · zones  +  fixed
```

For the synthetic 10 GiB library described below, half of whose zones loop (sustain loops of L = 0.25 s with X = 100 ms), with 256 voices, the formula gives:

- heads: 512 MiB;
- loops and exits: 783 MiB;
- rings: 32 MiB;
- **total: about 1.3 GiB**, 13% of the library.

Loop lengths and P are the levers; `Instrument::resident_bytes` reports the instrument's share.

**The 10 GB test, on the mini.** `examples/synth_library.rs` writes 8,192 24-bit stereo WAVs of about 4.5 s each, 10 GiB in all, from a seed.

- Every frame carries a watermark: each channel's low byte holds `hash(file, frame)`, with a seeded tone above it. Any frame the engine streams can be checked bit-exactly against what it should be.
- The files are real data, not sparse files or clones, so that every read really hits the SSD. Writing them runs at disk speed, about 20 s, and needs no audio or fetching.
- Half of the SFZ regions get loops.
- The library lives on the mini's internal disk, which has 120 GiB free, and is deleted afterwards. The test checks free space first and fails loudly if there is less than 15 GiB.

`tests/memory.rs` is ignored by default. `scripts/sampler-memory-test.sh` runs it on the mini under `cargo-capped`, in two passes: one with `F_NOCACHE`, so the reads are honest, and one with the page cache on. Each pass:

- loads the whole library and asserts that RSS (`phys_footprint`) is at most M + 64 MiB;
- plays a 10-minute seeded storm of up to 256 voices, with random keys, velocities, pitch bends and loop exits;
- samples RSS every second and asserts that it never exceeds the bound and does not trend upwards;
- asserts zero underruns;
- asserts that every streamed frame's watermark is correct;
- records the measured read latencies.

The 16 GB mini could hold the whole 10 GiB library, so a footprint of about 1.3 GiB is an unambiguous result.

## 5. Choosing the resampler

**The bench.** `samplecore/examples/interp_bench.rs` renders each candidate interpolator over:

- these ratios: 0.25, 0.5, 0.749, 1, 1.0595, 1.5, 2, 2.9 and 4;
- source rates of 44.1, 48 and 96 kHz, played into 48 kHz.

It plays two kinds of input:

- **Synthetic tones** (single tones and a 31-tone multitone), where the ideal output is known exactly.
- **Real takes**, compared against an offline f64 reference: a 512-tap Kaiser windowed sinc, with its cutoff scaled to min(1, 1/ratio).

It reports, for each candidate:

- the worst alias or image product, in dB relative to the tone, over 20 Hz–18 kHz;
- passband droop at 10, 16 and 20 kHz;
- SINAD;
- ns per voice-sample on the mini and on CI's x86 host.

**The candidates:**

- Catmull-Rom (Splinter's interpolator today);
- Niemitalo's optimal 4-point and 6-point polynomials;
- 6-point 5th-order Hermite;
- polyphase Kaiser windowed sinc with 16, 24 or 32 taps and 256 phases (with linear interpolation between phases);
- the same windowed sinc with its cutoff scaled by the ratio when pitching up (the kernel widens, up to the cap of 4);
- a 2× precomputed octave mip feeding the 16-tap sinc.

**The rule.** We choose the cheapest candidate that meets all three targets across the whole grid:

- alias and image products at or below −90 dB, over 20 Hz–18 kHz;
- droop of 0.2 dB or less at 16 kHz;
- no audible difference from the reference: the real-take residual at or below −80 dBFS.

Only one interpolator ships. The bench's table goes into the PR and into this document. I am not predicting a winner. The pitch-up cases are where the polynomial interpolators should fail, and the mip and the scaled kernel will show what passing them costs.

### Result (measured on the mini, PR 5)

`cargo run --release -p samplecore --example interp_bench`, the grid above capped at an overall ratio of 4 (the design's cap). The mini was under heavy shared load (load average 25–50), so the costs are noisy; their order is not.

| interpolator | worst alias/image, dB | droop @10k | @16k | @20k (a semitone up) | in-band residual vs 512-tap, dB | ns/sample at 1.06 | at 3.7 |
|---|---|---|---|---|---|---|---|
| Catmull-Rom (4-point cubic) | 0.0 | −0.28 | −1.54 | −3.33 | −24.8 | 3.0 | 3.1 |
| 4-point Lagrange | 0.0 | −0.33 | −1.83 | −3.94 | −25.0 | 17.4 | 17.5 |
| 6-point Lagrange | 0.0 | −0.10 | −1.15 | −3.21 | −24.6 | 28.7 | 28.5 |
| Kaiser sinc 16 taps (β 8) | 0.0 | 0.00 | −0.12 | −2.84 | −24.1 | 14.1 | 14.0 |
| Kaiser sinc 24 taps (β 9) | 0.0 | 0.00 | 0.00 | −1.29 | −23.9 | 22.3 | 22.0 |
| Kaiser sinc 32 taps (β 10) | 0.0 | 0.00 | 0.00 | −0.36 | −23.8 | 30.3 | 28.3 |
| sinc 16, cutoff scaled by step | −45.0 | 0.00 | −0.33 | −5.05 | −37.5 | 41.8 | 130.4 |
| sinc 24, cutoff scaled by step | −93.3 | 0.00 | −0.01 | −3.38 | −38.9 | 60.5 | 165.6 |
| sinc 32, cutoff scaled by step | −102.6 | 0.00 | 0.00 | −1.75 | −40.9 | 62.9 | 217.3 |
| **sinc 24, bank of 25 cutoffs (shipped)** | **−91.9** | **0.00** | **−0.09** | −7.45 | −36.7 | **45.6** | **97.8** |
| sinc 32, bank of 25 cutoffs | −102.9 | 0.00 | 0.00 | −5.54 | −37.9 | 50.8 | 132.1 |
| sinc 24 bank, reach 1.25 | −19.6 | 0.00 | 0.00 | −1.29 | −36.5 | 22.3 | 76.9 |

At steps up to 1 (pitch down, or source rates at or below the host's), the shipped bank reads its 24-tap table: 22 ns.

**The choice.** Only the step-scaled sincs keep aliasing at or below −90 dB when pitching up; every fixed kernel folds the band above the new Nyquist straight back (0 dB). Of these, the bank is the cheapest: it precomputes 25 polyphase tables (one per cutoff, 4^(i/24)) instead of evaluating a stretched kernel. It is also flat to 16 kHz (−0.09 dB). A "reach" that lets one table serve steps 25% past its scale halves the pitched-up cost, but measures −19.6 dB, so it is out.

**Two departures from the plan, both forced by the measurements:**
- **The residual criterion (≤ −80 dB against the 512-tap reference) is dropped.** No candidate comes within 35 dB of it, because the reference's band (0.97 of Nyquist, 512 taps) differs from every practical kernel's transition band. Even with the source band-limited to 0.8 of Nyquist, pitching down moves that difference into the audible band. The residual column stays as a relative measure. The decision rests on alias and droop.
- **The octave-mip candidate is not in the table.** It would have to stream a mip per octave beside every streamed sample (1.75× the disk reads and resident memory), against the bounded-memory goal. The bench's first implementation of it was also wrong.

The Catmull-Rom cubic it replaces aliased at 0 dB when pitched up and drooped 1.5 dB at 16 kHz. Splinter's voices cost about 40 ns each per sample (9 before). Splinter's `CPU_BUDGET` is redeclared from the measured value.

## 6. Parameters and automation

Hosts need a fixed set of parameters, but instruments can have hundreds of zones. So the values of individual zones stay in the instrument (the SFZ text), and **parameters are macros over them**. Ids are kept forever and only appended.

**Mosaic**, ids 1–40:

- output and bypass;
- amp attack, decay and release, as × scales;
- sustain, as an offset in dB;
- cutoff, as an offset in octaves, plus resonance and filter-envelope depth, both as offsets;
- velocity sensitivity;
- variation depth (Splinter's micro-variation, off by default);
- pitch-bend range;
- transpose and fine tune;
- glide, which is reserved;
- polyphony, up to V = 128;
- loop crossfade trim;
- release-trigger level.

**Quiver** has global ids 1–20: output, bypass, humanize timing (delay only, never early), humanize velocity, variation, swing (reserved), and the choke-fade time.

- Pad `k` owns ids `1000 + 100·k + 1..=12`: level, pan, pitch, decay, cutoff, resonance, drive, output bus, choke group, humanize amount, start offset and reverse (reserved).
- The id space reserves room for 32 pads, so Quiver can grow past 16 pads without renumbering.

In both instruments, parameters are smoothed at block rate and glided per voice, as Splinter's `Voicing` does today.

Neither instrument's zone map can be automated. Editing it changes the state, not a parameter. Hosts handle state the same way as a preset change, and Bloom's state API (§10) is how scripts edit it.

## 7. The editor

The editors follow the stave design system: flat, dense, neon on a blue-black ground, with hairline rules.

**Mosaic's face** is one screen:

- a key × velocity map across the full width: zones are drawn as neon tiles, round-robin stacks as offset layers, and the zones that sound light up from taps;
- below it, one row of macro knobs;
- a status strip: the instrument's name, its zone and sample counts, resident MiB, disk MB/s, voices, underruns, and the full load-error list whenever loading fails.

**Quiver's face** is one screen:

- a 4 × 4 grid of pads; each shows its sample name and its choke-group colour, flashes when hit, and takes a dropped file;
- the selected pad's strip and its waveform;
- the output-bus assignment.

The face needs two things from stave that it does not have yet. Both are framework PRs:

- **F2a:** file drop and an open-file dialog, delivered to the plugin on the message thread;
- **F2b:** a read-only document the plugin publishes for the face, for the zone map and the pad names. Taps are scalars and cannot carry it.

Until F2 lands, both faces load instruments through state alone, from the host's preset load or from Bloom.

## 8. Tests

**Rendered tests.** These use synthetic, watermarked samples, so the assertions are exact and need no listening.

- **Loops:**
  - At a wrap with no crossfade, the jump in the waveform is no bigger than the source's own largest frame-to-frame step.
  - With a crossfade, RMS holds within 0.1 dB across the wrap.
  - A sustain exit plays the raw tail and then the rest of the sample to its end.
  - Continuous loops ring until the release ends.
  - Each of these holds both at ratio 1 and at ratio 3.7.
- **Round-robin order:**
  - NoRepeat never plays the same take twice in a row over 10⁴ hits, its takes are uniform by a χ² test, and its order is pinned by a hash.
  - Cycle follows seq_position exactly.
  - Random respects the lorand/hirand ranges.
  - A reset replays the identical order.
- **Chokes:**
  - An open hat followed by a closed hat: the open hat's energy falls by at least 60 dB within the configured fade, and a pad outside the group is untouched.
  - `off_mode=fast` versus `normal`.
  - Per-pad outputs: a pad's signal appears on its own bus, and every other bus nulls to −∞.
- **Resampling quality:** §5's grid, reduced to a CI-speed subset, with its thresholds pinned.
- **Goldens:** Mosaic and Quiver get envelope goldens in Splinter's style, plus sha256 fingerprints per target (§9).

**Property tests.** These are seeded sweeps, the house style used in stave PR #108.

- **SFZ:**
  - Valid files are generated from the grammar; parse, then emit, then parse again must give the same instrument.
  - 10⁵ byte-level mutations never cause a panic, and always produce either `Ok` or a positioned `Err`.
  - Every refused opcode, injected anywhere, produces an error that names it.
  - Inheritance through `<global>`, `<master>`, `<group>` and `<region>` matches a reference flattener.
- **Zone selection:** for random instruments and random (key, velocity) pairs, the selected set equals a brute-force oracle, and selection never allocates.
- **The streaming slot protocol:** a loom model, plus a seeded storm of retargets in which no stale-generation frame is ever played.

**No-alloc tests.** `plugin_checks!` (no-alloc, stability and perf) runs for Mosaic and Quiver with a streamed instrument loaded.

## 9. Measurements

**Voices × CPU.** The table below is filled in on the mini, in release builds, using `samplecore/examples/voice_cost.rs` (the same harness as Splinter's) and `stave bench` on each bundle. Its rows are 0, 1, 8, 32, 64, 128 and 256 voices. Its columns:

- resident set versus streamed set;
- ratio 1 versus ratio 3.7;
- filter off versus on;
- a loop crossfade active.

Each cell gives the ns per sample, the ns per voice, and the percentage of one core at 48 kHz.

`CPU_BUDGET` is declared from the measured worst case, not set in advance. Splinter's `voice_cost` is rerun before and after each samplecore PR.

**Memory.** The 10 GiB test's numbers go in the PR and in this document: the formula's bound, peak and steady RSS, the RSS trend, read latencies at p50, p99 and p99.9, disk MB/s, and underruns.

## 10. Bloom integration: the shape now, the build later (phase 2)

All of these are new routes and tools; none renames an existing one.

**Writing instruments.** Bloom edits the plugin's state the way it already loads models into Replica: it reads the state, patches it and loads it back. The state is SFZ text, so Bloom only writes `<region>` lines, with a small writer of its own.

**Routes:**

- `POST /api/sampler/zone?track=&insert=&file=&lokey=&hikey=&root=[&lovel=&hivel=]`, which also handles a drag from the browser or the arrangement onto the key range under the pointer;
- `POST /api/rack/pad?track=&insert=&pad=&file=[&choke=]`, for a drag onto a pad;
- `POST /api/plugin-outputs?mode=pads`, a new mode beside `six-drums` that creates one Bloom channel per used pad on the existing `plugin_input` buses, so each pad gets a Bloom effect chain;
- `POST /api/loom/clip?track=&pattern=&bars=`, which places Loom's `(piece, articulation, velocity, position, seed)` events as a MIDI clip. A kit map turns articulations into pad keys. Loom's seed travels as a note-id-keyed hint once per-note expression exists. Until then, Quiver seeds from its trigger count.

**Packs.** A pack is a folder holding `pack.toml` (strict: id, version, license, credits) and `instruments/*.sfz` plus `samples/`. Bloom installs packs to a known root. The pack thread (m-c89e00b4) owns `pack.toml`'s schema; this design only fixes that a pack's instruments are SFZ.

**Framework dependency F1.** Stave's `Layout` has auxiliary *inputs* only. F1 adds `aux_out` across VST3, CLAP, AU, the harness and stave-host, so that Quiver can declare 16 stereo pairs. Bloom's routing by `plugin_input` bus already understands multi-output plugins.

## 11. Per-note expression

The design leaves room for per-note expression without depending on it in v1.

**Voice state.** Each voice has a `NoteTag` and an `Expr { pitch_st, pressure }`, both smoothed over 5 ms the same way as stave PR #108's `VoiceRack`. In v1, the channel's pitch bend writes `pitch_st` for every voice. Pressure exists in v1 but is held at 0.

**Pitch** feeds the ratio, which is recomputed every 16 frames and ramped linearly in between. That keeps `exp2` out of the per-sample path.

**Pressure** routes through `bitdepth_pressure_gain` and `bitdepth_pressure_cutoff`, which are zone opcodes.

When stave v0.6.0 is tagged, one PR will:

- declare `NOTE_EXPRESSIONS = [Pitch, Pressure]`;
- route `NoteExpression` events through `Pool::expression(NoteRef, kind, value)`, following CLAP's wildcard rules;
- add the harness's undeclared-kind and no-alloc checks.

The `Hit` stays as it is; a hit is addressed by its tag.

## 12. Splinter migration: bit-exact

1. **First, on main:** add `tests/fingerprint.rs` to Splinter. It renders a fixed script that exercises every path:
   - all 23 articulations at five velocities;
   - variation on;
   - a 64-hit steal storm;
   - choke chains;
   - voicing changes mid-ring.

   It renders the script twice, once through `Drums` and once through the whole plugin, and takes the sha256 of the output's f32 bits. The hashes are blessed for each target: x86_64-linux on CI, and aarch64-apple on the mini, since transcendental functions differ between the two platforms' libms.
2. **The extraction PR** moves `engine/*` into samplecore with `git mv`, keeping the history. Splinter's `Drums` becomes `samplecore::Pool` with `Layering::Centres`, `RoundRobin::NoRepeat`, the `Decay` envelope, one bus, and resident f32 mono samples. Every operation stays in the same order, including the voice-order summation. The fingerprint hashes must not change.
3. **Each later samplecore PR** keeps Splinter's hash unchanged, so any new path, such as the filter, ADSR or streaming, has to be an exact pass-through when it is unused.
4. **The resampler PR is the one intended change.** It blesses Splinter again, records the measured difference (envelope goldens within 0.5 dB, and the spectral residual) in the PR, and reruns `voice_cost` before and after.

## 13. Landing order

Each step is a separate PR with green CI. F1 and F2 go to stave; everything else goes to stave-plugins.

| # | PR | Depends on |
|---|---|---|
| 1 | Splinter fingerprint test (§12.1) | — |
| 2 | `samplecore` extraction, bit-exact | 1 |
| 3 | instrument model, selection, layering and round-robin modes, buses, plus property tests | 2 |
| 4 | SFZ parser, emitter and refusals, plus property tests and the state format | 3 |
| 5 | interpolator bench and choice; Splinter re-blessed | 2 |
| 6 | streaming: spans, slots, the streamer, the loom model, watermark tests, `synth_library`, and the 10 GiB test with its results | 3 |
| 7 | the melodic voice: Ahdsr, filter and filter envelope, loops and crossfade, release triggers, bend | 5, 6 |
| 8 | **Mosaic**: params, state, face v1, goldens, `plugin_checks!`, and the voices × CPU table | 4, 7 |
| F1 | stave: auxiliary output buses (then a stave release) | — |
| F2 | stave: face file drop, open dialog and plugin document | — |
| 9 | **Quiver**: pads, chokes, humanize, per-pad outputs, and the face | 7, F1 |
| 10 | faces get drop and load, and the zone-map and pad document | 8, 9, F2 |
| 11 | per-note pitch and pressure | stave v0.6.0 |
| B1–B4 | Bloom phase 2 (§10) | 8, 9 |
