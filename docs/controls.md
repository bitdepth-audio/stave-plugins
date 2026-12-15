# Controls: what the player's MIDI controllers do

Bitdepth's instruments (Chime, Opal, Dynamo, Fracture) answer the sustain pedal,
pitch bend, the mod wheel and channel pressure (aftertouch). They arrive
the same way in every format:

| Format | How a controller reaches the instrument |
|---|---|
| CLAP | `CLAP_EVENT_MIDI` (the note port takes the MIDI dialect) |
| AU | `MusicDeviceMIDIEvent` |
| VST3 | `IMidiMapping`: the host maps CC 1, 2, 11, 64, aftertouch and pitch bend onto hidden, non-automatable "MIDI" parameters, which the processor turns back into the same events |

All of them land in the plugin as `EventKind::Expression` events at
their frames, sample-accurate like notes. Channels are not told apart:
these are not per-note (MPE) instruments.

## The same on every instrument

- **Sustain (CC 64)**: down from 64 of 127. While it is down, a released
  key keeps sounding. Lifting it releases every key it held that is not
  still pressed. Striking a held key again is a new note, which the pedal
  holds afresh once that key is released. (`stave_core::expression::Sustain`)
- **Pitch bend**: ±2 semitones, on every sounding voice. It glides over
  ~5 ms like the mod matrix's displacements, so a stepped bend never
  clicks.

## Per instrument

| Instrument | Mod wheel (CC 1) | Aftertouch |
|---|---|---|
| **Chime** | **Vibrato depth**: a 5.5 Hz sine on the pitch, up to ±50 cents at full wheel | The same vibrato. The deeper of wheel and pressure wins |
| **Opal** | **Brightness**: every modulator's depth (the FM index, which velocity already plays) opens up to 2× at full wheel, +6 dB of sidebands | The same brightness. The more of the two wins |
| **Dynamo** | **FORCE**: leans the drive from the FORCE knob (with its motion) up to full drive at full wheel | Leans on FORCE the same way. The harder of the two wins: play into the machine |
| **Fracture** | **Vowel lean**: leans the vowel from the VOWEL knob toward U, up to 60% of the way at full wheel (gliding over ~5 ms) | The same lean. The more of the two wins |

The bend also retunes Dynamo's wires, not only its rotor, so the body
sings at the bent pitch.

CC 2 (breath) and CC 11 (expression) reach the instruments too, but no
instrument maps them yet.

## Where it is checked

`stave_test::expression_tests!` runs in each instrument's
`tests/expression.rs`, through the real VST3 and CLAP wrappers:

- a note released under the pedal sounds exactly like a held one, and
  lifting the pedal releases it exactly like a note-off would;
- full bend moves the note's strongest partial up 2 semitones;
- the mod wheel and aftertouch each change the sound.

The no-allocation check plays the pedal, bend, wheel and pressure
alongside its note storm.
