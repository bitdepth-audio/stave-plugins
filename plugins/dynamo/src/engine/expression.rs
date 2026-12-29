//! Per-note expression's machine-side laws: the valve's hold, timbre
//! as the wire's damping, FORCE leaned on by the wheel, and KEYS (a
//! keyboard's wheel and aftertouch played as every note's timbre and
//! pressure through the voices' own per-note path).

use stave::dsp::{Voice, VoiceEvent, VoiceRack};
use stave::prelude::*;
use stave::NoteExpressionKind as X;

/// How long a pressed note's valve takes to take hold after the
/// envelope's attack (the strike is never cut).
pub(super) const VALVE_HOLD_MS: f32 = 20.0;

/// TIMBRE → the wire's loop damping, felt to steel: 0.6 at 0, the
/// voiced [`super::wire::DAMP`] at 0.5, 0.04 at 1 (monotone, two lines).
pub(super) fn timbre_damp(t: f32) -> f32 {
    if t <= 0.5 {
        0.6 - 0.7 * t
    } else {
        0.25 - 0.42 * (t - 0.5)
    }
}

/// FORCE leaned on by the player: from the knob's `base` up to full
/// drive at full wheel (or pressure, the harder of the two).
/// In KEYS the wheel and aftertouch play each note instead.
pub(super) fn lean(base: f32, expression: &Expression, keys: bool) -> f32 {
    if keys {
        return base;
    }
    let lean = expression.mod_wheel.max(expression.pressure) as f32;
    base + (1.0 - base) * lean
}

/// KEYS: the mod wheel as a note's TIMBRE. At rest (0) it is 0.5, the
/// wire as voiced, and full wheel is timbre 1 (steel).
pub fn keys_timbre(wheel: f32) -> f32 {
    0.5 + 0.5 * wheel
}

/// KEYS: the mod wheel and channel aftertouch become every note's
/// TIMBRE and PRESSURE on the rack's own per-note path. A move goes to
/// every note, and a new note starts where they are (the rack snaps a
/// value on its note-on frame). A controller that has never left rest
/// sends nothing, so its kind stays untouched and plays the plain path.
pub(super) fn keys_expression<V: Voice, const N: usize>(
    rack: &mut VoiceRack<V, N>,
    expression: &Expression,
    sent: &mut [Option<f32>; 2],
    on: Option<VoiceEvent>,
    timbre: impl Fn(f32) -> f32,
) {
    let kinds = [X::Timbre, X::Pressure];
    let now = [
        timbre(expression.mod_wheel as f32),
        expression.pressure as f32,
    ];
    let rest = [timbre(0.0), 0.0];
    for i in 0..2 {
        if sent[i] != Some(now[i]) && (sent[i].is_some() || now[i] != rest[i]) {
            sent[i] = Some(now[i]);
            rack.dispatch(VoiceEvent::Expression {
                id: -1,
                key: -1,
                channel: -1,
                kind: kinds[i],
                value: now[i],
            });
        } else if let (
            Some(VoiceEvent::On {
                id, key, channel, ..
            }),
            Some(value),
        ) = (on, sent[i])
        {
            rack.dispatch(VoiceEvent::Expression {
                id,
                key,
                channel,
                kind: kinds[i],
                value,
            });
        }
    }
}
