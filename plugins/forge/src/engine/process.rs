//! The audio block: the M/S strips tick under the modulation plane,
//! dry paths pad, output trims ramp from the table's declared
//! smoothing. Channel plumbing (lane slicing,
//! zeroing, peak metering) is the framework's `Lanes` scaffolding;
//! only the DSP is ours.

use stave::dsp::{ms_decode, ms_encode, Frame, Stage, StageKind};
use stave::prelude::*;

use crate::params::{stack, ForgeParams};

use super::modulation::{driver, Modulation};
use super::strip::Strip;
use super::telemetry::Observer;

/// The dry/wet blend, one spelling everywhere.
#[inline]
fn mix_dry(dry: f32, wet: f32, mix: f32) -> f32 {
    dry + (wet - dry) * mix
}

/// One `Smoother` per smoothed knob.
#[derive(Smoothers)]
#[smoothers(params = ForgeParams)]
pub(super) struct Smoothers {
    input: Smoother,
    mix: Smoother,
    output: Smoother,
    drive: Smoother,
    bias: Smoother,
    width: Smoother,
}

/// The primary stage's operating point for this sample; push-pull keeps
/// its asymmetry inside the table, where a frame bias would break the
/// baked antisymmetry.
pub(super) fn primary_frame(drive: f32, bias: f32, stack: usize) -> Frame {
    Frame {
        bias: if stack == stack::PUSH_PULL {
            0.0
        } else {
            bias * 0.5
        },
        drive: 1.0 + drive * 0.9,
        gain: 1.0,
    }
}

/// Set a strip's primary base frame and land it on the stage (only a
/// curve stage carries a frame); modulation displaces from the base.
fn set_primary(strip: &mut Strip, frame: Frame) {
    strip.primary_base = frame;
    let id = strip.amp().primary;
    if let Some(StageKind::Curve(cs)) = strip.amp_mut().as_chain_mut().stage_mut(id) {
        cs.set_pending(frame);
    }
}

/// The block: the M/S strips tick under the modulation plane.
/// Returns the block peaks for the observer. The signature IS the
/// access list — strips, modulation, observer, nothing else.
pub(super) fn process_block(
    block: &mut Block<'_>,
    p: &ForgeParams,
    smoothers: &mut Smoothers,
    strips: &mut PerChannel<Strip>,
    modulation: &mut Modulation,
    telemetry: &mut Observer,
) -> (f32, f32) {
    let SmoothersRamps { mut input, mut mix, mut output, mut drive, mut bias, mut width } = smoothers.ramp(block, p);
    let stack = p.stack.value().0 as usize;

    telemetry.begin_block();

    let frames = block.frames();
    let (in_buf, out_buf) = block.io();
    let in_chans = in_buf.channel_count();
    let out_chans = out_buf.channel_count();
    let active = in_chans.min(out_chans).min(2);
    for c in active..out_chans {
        out_buf.channel_mut(c)[..frames].fill(0.0);
    }

    const CHUNK: usize = 64;
    let mut peak_in = 0.0f32;
    let mut peak_out = 0.0f32;
    let mut in_g_arr = [0.0f32; CHUNK];
    let mut mix_arr = [0.0f32; CHUNK];
    let mut out_g_arr = [0.0f32; CHUNK];
    let mut drive_arr = [0.0f32; CHUNK];
    let mut bias_arr = [0.0f32; CHUNK];
    let mut width_arr = [0.0f32; CHUNK];
    let mut mid_in = [0.0f32; CHUNK];
    let mut mid_wet = [0.0f32; CHUNK];
    let mut side_wet = [0.0f32; CHUNK];
    let mut ld_arr = [0.0f32; CHUNK];
    let mut rd_arr = [0.0f32; CHUNK];
    let mut out0 = [0.0f32; CHUNK];
    let mut out1 = [0.0f32; CHUNK];

    let mut start = 0;
    while start < frames {
        let len = (frames - start).min(CHUNK);
        let end = start + len;
        for i in 0..len {
            in_g_arr[i] = db_to_amp(input.next());
            mix_arr[i] = mix.next();
            out_g_arr[i] = db_to_amp(output.next());
            drive_arr[i] = drive.next();
            bias_arr[i] = bias.next();
            width_arr[i] = width.next();
        }
        let mod_active = modulation.is_active();
        let const_point = !mod_active
            && drive_arr[..len].windows(2).all(|w| w[0] == w[1])
            && bias_arr[..len].windows(2).all(|w| w[0] == w[1])
            && width_arr[..len].windows(2).all(|w| w[0] == w[1]);

        match active {
            2 => {
                let in0 = &in_buf.channel(0)[start..end];
                let in1 = &in_buf.channel(1)[start..end];
                for i in 0..len {
                    peak_in = peak_in.max(in0[i].abs()).max(in1[i].abs());
                }
                if const_point {
                    let (mid_strip, side_strip) = strips.pair_mut();
                    let frame = primary_frame(drive_arr[0], bias_arr[0], stack);
                    let side_frame = Frame {
                        drive: (frame.drive * width_arr[0]).max(1e-3),
                        ..frame
                    };
                    set_primary(mid_strip, frame);
                    set_primary(side_strip, side_frame);
                    ld_arr[..len].copy_from_slice(in0);
                    rd_arr[..len].copy_from_slice(in1);
                    mid_strip.dry.process(&mut ld_arr[..len]);
                    side_strip.dry.process(&mut rd_arr[..len]);
                    for i in 0..len {
                        let (m64, s64) = ms_encode(in0[i], in1[i]);
                        let m = (m64 as f32) * in_g_arr[i];
                        mid_in[i] = m;
                        mid_wet[i] = m;
                        side_wet[i] = (s64 as f32) * in_g_arr[i];
                    }
                    let (vb, vd) = telemetry.scope_reference(mid_strip);
                    mid_strip.region.process(&mut mid_wet[..len]);
                    side_strip.region.process(&mut side_wet[..len]);
                    for i in 0..len {
                        telemetry.capture(start + i, vb + vd * mid_in[i], mid_wet[i], mid_strip);
                        let (lw0, rw0) = ms_decode(mid_wet[i] as f64, side_wet[i] as f64);
                        out0[i] = mix_dry(ld_arr[i], lw0 * out_g_arr[i], mix_arr[i]);
                        out1[i] = mix_dry(rd_arr[i], rw0 * out_g_arr[i], mix_arr[i]);
                        peak_out = peak_out.max(out0[i].abs()).max(out1[i].abs());
                    }
                } else {
                    for i in 0..len {
                        let (l, r) = (in0[i], in1[i]);
                        let (in_g, mix_v, out_g) = (in_g_arr[i], mix_arr[i], out_g_arr[i]);
                        let (mid_strip, side_strip) = strips.pair_mut();
                        let frame = primary_frame(drive_arr[i], bias_arr[i], stack);
                        let side_frame = Frame {
                            drive: (frame.drive * width_arr[i]).max(1e-3),
                            ..frame
                        };
                        set_primary(mid_strip, frame);
                        set_primary(side_strip, side_frame);
                        let ld = mid_strip.dry.tick(l);
                        let rd = side_strip.dry.tick(r);
                        let (m64, s64) = ms_encode(l, r);
                        let mut mid = (m64 as f32) * in_g;
                        let side = (s64 as f32) * in_g;
                        if mod_active {
                            let level = mid.abs().max(side.abs());
                            let conduction = if modulation.blocking_on() {
                                let id_a = mid_strip.amp().primary;
                                if let Some(StageKind::Curve(cs)) =
                                    mid_strip.amp_mut().as_chain_mut().stage_mut(id_a)
                                {
                                    cs.sense_tap()
                                } else {
                                    (mid.abs() * 4.0 - 1.0).max(0.0)
                                }
                            } else {
                                0.0
                            };
                            let mut feed = [0.0f32; 4];
                            feed[driver::LEVEL] = level;
                            feed[driver::CONDUCTION] = conduction;
                            feed[driver::RIPPLE] = level;
                            feed[driver::SUB] = mid;
                            let states = modulation.tick(&feed);
                            mid += 1.2 * modulation.sub_mix() * states[driver::SUB];
                            modulation.displace(&states, mid_strip);
                            modulation.displace(&states, side_strip);
                        }
                        let (vb, vd) = telemetry.scope_reference(mid_strip);
                        let mwet = mid_strip.region.tick(mid);
                        let swet = side_strip.region.tick(side);
                        telemetry.capture(start + i, vb + vd * mid, mwet, mid_strip);
                        let (lw0, rw0) = ms_decode(mwet as f64, swet as f64);
                        out0[i] = mix_dry(ld, lw0 * out_g, mix_v);
                        out1[i] = mix_dry(rd, rw0 * out_g, mix_v);
                        peak_out = peak_out.max(out0[i].abs()).max(out1[i].abs());
                    }
                }
                out_buf.channel_mut(0)[start..end].copy_from_slice(&out0[..len]);
                out_buf.channel_mut(1)[start..end].copy_from_slice(&out1[..len]);
            }
            1 => {
                let in0 = &in_buf.channel(0)[start..end];
                for i in 0..len {
                    peak_in = peak_in.max(in0[i].abs());
                }
                let mid_strip = &mut strips[0];
                if const_point {
                    set_primary(mid_strip, primary_frame(drive_arr[0], bias_arr[0], stack));
                    ld_arr[..len].copy_from_slice(in0);
                    mid_strip.dry.process(&mut ld_arr[..len]);
                    for i in 0..len {
                        let driven = in0[i] * in_g_arr[i];
                        mid_in[i] = driven;
                        mid_wet[i] = driven;
                    }
                    let (vb, vd) = telemetry.scope_reference(mid_strip);
                    mid_strip.region.process(&mut mid_wet[..len]);
                    for i in 0..len {
                        telemetry.capture(start + i, vb + vd * mid_in[i], mid_wet[i], mid_strip);
                        out0[i] = mix_dry(ld_arr[i], mid_wet[i] * out_g_arr[i], mix_arr[i]);
                        peak_out = peak_out.max(out0[i].abs());
                    }
                } else {
                    for i in 0..len {
                        let x = in0[i];
                        set_primary(mid_strip, primary_frame(drive_arr[i], bias_arr[i], stack));
                        let dry = mid_strip.dry.tick(x);
                        let driven = x * in_g_arr[i];
                        let (vb, vd) = telemetry.scope_reference(mid_strip);
                        let wet_raw = mid_strip.region.tick(driven);
                        telemetry.capture(start + i, vb + vd * driven, wet_raw, mid_strip);
                        out0[i] = mix_dry(dry, wet_raw * out_g_arr[i], mix_arr[i]);
                        peak_out = peak_out.max(out0[i].abs());
                    }
                }
                out_buf.channel_mut(0)[start..end].copy_from_slice(&out0[..len]);
            }
            _ => {}
        }
        start = end;
    }
    (peak_in, peak_out)
}
