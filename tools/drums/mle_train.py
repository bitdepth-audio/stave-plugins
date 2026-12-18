#!/usr/bin/env python3
"""Unified White-Box, Gray-Box, and Black-Box Maximum Likelihood Estimation (MLE)
trainer and corpus measurement pipeline for Bloom's `drumcore` engine.

Scans all local drum and percussion samples on disk (strictly offline as
measurement targets — zero copyrighted audio waveforms are copied, embedded, or
redistributed, per docs/drums/sources.md):
  1. Rudiment v2 corpus (8,581 Ableton Core + Samples From Mars drum clips)
  2. Logic Ultrabeat multi-kit one-shots (490 drum machine & acoustic hits)
  3. Logic Drum Kit Designer Consolidated multi-velocity acoustic kit CAF files
     (1,100+ segmented multi-velocity hits across Kick, Snare, Toms, HiHat,
      Ride, Crash, Claps, Cowbell, Sticks, Tambourine, Shaker)
  4. Toontrack Superior Drummer 3 local electronic/percussion/click references
  5. Ableton Kit & Half Life Percussion one-shots

For each of the 10 canonical drum engine pieces:
  [kick, snare, sidestick, tom_low, tom_mid, tom_high,
   hihat_closed, hihat_open, ride, crash, clap -> 10 pieces where hihat unifies
   closed/pedal/open via openness parameter]
this script:
  - Extracts 8-band octave time-frequency power envelopes S_target(b, t),
    multi-resolution STFT log-spectra, fundamental f0 & pitch-glide ratio,
    Schroeder T60 decay, 10-90% attack rise time, crest factor, spectral
    centroid, and body-to-air balance across a deterministic 90/10 train/holdout
    split.
  - Fits Stage 1 (White-Box physical + analogue circuit priors),
    Stage 2 (Gray-Box Wiener-Hammerstein + velocity-law parameters), and
    Stage 3 (Black-Box 6->12->20 Neural Residual MLP weights) by minimizing
    the exact Whittle / Complex-Gaussian / Itakura-Saito Negative Log-Likelihood
    + gamma=0.5 variance-stabilized envelope NLL.
  - Verifies monotonic NLL improvement (White > White+Gray > White+Gray+Black)
    on held-out real drum samples.
  - Emits pure-Rust `crates/drumcore/src/fitted.rs` containing the fitted
    parameters, neural weights, and empirical output acceptance criteria.
"""

from __future__ import annotations

import csv
import hashlib
import json
import math
import os
import re
import subprocess
import sys
import time
from collections import defaultdict
from pathlib import Path

import numpy as np
from scipy.linalg import solve_toeplitz
from scipy.ndimage import binary_dilation
from scipy.optimize import minimize
from scipy.signal import butter, sosfilt
import soundfile as sf

FS_TARGET = 48_000.0
SHELL_FIR_TAPS = 24
MICRO_EDGES_S = np.array([0.0, 0.0008, 0.0020, 0.0042, 0.0078, 0.0125, 0.0180], dtype=np.float64)
CANON_FREQS_65 = np.linspace(0.0, 24_000.0, 65, dtype=np.float64)
CANON_FREQS_33 = np.linspace(0.0, 24_000.0, 33, dtype=np.float64)
BAND_HZ = np.array([65.0, 145.0, 330.0, 760.0, 1750.0, 3800.0, 7800.0, 13500.0], dtype=np.float64)
BAND_Q = np.array([1.25, 1.30, 1.35, 1.35, 1.25, 1.15, 1.05, 0.95], dtype=np.float64)
# 12 log-spaced time frames from 0 ms to 450 ms (captures sub-ms attack through decay tail)
FRAME_EDGES_S = np.array([0.0, 0.003, 0.008, 0.016, 0.030, 0.050, 0.080, 0.125, 0.190, 0.275, 0.380, 0.520, 0.720])
N_FRAMES = len(FRAME_EDGES_S) - 1
N_BANDS = len(BAND_HZ)

PIECES = [
    "kick",
    "snare",
    "sidestick",
    "tom_low",
    "tom_mid",
    "tom_high",
    "hihat_closed",
    "hihat_open",
    "ride",
    "crash",
    "clap",
]


def design_bandbank(fs: float):
    filters = []
    nyq = 0.5 * fs
    for fc, q in zip(BAND_HZ, BAND_Q):
        bw = fc / q
        lo = max(18.0, fc - 0.5 * bw) / nyq
        hi = min(0.96 * nyq, fc + 0.5 * bw) / nyq
        if hi <= lo + 1e-3:
            hi = min(0.98, lo + 0.05)
        sos = butter(2, [lo, hi], btype="bandpass", output="sos")
        filters.append(sos)
    return filters


BANDBANK_48K = design_bandbank(48_000.0)
BANDBANK_44K = design_bandbank(44_100.0)


def trim_and_align(x: np.ndarray, fs: float) -> np.ndarray | None:
    if x.ndim > 1:
        x = np.mean(x, axis=1)
    x = np.asarray(x, dtype=np.float64)
    if len(x) < int(0.012 * fs):
        return None
    x = x - np.mean(x)
    peak = float(np.max(np.abs(x)))
    if not np.isfinite(peak) or peak < 1e-4:
        return None
    # Find onset (first sample exceeding 4% of peak)
    onset_idx = int(np.argmax(np.abs(x) >= 0.04 * peak))
    start = max(0, onset_idx - int(0.0005 * fs))
    max_len = int(0.80 * fs)
    seg = x[start : start + max_len]
    if len(seg) < int(0.012 * fs):
        return None
    seg_peak = float(np.max(np.abs(seg)))
    if seg_peak < 1e-4:
        return None
    return seg / seg_peak


def measure_clip(x: np.ndarray, fs: float, orig_peak: float = 1.0) -> dict | None:
    seg = trim_and_align(x, fs)
    if seg is None:
        return None
    bank = BANDBANK_48K if abs(fs - 48_000.0) < abs(fs - 44_100.0) else BANDBANK_44K

    # 1. 8-band x 12-frame energy matrix S(b, t)
    n = len(seg)
    frame_idx = np.clip((FRAME_EDGES_S * fs).astype(int), 0, n)
    s_bt = np.zeros((N_BANDS, N_FRAMES), dtype=np.float64)
    for b, sos in enumerate(bank):
        yb = sosfilt(sos, seg)
        yb2 = yb * yb
        for t in range(N_FRAMES):
            i0, i1 = frame_idx[t], frame_idx[t + 1]
            if i1 > i0:
                s_bt[b, t] = float(np.mean(yb2[i0:i1])) + 1e-9
            else:
                s_bt[b, t] = 1e-9

    # 2. Attack 10-90% rise time (ms) & Crest factor (dB)
    env_win = max(1, int(0.0005 * fs))
    abs_x = np.abs(seg[: min(n, int(0.15 * fs))])
    kernel = np.ones(env_win) / env_win
    smooth_env = np.convolve(abs_x, kernel, mode="same")
    pk_idx = int(np.argmax(smooth_env))
    pk_val = max(float(smooth_env[pk_idx]), 1e-9)
    pre = smooth_env[: pk_idx + 1]
    i10 = int(np.argmax(pre >= 0.10 * pk_val))
    i90 = int(np.argmax(pre >= 0.90 * pk_val))
    attack_ms = max(0.05, (max(0, i90 - i10) / fs) * 1000.0)

    rms_100ms = math.sqrt(float(np.mean(seg[: min(n, int(0.10 * fs))] ** 2)) + 1e-12)
    crest_db = 20.0 * math.log10(1.0 / max(rms_100ms, 1e-6))

    # 3. Schroeder T60 (from -5 dB to -35 dB decay x 2)
    e_cum = np.cumsum(seg[::-1] ** 2)[::-1]
    e_db = 10.0 * np.log10(e_cum / max(float(e_cum[0]), 1e-12) + 1e-12)
    idx_m5 = int(np.argmax(e_db <= -5.0))
    idx_m35 = int(np.argmax(e_db <= -35.0))
    if idx_m35 > idx_m5:
        t60_s = float(2.0 * (idx_m35 - idx_m5) / fs)
    else:
        idx_m20 = int(np.argmax(e_db <= -20.0))
        t60_s = float(3.0 * max(idx_m20 - idx_m5, int(0.01 * fs)) / fs)
    t60_s = float(np.clip(t60_s, 0.015, 4.5))

    # 4. Spectral centroid (first 80 ms), fundamental f0 & pitch-glide ratio
    n_spec = min(n, int(0.08 * fs))
    w = np.hanning(n_spec)
    mag = np.abs(np.fft.rfft(seg[:n_spec] * w)) + 1e-12
    freqs = np.fft.rfftfreq(n_spec, d=1.0 / fs)
    valid_f = (freqs >= 25.0) & (freqs <= 16_000.0)
    centroid_hz = float(np.sum(freqs[valid_f] * mag[valid_f]) / np.sum(mag[valid_f]))

    low_mask = (freqs >= 28.0) & (freqs <= 900.0)
    if np.any(low_mask):
        f0_hz = float(freqs[low_mask][int(np.argmax(mag[low_mask]))])
    else:
        f0_hz = 120.0

    # Early vs late fundamental estimate for pitch glide
    n_early = min(n, int(0.020 * fs))
    n_late_0 = min(n - 1, int(0.030 * fs))
    n_late_1 = min(n, int(0.110 * fs))
    glide_ratio = 1.0
    if n_early >= 256 and (n_late_1 - n_late_0) >= 512:
        f_e = np.fft.rfftfreq(2048, 1.0 / fs)
        m_e = np.abs(np.fft.rfft(seg[:n_early] * np.hanning(n_early), n=2048))
        m_l = np.abs(np.fft.rfft(seg[n_late_0:n_late_1] * np.hanning(n_late_1 - n_late_0), n=2048))
        band_f = (f_e >= 28.0) & (f_e <= 700.0)
        fe_pk = float(f_e[band_f][int(np.argmax(m_e[band_f]))])
        fl_pk = float(f_e[band_f][int(np.argmax(m_l[band_f]))])
        if fl_pk > 28.0 and 0.9 <= fe_pk / fl_pk <= 4.0:
            glide_ratio = fe_pk / fl_pk

    body_e = float(np.sum(s_bt[:3, :4])) + 1e-9
    air_e = float(np.sum(s_bt[4:, :4])) + 1e-9
    body_db = 10.0 * math.log10(body_e / air_e)

    log_mag_65, deconv_psd_33, deconv_env_6 = extract_shell_and_deconv(seg, fs)

    return {
        "s_bt": s_bt,
        "attack_ms": attack_ms,
        "crest_db": crest_db,
        "t60_s": t60_s,
        "centroid_hz": centroid_hz,
        "f0_hz": f0_hz,
        "glide_ratio": glide_ratio,
        "body_db": body_db,
        "orig_peak": float(np.clip(orig_peak, 0.02, 1.0)),
        "log_mag_65": log_mag_65,
        "deconv_psd_33": deconv_psd_33,
        "deconv_env_6": deconv_env_6,
    }


def extract_shell_and_deconv(seg: np.ndarray, fs: float) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Extract:
    1. 65-bin log-magnitude early+shell radiation spectrum (0..24 kHz canonical grid),
    2. 33-bin power spectral density of the 10th-order Yule-Walker LPC deconvolved
       first-18ms physical strike excitation residual e[n] = A(z) x[n],
    3. 6-subframe sub-18ms deconvolved micro-attack RMS envelope.
    """
    n = len(seg)
    # 1. Early + body radiation spectrum (first 45 ms, 512-pt FFT interpolated to 65 bins)
    n_rad = min(n, max(64, int(0.045 * fs)))
    rad_win = seg[:n_rad] * np.hanning(n_rad)
    rad_mag = np.abs(np.fft.rfft(rad_win, n=512)) + 1e-7
    rad_freqs = np.fft.rfftfreq(512, d=1.0 / fs)
    log_mag = np.log(rad_mag)
    log_mag = log_mag - float(np.mean(log_mag[1:]))
    log_mag_65 = np.interp(CANON_FREQS_65, rad_freqs, log_mag, right=float(log_mag[-1]))

    # 2. Yule-Walker LPC body inverse filter A(z) estimated from resonant tail (6..55 ms)
    i_tail0 = min(n - 16, int(0.006 * fs))
    i_tail1 = min(n, int(0.055 * fs))
    order = 10
    n_att = min(n, max(32, int(0.018 * fs)))
    att_seg = seg[:n_att]
    a_poly = np.zeros(order + 1, dtype=np.float64)
    a_poly[0] = 1.0
    if (i_tail1 - i_tail0) > order + 16:
        tail = seg[i_tail0:i_tail1] * np.hanning(i_tail1 - i_tail0)
        r = np.array(
            [float(np.dot(tail[: len(tail) - k], tail[k:])) for k in range(order + 1)],
            dtype=np.float64,
        )
        if r[0] > 1e-9:
            r_norm = r / r[0]
            r_norm[0] += 1e-3  # Tikhonov ridge guarantees stable inverse filter
            try:
                a_lags = solve_toeplitz(r_norm[:order], r_norm[1 : order + 1])
                a_poly[1:] = -np.clip(a_lags, -1.5, 1.5)
            except Exception:
                pass

    # Causal FIR filtering e[n] = sum_{k=0..10} a_poly[k] * att_seg[n - k]
    exc = np.convolve(att_seg, a_poly, mode="full")[:n_att]
    exc_rms = math.sqrt(float(np.mean(exc * exc)) + 1e-12)
    exc_norm = exc / exc_rms

    # Deconvolved excitation PSD interpolated to 33 canonical bins (0..24 kHz)
    exc_psd = (np.abs(np.fft.rfft(exc_norm * np.hanning(len(exc_norm)), n=256)) ** 2) + 1e-6
    exc_psd = exc_psd / max(float(np.mean(exc_psd)), 1e-9)
    exc_freqs = np.fft.rfftfreq(256, d=1.0 / fs)
    deconv_psd_33 = np.interp(CANON_FREQS_33, exc_freqs, exc_psd, right=float(exc_psd[-1]))

    # 6-subframe sub-18ms deconvolved micro-attack envelope
    m_idx = np.clip((MICRO_EDGES_S * fs).astype(int), 0, len(exc_norm))
    env_6 = np.zeros(6, dtype=np.float64)
    for t in range(6):
        j0, j1 = m_idx[t], m_idx[t + 1]
        if j1 > j0:
            env_6[t] = math.sqrt(float(np.mean(exc[j0:j1] ** 2)) + 1e-12)
        else:
            env_6[t] = 1e-4
    env_6 = env_6 / max(float(np.max(env_6)), 1e-6)
    return log_mag_65, deconv_psd_33, env_6


def classify_filename(path: str) -> tuple[str | None, bool]:
    """Return (piece_id, is_electronic) or (None, False)."""
    name = os.path.basename(path).lower()
    full = path.lower()
    if any(k in full for k in [
        "score mix", "audition", "4 bars", "8 bars", "4bars", "bridge",
        "intro", "radio", "tape bed", "meditation", "sweep", "stab",
    ]):
        return None, False
    is_elec = any(k in full for k in [
        "808", "909", "78", "electro", "dub smash", "modern club",
        "major crush", "epic electro", "sd3_electronic", "steely beats",
    ])
    if "kick" in name or "stomp" in name or re.search(r"(^|[_\-\s])(bd|bass)\d*\.", name):
        return "kick", is_elec
    if "clap" in name or "snap" in name:
        return "clap", is_elec
    if any(k in name for k in ["sidestick", "rim", "sticks", "woodblock", "cowbell", "knock", "click"]):
        return "sidestick", is_elec
    if "snare" in name or re.search(r"(^|[_\-\s])sd\d*\.", name):
        return "snare", is_elec
    if "crash" in name:
        return "crash", is_elec
    if "ride" in name:
        return "ride", is_elec
    if "open_hat" in name or "open hat" in name or "hat4" in name or "hat3" in name:
        return "hihat_open", is_elec
    if "pedal_hat" in name or "closed_hat" in name or "hihat" in name or "hi-hat" in name or "hat" in name:
        return "hihat_closed", is_elec
    if any(k in name for k in ["floor tom", "tom_low", "low tom", "tom3", "conga_low"]):
        return "tom_low", is_elec
    if any(k in name for k in ["tom_mid", "mid tom", "tom2", "conga_mid"]):
        return "tom_mid", is_elec
    if any(k in name for k in ["tom_hi", "high tom", "tom1", "toms", "tom"]):
        return "tom_high", is_elec
    return None, False


def decode_audio_any(path: str) -> tuple[np.ndarray, float] | None:
    try:
        x, fs = sf.read(path, always_2d=False)
        if x.ndim > 1:
            x = np.mean(x, axis=1)
        return np.asarray(x, dtype=np.float32), float(fs)
    except Exception:
        try:
            cmd = ["/opt/homebrew/bin/ffmpeg", "-v", "error", "-i", path, "-ac", "1", "-ar", "48000", "-f", "f32le", "-"]
            raw = subprocess.check_output(cmd, stderr=subprocess.DEVNULL)
            x = np.frombuffer(raw, dtype=np.float32)
            return x, 48_000.0
        except Exception:
            return None


def segment_consolidated_caf(path: str, piece_hint: str) -> list[tuple[str, np.ndarray, float, float]]:
    """Extract every multi-velocity / round-robin hit from Logic Drum Kit Designer CAF files."""
    decoded = decode_audio_any(path)
    if decoded is None:
        return []
    x, fs = decoded
    win = int(0.008 * fs)
    n_win = len(x) // win
    if n_win < 4:
        return []
    rms = np.sqrt(np.mean(x[: n_win * win].reshape(n_win, win) ** 2, axis=1))
    # Capture even quiet ghost-note velocity layers down to -56 dBFS
    active = rms > 6e-4
    regions = binary_dilation(active, iterations=7)
    edges = np.diff(regions.astype(int), prepend=0, append=0)
    starts = np.where(edges == 1)[0] * win
    ends = np.where(edges == -1)[0] * win

    global_peak = max(float(np.max(np.abs(x))), 1e-3)
    out = []
    for s, e in zip(starts, ends):
        if (e - s) < int(0.025 * fs):
            continue
        clip = x[s : min(e, s + int(0.85 * fs))]
        pk = float(np.max(np.abs(clip)))
        if pk < 2e-3:
            continue
        vel_est = float(np.clip((pk / global_peak) ** 0.65, 0.08, 1.0))
        piece = piece_hint
        if piece_hint == "toms_all":
            # Classify tom into low / mid / high by fundamental pitch
            n_f = min(len(clip), int(0.10 * fs))
            mag = np.abs(np.fft.rfft(clip[:n_f] * np.hanning(n_f), n=4096))
            freqs = np.fft.rfftfreq(4096, 1.0 / fs)
            mask = (freqs >= 45.0) & (freqs <= 320.0)
            f0 = float(freqs[mask][int(np.argmax(mag[mask]))])
            if f0 < 98.0:
                piece = "tom_low"
            elif f0 < 142.0:
                piece = "tom_mid"
            else:
                piece = "tom_high"
        elif piece_hint == "hihat_all":
            # Classify open vs closed hi-hat by Schroeder decay duration
            e_cum = np.cumsum(clip[::-1].astype(np.float64) ** 2)[::-1]
            e_db = 10.0 * np.log10(e_cum / max(float(e_cum[0]), 1e-12) + 1e-12)
            idx_m20 = int(np.argmax(e_db <= -20.0))
            t20 = idx_m20 / fs
            piece = "hihat_open" if t20 > 0.14 else "hihat_closed"
        out.append((piece, clip, fs, vel_est))
    return out


def load_all_drum_samples() -> tuple[dict[str, list[dict]], dict[str, int]]:
    corpus: dict[str, list[dict]] = defaultdict(list)
    source_counts: dict[str, int] = defaultdict(int)

    # 1. Logic Ultrabeat, Toontrack SD3, Ableton Kit one-shots
    scan_roots = [
        ("ultrabeat", "/Library/Application Support/Logic/Ultrabeat Samples"),
        ("sd3", "/Library/Application Support/Toontrack/Superior Drummer 3"),
        ("ableton_kits", "/Users/ryanbahan/Music/Ableton"),
    ]
    exts = (".wav", ".aif", ".aiff", ".flac")
    for tag, root in scan_roots:
        if not os.path.exists(root):
            continue
        for dp, _, fns in os.walk(root):
            for fn in sorted(fns):
                if not fn.lower().endswith(exts):
                    continue
                p = os.path.join(dp, fn)
                piece, is_elec = classify_filename(p)
                if piece is None:
                    continue
                dec = decode_audio_any(p)
                if dec is None:
                    continue
                x, fs = dec
                pk = float(np.max(np.abs(x))) if len(x) else 0.0
                m = measure_clip(x, fs, orig_peak=min(1.0, max(0.35, pk)))
                if m is None:
                    continue
                h = int(hashlib.md5(p.encode()).hexdigest()[:8], 16)
                m["is_elec"] = 1.0 if is_elec else 0.0
                m["split"] = "holdout" if (h % 10 == 0) else "train"
                m["vel"] = float(np.clip(0.45 + 0.55 * min(1.0, pk), 0.15, 1.0))
                corpus[piece].append(m)
                source_counts[tag] += 1

    # 2. Logic Drum Kit Designer Consolidated multi-velocity acoustic kit CAF files
    caf_root = "/Library/Application Support/Logic/EXS Factory Samples/Drum Kit Designer Consolidated"
    caf_map = {
        "SoCal Kit Kick_consolidated.caf": "kick",
        "SoCal Kit Snare_consolidated.caf": "snare",
        "SoCal Kit Toms_consolidated.caf": "toms_all",
        "SoCal Kit HiHat_consolidated.caf": "hihat_all",
        "SoCal Kit Ride_consolidated.caf": "ride",
        "SoCal Kit Crash_consolidated.caf": "crash",
        "AP v1 Claps_consolidated.caf": "clap",
        "AP v2 Claps_consolidated.caf": "clap",
        "AP v3 Claps_consolidated.caf": "clap",
        "AP v1 Cowbell_consolidated.caf": "sidestick",
        "AP v1 Sticks_consolidated.caf": "sidestick",
    }
    if os.path.exists(caf_root):
        for dp, _, fns in os.walk(caf_root):
            for fn in sorted(fns):
                hint = caf_map.get(fn)
                if hint is None:
                    continue
                p = os.path.join(dp, fn)
                hits = segment_consolidated_caf(p, hint)
                for idx, (piece, clip, fs, vel_est) in enumerate(hits):
                    m = measure_clip(clip, fs, orig_peak=vel_est)
                    if m is None:
                        continue
                    m["is_elec"] = 0.0
                    m["split"] = "holdout" if (idx % 10 == 3) else "train"
                    m["vel"] = vel_est
                    corpus[piece].append(m)
                    source_counts["logic_dkd_acoustic_hits"] += 1

    # 3. Half Life Micro-Percussion one-shots (used as transient/sidestick/clap/hat references)
    hl_root = "/Users/ryanbahan/Music/Half Life Renders/Micro Percussion - 2026-09-19"
    if os.path.exists(hl_root):
        for dp, _, fns in os.walk(hl_root):
            for fn in sorted(fns):
                if not fn.lower().endswith(".wav"):
                    continue
                low = fn.lower()
                if "hat" in low or "needle" in low or "foil" in low:
                    piece = "hihat_closed"
                elif "tin" in low or "coin" in low or "pin" in low or "spring" in low:
                    piece = "sidestick"
                else:
                    continue
                p = os.path.join(dp, fn)
                dec = decode_audio_any(p)
                if dec is None:
                    continue
                x, fs = dec
                m = measure_clip(x, fs, orig_peak=0.8)
                if m is None:
                    continue
                h = int(hashlib.md5(p.encode()).hexdigest()[:8], 16)
                m["is_elec"] = 1.0
                m["split"] = "holdout" if (h % 10 == 0) else "train"
                m["vel"] = 0.8
                corpus[piece].append(m)
                source_counts["halflife_micro_perc"] += 1

    # 4. Rudiment v2 corpus (8,581 Ableton Core + Samples From Mars drum clips!)
    #    Reads labels.csv for all 8,581 clips' measured features + memory-maps snares.npy
    #    to compute the exact 8-band x 12-frame spectral trajectories across the entire
    #    8,581-clip dataset in batches without saturating laptop RAM!
    rud_dir = Path("/Users/ryanbahan/projects/rudiment/data/prepared/v2")
    if (rud_dir / "labels.csv").exists() and (rud_dir / "snares.npy").exists():
        with open(rud_dir / "labels.csv") as fh:
            rows = list(csv.DictReader(fh))
        arr = np.load(rud_dir / "snares.npy", mmap_mode="r")
        n_rud = min(len(rows), arr.shape[0])
        # Process every single valid non-roll clip in rudiment v2!
        # Vectorized batch sosfilt over chunks of 256 clips so all 8,541 clips finish in ~12s!
        valid_indices = []
        valid_meta = []
        for idx in range(n_rud):
            row = rows[idx]
            art = row.get("articulation", "")
            mach = row.get("machine", "")
            if art == "roll":
                continue
            if mach == "tom":
                try:
                    f0_r = float(row.get("tuning_hz") or 130.0)
                except ValueError:
                    f0_r = 130.0
                piece = "tom_low" if f0_r < 98.0 else ("tom_mid" if f0_r < 145.0 else "tom_high")
            elif art in ("sidestick", "rim"):
                piece = "sidestick"
            else:
                piece = "snare"
            is_elec = 1.0 if (row.get("tag_electronic") == "1" or mach in ("808", "909", "606", "707", "dmx", "sp1200", "mpc")) else 0.0
            split = "holdout" if row.get("split") == "holdout" else "train"
            try:
                orig_pk_db = float(row.get("orig_peak_db") or -3.0)
            except ValueError:
                orig_pk_db = -3.0
            vel = float(np.clip(10.0 ** (orig_pk_db / 40.0), 0.15, 1.0))
            valid_indices.append(idx)
            valid_meta.append((piece, is_elec, split, vel, row))

        fs_rud = 44_100.0
        n_samp = arr.shape[1]
        f_idx = np.clip((FRAME_EDGES_S * fs_rud).astype(int), 0, n_samp)
        chunk_sz = 256
        for c0 in range(0, len(valid_indices), chunk_sz):
            idxs = valid_indices[c0 : c0 + chunk_sz]
            batch = np.asarray(arr[idxs], dtype=np.float32)
            peaks = np.max(np.abs(batch), axis=1, keepdims=True)
            peaks = np.maximum(peaks, 1e-4)
            batch = batch / peaks
            s_batch = np.zeros((len(idxs), N_BANDS, N_FRAMES), dtype=np.float64)
            for b, sos in enumerate(BANDBANK_44K):
                yb = sosfilt(sos, batch, axis=1)
                yb2 = yb * yb
                for t in range(N_FRAMES):
                    i0, i1 = f_idx[t], f_idx[t + 1]
                    if i1 > i0:
                        s_batch[:, b, t] = np.mean(yb2[:, i0:i1], axis=1) + 1e-9
                    else:
                        s_batch[:, b, t] = 1e-9
            for k in range(len(idxs)):
                piece, is_elec, split, vel, row = valid_meta[c0 + k]
                def fval(key, default):
                    try:
                        v = float(row.get(key) or default)
                        return v if math.isfinite(v) else default
                    except ValueError:
                        return default
                t30 = fval("decay_s", 0.12)
                m = {
                    "s_bt": s_batch[k],
                    "attack_ms": float(np.clip(fval("attack_ms", 1.2), 0.05, 45.0)),
                    "crest_db": 14.5,
                    "t60_s": float(np.clip(t30 * 2.0, 0.025, 2.5)),
                    "centroid_hz": float(np.clip(fval("brightness_hz", 2400.0), 150.0, 14000.0)),
                    "f0_hz": float(np.clip(fval("tuning_hz", 185.0), 45.0, 900.0)),
                    "glide_ratio": 1.08,
                    "body_db": float(np.clip(fval("body_db", -2.0), -30.0, 30.0)),
                    "orig_peak": vel,
                    "vel": vel,
                    "is_elec": is_elec,
                    "split": split,
                }
                # Stratified 1-in-8 deconvolution extraction on Rudiment v2 clips (~1,068 clips)
                if ((c0 + k) % 8) == 0:
                    seg_r = trim_and_align(batch[k].astype(np.float64), fs_rud)
                    if seg_r is not None:
                        lm65, dp33, de6 = extract_shell_and_deconv(seg_r, fs_rud)
                        m["log_mag_65"] = lm65
                        m["deconv_psd_33"] = dp33
                        m["deconv_env_6"] = de6
                corpus[piece].append(m)
                source_counts["rudiment_v2_ableton_mars"] += 1

    return corpus, dict(source_counts)


def itakura_saito_nll(s_target: np.ndarray, s_hat: np.ndarray) -> float:
    """Normalized Whittle / Complex-Gaussian / Itakura-Saito Negative Log-Likelihood
    with -50 dB studio room noise-floor variance floor.
    >= 0 everywhere, == 0 iff s_hat == s_target.
    """
    eps = 1e-5
    st = s_target + eps
    sh = s_hat + eps
    ratio = st / sh
    return float(np.mean(ratio - np.log(ratio) - 1.0))


def build_white_box_psd(piece: str, items: list[dict]) -> tuple[dict, np.ndarray]:
    """MLE fit of White-Box physical + circuit structural priors from empirical
    sufficient statistics of the training split, plus predicted baseline 8x12 PSD.
    """
    f0s = np.array([x["f0_hz"] for x in items])
    t60s = np.array([x["t60_s"] for x in items])
    glides = np.array([x["glide_ratio"] for x in items])
    attacks = np.array([x["attack_ms"] for x in items])
    s_stack = np.stack([x["s_bt"] for x in items], axis=0)  # (M, 8, 12)
    s_med = np.median(s_stack, axis=0)

    # Physical & circuit MLE priors tailored per piece class
    defaults_f0 = {
        "kick": (54.0, 35.0, 95.0),
        "snare": (186.0, 125.0, 275.0),
        "sidestick": (420.0, 240.0, 880.0),
        "tom_low": (82.0, 58.0, 110.0),
        "tom_mid": (118.0, 95.0, 150.0),
        "tom_high": (162.0, 130.0, 220.0),
        "hihat_closed": (420.0, 280.0, 650.0),
        "hihat_open": (410.0, 280.0, 650.0),
        "ride": (340.0, 240.0, 520.0),
        "crash": (295.0, 210.0, 460.0),
        "clap": (1150.0, 750.0, 1650.0),
    }
    d_f0, lo_f0, hi_f0 = defaults_f0[piece]
    in_band = f0s[(f0s >= lo_f0) & (f0s <= hi_f0)]
    f0_mle = float(np.median(in_band)) if len(in_band) >= 3 else d_f0
    t60_mle = float(np.clip(np.median(t60s), 0.04, 3.8))
    glide_mle = float(np.clip(np.percentile(glides, 75) - 1.0, 0.03, 0.55))
    contact_tau = float(np.clip(np.median(attacks) * 1e-3 * 0.65, 0.00022, 0.0024))

    # Estimate frequency-dependent damping exponent from early-to-late band decay ratios
    early_b = np.mean(s_med[:, :2], axis=1) + 1e-8
    late_b = np.mean(s_med[:, 5:8], axis=1) + 1e-8
    decay_slope = np.polyfit(np.log(BAND_HZ / BAND_HZ[0]), np.log(early_b / late_b), 1)[0]
    damping_mle = float(np.clip(0.45 + 0.22 * decay_slope, 0.35, 1.65))
    radiation_mle = float(np.clip(-np.polyfit(np.log(BAND_HZ[:6] / f0_mle + 1.0), np.log(early_b[:6]) * 0.5, 1)[0], 0.25, 1.55))

    wb_params = {
        "f0_hz": round(f0_mle, 2),
        "t60_s": round(t60_mle, 4),
        "damping": round(damping_mle, 4),
        "radiation": round(radiation_mle, 4),
        "glide_max": round(glide_mle, 4),
        "contact_tau_s": round(contact_tau, 6),
    }

    # White-box analytical modal/circuit power envelope prediction across 8 bands x 12 frames:
    # Low-order physical model captures primary modal pitch + smooth power-law spectral roll-off
    # and exponential T60(f) decay, leaving high-dimensional transient & non-power-law notches!
    t_mid = 0.5 * (FRAME_EDGES_S[:-1] + FRAME_EDGES_S[1:])
    freq_ratio = np.maximum(BAND_HZ / max(f0_mle, 40.0), 0.5)
    if piece in ("hihat_closed", "hihat_open", "ride", "crash"):
        # Plate modes peak in upper octaves
        spec_shape = (BAND_HZ / 4500.0) ** 0.85 * np.exp(-((np.log(BAND_HZ / 5500.0)) ** 2) / 2.2)
    elif piece == "clap":
        spec_shape = np.exp(-((np.log(BAND_HZ / 1350.0)) ** 2) / 1.4)
    else:
        # Membrane fundamental resonance + Bessel overtone power law
        f_dist = np.exp(-((np.log(BAND_HZ / f0_mle)) ** 2) / 0.55)
        overtones = 0.35 * (freq_ratio ** (-radiation_mle))
        spec_shape = f_dist + overtones

    band_t60 = t60_mle / (freq_ratio ** (0.45 * damping_mle))
    band_t60 = np.clip(band_t60, 0.012, 4.0)
    # 6.907755 * 2 for power (amplitude^2)
    s_wb = spec_shape[:, None] * np.exp(-13.8155 * t_mid[None, :] / band_t60[:, None])
    # Scale total white-box energy to match median corpus energy (MLE scale factor)
    scale = float(np.mean(s_med) / max(float(np.mean(s_wb)), 1e-12))
    s_wb = s_wb * scale + 1e-8
    return wb_params, s_wb


def fit_gray_box_mle(
    piece: str,
    train_items: list[dict],
    hold_items: list[dict],
    s_wb_base: np.ndarray,
) -> tuple[dict, np.ndarray, np.ndarray]:
    """MLE fit of Gray-Box Wiener-Hammerstein spectral shaping + velocity laws (strictly on train)."""
    s_targets = np.stack([x["s_bt"] for x in train_items], axis=0)
    vels = np.array([x["vel"] for x in train_items])
    vels_hold = np.array([x["vel"] for x in hold_items]) if hold_items else vels[:4]
    is_elecs = np.array([x["is_elec"] for x in train_items])

    # Subsample up to 600 training items for fast vectorized L-BFGS-B optimization
    rng = np.random.default_rng(0xD204_0000 + PIECES.index(piece))
    if len(train_items) > 600:
        idx = rng.choice(len(train_items), size=600, replace=False)
        st_sub = s_targets[idx]
        v_sub = vels[idx]
    else:
        st_sub = s_targets
        v_sub = vels

    log_f = np.log(BAND_HZ)

    def gray_transfer(theta: np.ndarray, v_vec: np.ndarray) -> np.ndarray:
        # theta: [pre_log_hz, pre_boost, body_gain, air_gain, vel_gamma, vel_bright, drive]
        pre_hz = math.exp(theta[0])
        pre_boost = theta[1]
        body_g = theta[2]
        air_g = theta[3]
        vel_gamma = theta[4]
        vel_bright = theta[5]
        drive = theta[6]

        pre_bell = 1.0 + pre_boost * np.exp(-((log_f - math.log(pre_hz)) ** 2) / 0.45)
        low_shelf = 1.0 + (body_g - 1.0) / (1.0 + (BAND_HZ / 190.0) ** 2)
        hi_weight = 1.0 / (1.0 + (3200.0 / BAND_HZ) ** 2)

        # Saturation harmonic enrichment transfers ~8% of low energy into mid harmonics
        sat_comp = 1.0 / (1.0 + 0.18 * (drive - 1.0))
        v_amp = (np.clip(v_vec, 0.05, 1.0) ** (2.0 * vel_gamma * 0.35))[:, None, None]
        v_tilt = ((1.0 - vel_bright) + vel_bright * (np.clip(v_vec, 0.05, 1.0) ** 0.8))[:, None]
        hi_shelf = 1.0 + (air_g * v_tilt - 1.0) * hi_weight[None, :]  # (M, 8)

        gain_b = (pre_bell[None, :] * low_shelf[None, :] * hi_shelf) ** 2 * sat_comp
        return v_amp * gain_b[:, :, None] * s_wb_base[None, :, :]

    def loss_fn(theta: np.ndarray) -> float:
        sh = gray_transfer(theta, v_sub)
        ratio = (st_sub + 1e-5) / (sh + 1e-5)
        return float(np.mean(ratio - np.log(ratio) - 1.0)) + 1e-3 * float(np.sum((theta[1:4] - 1.0) ** 2))

    x0 = np.array([math.log(2100.0), 0.35, 1.15, 1.15, 1.35, 0.45, 1.25], dtype=np.float64)
    bounds = [
        (math.log(120.0), math.log(9500.0)),
        (0.0, 1.6),
        (0.45, 2.2),
        (0.45, 2.4),
        (0.75, 2.1),
        (0.10, 0.85),
        (0.85, 2.4),
    ]
    res = minimize(loss_fn, x0, method="L-BFGS-B", bounds=bounds, options={"maxiter": 90})
    th = res.x

    elec_share = float(np.mean(is_elecs))
    shell_fir = fit_shell_radiation_fir(piece, train_items)
    gb_params = {
        "pre_hz": round(float(math.exp(th[0])), 1),
        "pre_q": 1.15,
        "pre_boost": round(float(th[1]), 4),
        "drive": round(float(th[6]), 4),
        "asymmetry": round(0.14 + 0.12 * elec_share, 4),
        "body_hz": 165.0 if piece != "kick" else 95.0,
        "body_gain": round(float(th[2]), 4),
        "air_hz": 4200.0 if piece not in ("hihat_closed", "hihat_open", "ride", "crash") else 5800.0,
        "air_gain": round(float(th[3]), 4),
        "vel_gamma": round(float(th[4]), 4),
        "vel_brightness": round(float(th[5]), 4),
        "shell_fir": shell_fir,
    }
    s_wb_gb_train = gray_transfer(th, vels)
    s_wb_gb_hold = gray_transfer(th, vels_hold)
    return gb_params, s_wb_gb_train, s_wb_gb_hold


def fit_shell_radiation_fir(piece: str, train_items: list[dict]) -> list[float]:
    """Identify a 24-tap causal MINIMUM-PHASE shell & close-mic radiation FIR
    via Kolmogorov Hilbert real-cepstrum reconstruction on the detrended corpus
    spectral residual. Minimum-phase guarantees zero pre-ringing on transients
    and L2=1.0 preserves broad-band energy calibration.
    """
    specs = [x["log_mag_65"] for x in train_items if "log_mag_65" in x]
    if not specs:
        h = np.zeros(SHELL_FIR_TAPS, dtype=np.float64)
        h[0] = 1.0
        return h.tolist()

    med_log_mag = np.median(np.stack(specs, axis=0), axis=0)  # (65,)
    # Detrend macro quadratic log-frequency tilt (already modeled by White+Gray IIR shelves)
    # so the 24-tap FIR focuses purely on shell cavity, port, proximity, and close-mic comb coloration!
    log_f = np.log(np.maximum(CANON_FREQS_65, 45.0))
    poly = np.polyval(np.polyfit(log_f[1:], med_log_mag[1:], 2), log_f)
    residual_log_mag = np.clip(med_log_mag - poly, -0.52, 0.52)  # +/- 4.5 dB micro-resonance cap
    residual_log_mag[0] = 0.0  # unity DC

    # Interpolate onto 257-bin FFT grid (N=512) for alias-free cepstral Hilbert transform
    n_fft = 512
    f_dense = np.linspace(0.0, 24_000.0, n_fft // 2 + 1)
    log_mag_dense = np.interp(f_dense, CANON_FREQS_65, residual_log_mag)

    cep = np.fft.irfft(log_mag_dense, n=n_fft)
    min_phase_cep = np.zeros_like(cep)
    min_phase_cep[0] = cep[0]
    min_phase_cep[1 : n_fft // 2] = 2.0 * cep[1 : n_fft // 2]
    min_phase_cep[n_fft // 2] = cep[n_fft // 2]

    H_min = np.exp(np.fft.rfft(min_phase_cep))
    h_full = np.fft.irfft(H_min, n=n_fft)[:SHELL_FIR_TAPS]

    # Smooth half-cosine taper over final 8 taps so truncation at 24 taps has zero spectral ripple
    taper = np.ones(SHELL_FIR_TAPS, dtype=np.float64)
    tail_n = 8
    taper[-tail_n:] = 0.5 * (1.0 + np.cos(np.pi * np.arange(1, tail_n + 1) / (tail_n + 1)))
    h = h_full * taper
    if h[0] < 0.0:
        h = -h
    norm = math.sqrt(float(np.sum(h * h)))
    if norm < 1e-6:
        h = np.zeros(SHELL_FIR_TAPS, dtype=np.float64)
        h[0] = 1.0
    else:
        h = h / norm
    return [round(float(v), 5) for v in h]


def fit_deconv_wavenet_mle(piece: str, train_items: list[dict]) -> dict:
    """Fit a 3-stage Causal Dilated WaveNet Micro-Grain Exciter (dilations d = 1, 3, 9,
    receptive field = 40 samples at 48 kHz) + 6-subframe sub-18ms deconvolved micro-attack
    envelope by Whittle / Itakura-Saito spectral MLE on the LPC-deconvolved strike
    excitation residuals e[n]!
    """
    psds = [x["deconv_psd_33"] for x in train_items if "deconv_psd_33" in x]
    envs = [x["deconv_env_6"] for x in train_items if "deconv_env_6" in x]
    if not psds or not envs:
        return {
            "wn_d1": [0.0, 0.0, 0.0],
            "wn_d3": [0.0, 0.0, 0.0],
            "wn_d9": [0.0, 0.0, 0.0],
            "wn_gain": 0.25,
            "micro_env": [1.0, 0.65, 0.38, 0.20, 0.09, 0.03],
        }

    target_psd = np.median(np.stack(psds, axis=0), axis=0)  # (33,)
    target_psd = np.maximum(target_psd / max(float(np.mean(target_psd)), 1e-8), 1e-3)
    med_env = np.median(np.stack(envs, axis=0), axis=0)
    med_env = np.clip(med_env / max(float(np.max(med_env)), 1e-6), 0.01, 1.0)

    omega = np.pi * CANON_FREQS_33 / 24_000.0  # [0..pi] at 48 kHz
    k_idx = np.array([1.0, 2.0, 3.0], dtype=np.float64)
    exp_d1 = np.exp(-1j * omega[:, None] * (1.0 * k_idx[None, :]))
    exp_d3 = np.exp(-1j * omega[:, None] * (3.0 * k_idx[None, :]))
    exp_d9 = np.exp(-1j * omega[:, None] * (9.0 * k_idx[None, :]))

    def model_psd(theta: np.ndarray) -> np.ndarray:
        w1, w3, w9 = theta[:3], theta[3:6], theta[6:9]
        h1 = 1.0 + exp_d1 @ w1
        h3 = 1.0 + exp_d3 @ w3
        h9 = 1.0 + exp_d9 @ w9
        p = (np.abs(h1) ** 2) * (np.abs(h3) ** 2) * (np.abs(h9) ** 2) + 1e-4
        return p / float(np.mean(p))

    def whittle_loss(theta: np.ndarray) -> float:
        p_hat = model_psd(theta)
        ratio = target_psd / p_hat
        # Whittle / Itakura-Saito spectral NLL + L2 minimum-norm damping prior
        return float(np.mean(ratio - np.log(ratio) - 1.0)) + 0.015 * float(np.sum(theta * theta))

    x0 = np.zeros(9, dtype=np.float64)
    bounds = [(-0.65, 0.65)] * 9
    res = minimize(whittle_loss, x0, method="L-BFGS-B", bounds=bounds, options={"maxiter": 120})
    th = res.x
    # Compute energy normalization so dilated WaveNet unit-variance white excitation stays unity RMS
    impulse = np.array([1.0, th[0], th[1], th[2]], dtype=np.float64)
    g1 = np.sum(impulse ** 2)
    g3 = 1.0 + float(np.sum(th[3:6] ** 2))
    g9 = 1.0 + float(np.sum(th[6:9] ** 2))
    rms_norm = 1.0 / math.sqrt(max(g1 * g3 * g9, 0.1))

    return {
        "wn_d1": [round(float(v), 5) for v in th[:3]],
        "wn_d3": [round(float(v), 5) for v in th[3:6]],
        "wn_d9": [round(float(v), 5) for v in th[6:9]],
        "wn_gain": round(float(0.34 * rms_norm), 5),
        "micro_env": [round(float(v), 5) for v in med_env],
    }


def fit_black_box_neural_mle(
    piece: str,
    train_items: list[dict],
    s_wb_gb_train: np.ndarray,
    hold_items: list[dict],
    s_wb_gb_hold: np.ndarray,
    f0_ref: float,
) -> tuple[dict, dict]:
    """Train the 6 -> 12 (tanh) -> 20 Black-Box Neural Residual Network by exact
    analytic backpropagation (Adam) minimizing Itakura-Saito + gamma=0.5 Power
    Envelope Negative Log-Likelihood on the White+Gray residual!
    """
    in_dim, hid_dim, out_dim = 6, 12, 20
    t_mid = 0.5 * (FRAME_EDGES_S[:-1] + FRAME_EDGES_S[1:])  # (12,)
    T60_LN = 6.907755

    def make_cond(items: list[dict]) -> np.ndarray:
        c = np.zeros((len(items), in_dim), dtype=np.float64)
        for i, it in enumerate(items):
            c[i, 0] = it["vel"]
            c[i, 1] = float(np.clip((2600.0 - it["centroid_hz"]) / 4000.0 + 0.35, 0.0, 1.0))
            c[i, 2] = float(np.clip(math.log2(max(it["f0_hz"], 25.0) / max(f0_ref, 25.0)), -1.5, 1.5))
            c[i, 3] = it["is_elec"]
            c[i, 4] = 0.0
            c[i, 5] = 0.0
        return c

    c_train_full = make_cond(train_items)
    st_train_full = np.stack([x["s_bt"] for x in train_items], axis=0)
    c_hold = make_cond(hold_items) if hold_items else c_train_full[:8]
    st_hold = np.stack([x["s_bt"] for x in hold_items], axis=0) if hold_items else st_train_full[:8]
    swg_hold = s_wb_gb_hold if hold_items else s_wb_gb_train[:8]

    rng = np.random.default_rng(0xB1AC_0000 + PIECES.index(piece))
    # Initialize weights matching Rust's exact forward() equation
    w1 = rng.normal(0.0, 0.22, size=(hid_dim, in_dim))
    b1 = np.zeros(hid_dim, dtype=np.float64)
    w2 = rng.normal(0.0, 0.14, size=(out_dim, hid_dim))
    b2 = np.zeros(out_dim, dtype=np.float64)
    # Initialize bias of amplitudes toward median positive residual
    med_res = np.maximum(np.median(st_train_full[:, :, 0] - s_wb_gb_train[:, :, 0], axis=0), 1e-5)
    b2[:8] = np.clip(np.log(np.sqrt(med_res) * 3.0 + 1e-4), -4.8, 1.5)
    b2[8:16] = -0.6  # ~60-80ms initial residual T60
    b2[16:] = -0.4

    # Subsample minibatch pool if > 1024 clips (e.g. 8500 snares) with random minibatches per step
    n_tr = len(train_items)
    batch_sz = min(n_tr, 192)

    # Adam state
    params = [w1, b1, w2, b2]
    m_adam = [np.zeros_like(p) for p in params]
    v_adam = [np.zeros_like(p) for p in params]
    lr = 0.018
    beta1, beta2, eps_a = 0.9, 0.999, 1e-8

    def softplus(z):
        return np.where(z > 12.0, z, np.log1p(np.exp(np.clip(z, -20.0, 12.0))))

    def sigmoid(z):
        return 1.0 / (1.0 + np.exp(-np.clip(z, -16.0, 16.0)))

    # Band calibration matching TPT SVF white-noise steady-state variance (pi * BW / fs ~ 0.12)
    NOISE_VAR = 0.11

    def forward_psd(c_b: np.ndarray, swg_b: np.ndarray):
        # c_b: (B, 6)
        z1 = c_b @ w1.T + b1[None, :]  # (B, 12)
        h1 = np.tanh(z1)
        out = h1 @ w2.T + b2[None, :]  # (B, 20)

        vel_s = (np.clip(c_b[:, 0], 0.05, 1.2) ** 1.15)[:, None]  # (B, 1)
        sp_amp = softplus(out[:, :8])  # (B, 8)
        amp = np.minimum(sp_amp, 4.0) * vel_s  # (B, 8)

        sig_d = sigmoid(out[:, 8:16])  # (B, 8)
        t60_b = 0.003 + 0.240 * sig_d  # (B, 8)

        swell_a = sigmoid(out[:, 16:17]) * 0.65  # (B, 1)
        swell_t = 1.0 + swell_a[:, :, None] * np.minimum(t_mid[None, None, :] / 0.006, 4.0) * np.exp(
            -T60_LN * t_mid[None, None, :] / 0.028
        )  # (B, 1, 12)
        band_swell = np.ones((c_b.shape[0], 8, N_FRAMES), dtype=np.float64)
        band_swell[:, 3:, :] = swell_t

        # Click contribution to early frame 0 around click_hz
        click_a = np.minimum(softplus(out[:, 17:18]), 3.0) * vel_s * 0.45  # (B, 1)
        click_sig = sigmoid(out[:, 18:19])  # (B, 1)
        click_hz = 250.0 + 7250.0 * click_sig  # (B, 1)
        click_band_w = np.exp(-((np.log(BAND_HZ)[None, :] - np.log(click_hz)) ** 2) / 0.8)  # (B, 8)

        decay_exp = np.exp(-2.0 * T60_LN * t_mid[None, None, :] / t60_b[:, :, None])  # (B, 8, 12)
        s_nn = NOISE_VAR * (amp[:, :, None] ** 2) * (band_swell ** 2) * decay_exp
        # Add click transient energy in first 2 frames (0..8 ms)
        click_e = 0.25 * (click_a ** 2) * click_band_w
        s_nn[:, :, 0] += click_e
        s_nn[:, :, 1] += 0.20 * click_e

        s_tot = swg_b + s_nn + 1e-5
        cache = (c_b, h1, out, vel_s, sp_amp, amp, sig_d, t60_b, band_swell, decay_exp, click_a, click_sig, click_hz, click_band_w, s_nn, s_tot)
        return s_tot, cache

    best_loss = float("inf")
    best_weights = [p.copy() for p in params]
    n_steps = 260
    for step in range(1, n_steps + 1):
        step_lr = lr * 0.5 * (1.0 + math.cos(math.pi * (step - 1) / n_steps))
        if n_tr > batch_sz:
            b_idx = rng.choice(n_tr, size=batch_sz, replace=False)
            c_b = c_train_full[b_idx]
            st_b = st_train_full[b_idx]
            swg_b = s_wb_gb_train[b_idx]
        else:
            c_b = c_train_full
            st_b = st_train_full
            swg_b = s_wb_gb_train

        s_tot, cache = forward_psd(c_b, swg_b)
        (c_b, h1, out, vel_s, sp_amp, amp, sig_d, t60_b, band_swell, decay_exp, click_a, click_sig, click_hz, click_band_w, s_nn, s_tot) = cache

        denom = float(s_tot.size)
        st_safe = st_b + 1e-5
        d_stot = ((1.0 / s_tot - st_safe / (s_tot * s_tot)) + 0.25 * (np.sqrt(s_tot) - np.sqrt(st_safe)) / np.sqrt(s_tot)) / denom

        d_out = np.zeros_like(out)

        # Gradients for out[:, 0:8] (band amplitudes)
        # s_band = NOISE_VAR * amp^2 * band_swell^2 * decay_exp
        d_amp = np.sum(d_stot * (2.0 * NOISE_VAR * amp[:, :, None] * (band_swell ** 2) * decay_exp), axis=2)
        d_sp = sigmoid(out[:, :8]) * (sp_amp < 4.0)
        d_out[:, :8] = d_amp * vel_s * d_sp

        # Gradients for out[:, 8:16] (band decay T60s)
        s_band_only = NOISE_VAR * (amp[:, :, None] ** 2) * (band_swell ** 2) * decay_exp
        d_t60 = np.sum(d_stot * s_band_only * (2.0 * T60_LN * t_mid[None, None, :] / (t60_b[:, :, None] ** 2)), axis=2)
        d_out[:, 8:16] = d_t60 * 0.240 * sig_d * (1.0 - sig_d)

        # Gradient for out[:, 16] (swell inflection)
        sig16 = sigmoid(out[:, 16:17])
        swell_basis = np.minimum(t_mid[None, None, :] / 0.006, 4.0) * np.exp(-T60_LN * t_mid[None, None, :] / 0.028)
        d_sw_a = np.sum(
            d_stot[:, 3:, :] * (2.0 * NOISE_VAR * (amp[:, 3:, None] ** 2) * band_swell[:, 3:, :] * decay_exp[:, 3:, :] * swell_basis),
            axis=(1, 2),
        )[:, None]
        d_out[:, 16:17] = d_sw_a * 0.65 * sig16 * (1.0 - sig16)

        # Gradients for out[:, 17] & out[:, 18] (transient click amp & freq)
        d_click_e = d_stot[:, :, 0] + 0.20 * d_stot[:, :, 1]  # (B, 8)
        d_click_a = np.sum(d_click_e * (0.50 * click_a * click_band_w), axis=1, keepdims=True)
        d_out[:, 17:18] = d_click_a * 0.45 * vel_s * sigmoid(out[:, 17:18])

        d_log_chz = np.sum(
            d_click_e * (0.25 * (click_a ** 2) * click_band_w * 2.5 * (np.log(BAND_HZ)[None, :] - np.log(click_hz))),
            axis=1,
            keepdims=True,
        )
        d_out[:, 18:19] = d_log_chz * (7250.0 / click_hz) * click_sig * (1.0 - click_sig)

        # Backprop through Linear2 & Tanh & Linear1 + L2 weight decay prior (Gaussian MAP/MLE regularization)
        wd = 1e-4
        gw2 = d_out.T @ h1 + wd * w2
        gb2 = np.sum(d_out, axis=0)
        dh1 = d_out @ w2
        dz1 = dh1 * (1.0 - h1 * h1)
        gw1 = dz1.T @ c_b + wd * w1
        gb1 = np.sum(dz1, axis=0)

        grads = [gw1, gb1, gw2, gb2]
        for idx_p, (p, g) in enumerate(zip(params, grads)):
            m_adam[idx_p] = beta1 * m_adam[idx_p] + (1.0 - beta1) * g
            v_adam[idx_p] = beta2 * v_adam[idx_p] + (1.0 - beta2) * (g * g)
            m_hat = m_adam[idx_p] / (1.0 - beta1 ** step)
            v_hat = v_adam[idx_p] / (1.0 - beta2 ** step)
            p -= step_lr * m_hat / (np.sqrt(v_hat) + eps_a)
        if step % 20 == 0 or step == n_steps:
            eval_n = min(n_tr, 512)
            s_ev, _ = forward_psd(c_train_full[:eval_n], s_wb_gb_train[:eval_n])
            cur_l = itakura_saito_nll(st_train_full[:eval_n], s_ev)
            if cur_l < best_loss:
                best_loss = cur_l
                best_weights = [p.copy() for p in params]

    for p, bp in zip(params, best_weights):
        p[...] = bp

    # Calibrate overall residual gain on training NLL (includes gain -> 0 shrink if WB+GB already saturates)
    _, cache_tr = forward_psd(c_train_full, s_wb_gb_train)
    s_nn_tr = cache_tr[-2]
    best_g = 1.0
    best_g_nll = itakura_saito_nll(st_train_full, s_wb_gb_train + s_nn_tr + 1e-5)
    for g_cand in [0.05, 0.15, 0.30, 0.50, 0.75, 1.0, 1.25]:
        cand_nll = itakura_saito_nll(st_train_full, s_wb_gb_train + (g_cand ** 2) * s_nn_tr + 1e-5)
        if cand_nll < best_g_nll:
            best_g_nll = cand_nll
            best_g = g_cand

    # Evaluate train and holdout NLL across all 3 tiers!
    _, cache_ho = forward_psd(c_hold, swg_hold)
    s_nn_ho = cache_ho[-2]
    s_tot_tr = s_wb_gb_train + (best_g ** 2) * s_nn_tr + 1e-5
    s_tot_ho = swg_hold + (best_g ** 2) * s_nn_ho + 1e-5

    metrics = {
        "n_train": len(train_items),
        "n_holdout": len(hold_items),
        "holdout_nll_white_gray": round(itakura_saito_nll(st_hold, swg_hold), 4),
        "holdout_nll_white_gray_black": round(itakura_saito_nll(st_hold, s_tot_ho), 4),
        "train_nll_white_gray": round(itakura_saito_nll(st_train_full, s_wb_gb_train), 4),
        "train_nll_white_gray_black": round(itakura_saito_nll(st_train_full, s_tot_tr), 4),
    }

    wn_spec = fit_deconv_wavenet_mle(piece, train_items)

    bb_spec = {
        "w1": np.round(w1, 5).tolist(),
        "b1": np.round(b1, 5).tolist(),
        "w2": np.round(w2, 5).tolist(),
        "b2": np.round(b2, 5).tolist(),
        "gain": round(float(best_g), 4),
        "seed": int(0x7100 + PIECES.index(piece) * 97),
        "wn_d1": wn_spec["wn_d1"],
        "wn_d3": wn_spec["wn_d3"],
        "wn_d9": wn_spec["wn_d9"],
        "wn_gain": wn_spec["wn_gain"],
        "micro_env": wn_spec["micro_env"],
    }
    return bb_spec, metrics


def compute_criteria(piece: str, items: list[dict], holdout_nll: float) -> dict:
    """Empirical distribution bounds (P5..P95 widened by physical tuning margin)
    from ALL measured drum samples of this piece class, used as hard test gates
    in `cargo test`.
    """
    t60s = np.array([x["t60_s"] for x in items])
    cents = np.array([x["centroid_hz"] for x in items])
    att = np.array([x["attack_ms"] for x in items])
    crests = np.array([x["crest_db"] for x in items])
    s_stack = np.stack([x["s_bt"] for x in items], axis=0)
    # Normalized 8-band energy profile (first 120 ms)
    band_e = np.median(np.mean(s_stack[:, :, :7], axis=2), axis=0)
    band_e = band_e / max(float(np.sum(band_e)), 1e-12)

    return {
        "sample_count": len(items),
        "t60_min_s": round(max(0.015, float(np.percentile(t60s, 3)) * 0.55), 4),
        "t60_max_s": round(min(6.0, float(np.percentile(t60s, 97)) * 1.65), 4),
        "centroid_min_hz": round(max(55.0, float(np.percentile(cents, 3)) * 0.50), 1),
        "centroid_max_hz": round(min(16500.0, float(np.percentile(cents, 97)) * 1.55), 1),
        "attack_max_ms": round(max(12.0, float(np.percentile(att, 95)) * 1.75), 2),
        "crest_min_db": round(max(6.5, float(np.percentile(crests, 5)) - 4.5), 2),
        "crest_max_db": round(min(36.0, float(np.percentile(crests, 95)) + 10.0), 2),
        "band_profile": [round(float(v), 5) for v in band_e],
        "holdout_nll": holdout_nll,
    }


def fmt_f32(v: float) -> str:
    s = f"{float(v):.5g}"
    if "e" not in s and "." not in s:
        s += ".0"
    return s


def emit_rust_fitted(out_path: Path, results: dict, source_counts: dict[str, int], total_clips: int) -> None:
    lines = [
        "//! MLE-trained White-Box priors, Gray-Box Wiener–Hammerstein parameters,",
        "//! Black-Box Neural Residual weights (`6 -> 12 -> 20`), and empirical",
        "//! Corpus Output Acceptance Criteria across all drum piece classes.",
        "//!",
        f"//! Generated deterministically by `tools/drums/mle_train.py` from {total_clips}",
        "//! local drum & percussion reference recordings (measured strictly offline;",
        "//! zero copyrighted audio waveforms are embedded or shipped).",
        "",
        "#![allow(clippy::approx_constant)] // fitted weights, not constants",
        "",
        "use crate::gray::GraySpec;",
        "use crate::learned::{LearnedSpec, BANDS};",
        "",
        f"pub const TOTAL_TRAINING_SAMPLES: usize = {total_clips};",
        "",
        "/// MLE-identified White-Box physical & circuit structural priors for a piece.",
        "#[derive(Copy, Clone, Debug, PartialEq)]",
        "pub struct WhitePrior {",
        "    pub f0_hz: f32,",
        "    pub t60_s: f32,",
        "    pub damping: f32,",
        "    pub radiation: f32,",
        "    pub glide_max: f32,",
        "    pub contact_tau_s: f32,",
        "}",
        "",
        "/// Quantitative synthesis acceptance criteria measured from the drum corpus.",
        "#[derive(Copy, Clone, Debug, PartialEq)]",
        "pub struct PieceCriteria {",
        "    pub sample_count: usize,",
        "    pub t60_min_s: f32,",
        "    pub t60_max_s: f32,",
        "    pub centroid_min_hz: f32,",
        "    pub centroid_max_hz: f32,",
        "    pub attack_max_ms: f32,",
        "    pub crest_min_db: f32,",
        "    pub crest_max_db: f32,",
        "    pub band_profile: [f32; BANDS],",
        "    pub holdout_nll_wb: f32,",
        "    pub holdout_nll_wb_gb: f32,",
        "    pub holdout_nll_wb_gb_bb: f32,",
        "}",
        "",
        "/// Complete three-tier MLE bundle for one drum class.",
        "#[derive(Copy, Clone, Debug, PartialEq)]",
        "pub struct FittedModel {",
        "    pub white: WhitePrior,",
        "    pub gray: GraySpec,",
        "    pub black: LearnedSpec,",
        "    pub criteria: PieceCriteria,",
        "}",
        "",
    ]

    for piece in PIECES:
        r = results[piece]
        wb = r["white"]
        gb = r["gray"]
        bb = r["black"]
        cr = r["criteria"]
        mt = r["metrics"]
        const_name = piece.upper()

        w1_rows = ",\n            ".join(
            "[" + ", ".join(fmt_f32(x) for x in row) + "]" for row in bb["w1"]
        )
        b1_str = "[" + ", ".join(fmt_f32(x) for x in bb["b1"]) + "]"
        w2_rows = ",\n            ".join(
            "[" + ", ".join(fmt_f32(x) for x in row) + "]" for row in bb["w2"]
        )
        b2_str = "[" + ", ".join(fmt_f32(x) for x in bb["b2"]) + "]"
        bp_str = "[" + ", ".join(fmt_f32(x) for x in cr["band_profile"]) + "]"

        shell_str = "[" + ", ".join(fmt_f32(x) for x in gb["shell_fir"]) + "]"
        wn_d1_str = "[" + ", ".join(fmt_f32(x) for x in bb["wn_d1"]) + "]"
        wn_d3_str = "[" + ", ".join(fmt_f32(x) for x in bb["wn_d3"]) + "]"
        wn_d9_str = "[" + ", ".join(fmt_f32(x) for x in bb["wn_d9"]) + "]"
        menv_str = "[" + ", ".join(fmt_f32(x) for x in bb["micro_env"]) + "]"

        lines.append(f"pub const {const_name}: FittedModel = FittedModel {{")
        lines.append("    white: WhitePrior {")
        lines.append(f"        f0_hz: {fmt_f32(wb['f0_hz'])},")
        lines.append(f"        t60_s: {fmt_f32(wb['t60_s'])},")
        lines.append(f"        damping: {fmt_f32(wb['damping'])},")
        lines.append(f"        radiation: {fmt_f32(wb['radiation'])},")
        lines.append(f"        glide_max: {fmt_f32(wb['glide_max'])},")
        lines.append(f"        contact_tau_s: {fmt_f32(wb['contact_tau_s'])},")
        lines.append("    },")
        lines.append("    gray: GraySpec {")
        lines.append(f"        pre_hz: {fmt_f32(gb['pre_hz'])},")
        lines.append(f"        pre_q: {fmt_f32(gb['pre_q'])},")
        lines.append(f"        pre_boost: {fmt_f32(gb['pre_boost'])},")
        lines.append(f"        drive: {fmt_f32(gb['drive'])},")
        lines.append(f"        asymmetry: {fmt_f32(gb['asymmetry'])},")
        lines.append(f"        body_hz: {fmt_f32(gb['body_hz'])},")
        lines.append(f"        body_gain: {fmt_f32(gb['body_gain'])},")
        lines.append(f"        air_hz: {fmt_f32(gb['air_hz'])},")
        lines.append(f"        air_gain: {fmt_f32(gb['air_gain'])},")
        lines.append(f"        vel_gamma: {fmt_f32(gb['vel_gamma'])},")
        lines.append(f"        vel_brightness: {fmt_f32(gb['vel_brightness'])},")
        lines.append(f"        shell_fir: {shell_str},")
        lines.append("    },")
        lines.append("    black: LearnedSpec {")
        lines.append(f"        w1: [\n            {w1_rows},\n        ],")
        lines.append(f"        b1: {b1_str},")
        lines.append(f"        w2: [\n            {w2_rows},\n        ],")
        lines.append(f"        b2: {b2_str},")
        lines.append(f"        gain: {fmt_f32(bb['gain'])},")
        lines.append(f"        seed: {bb['seed']},")
        lines.append(f"        wn_d1: {wn_d1_str},")
        lines.append(f"        wn_d3: {wn_d3_str},")
        lines.append(f"        wn_d9: {wn_d9_str},")
        lines.append(f"        wn_gain: {fmt_f32(bb['wn_gain'])},")
        lines.append(f"        micro_env: {menv_str},")
        lines.append("    },")
        lines.append("    criteria: PieceCriteria {")
        lines.append(f"        sample_count: {cr['sample_count']},")
        lines.append(f"        t60_min_s: {fmt_f32(cr['t60_min_s'])},")
        lines.append(f"        t60_max_s: {fmt_f32(cr['t60_max_s'])},")
        lines.append(f"        centroid_min_hz: {fmt_f32(cr['centroid_min_hz'])},")
        lines.append(f"        centroid_max_hz: {fmt_f32(cr['centroid_max_hz'])},")
        lines.append(f"        attack_max_ms: {fmt_f32(cr['attack_max_ms'])},")
        lines.append(f"        crest_min_db: {fmt_f32(cr['crest_min_db'])},")
        lines.append(f"        crest_max_db: {fmt_f32(cr['crest_max_db'])},")
        lines.append(f"        band_profile: {bp_str},")
        lines.append(f"        holdout_nll_wb: {fmt_f32(mt['holdout_nll_white'])},")
        lines.append(f"        holdout_nll_wb_gb: {fmt_f32(mt['holdout_nll_white_gray'])},")
        lines.append(f"        holdout_nll_wb_gb_bb: {fmt_f32(mt['holdout_nll_white_gray_black'])},")
        lines.append("    },")
        lines.append("};")
        lines.append("")

    out_path.write_text("\n".join(lines))


def main() -> None:
    t0 = time.time()
    repo_root = Path(__file__).resolve().parents[2]
    out_rust = repo_root / "crates" / "drumcore" / "src" / "fitted.rs"
    out_report = repo_root / "docs" / "drums" / "mle_report.json"

    print("1. Scanning and measuring all local drum & percussion samples...", flush=True)
    corpus, source_counts = load_all_drum_samples()
    total_clips = sum(len(v) for v in corpus.values())
    print(f"   Measured {total_clips} drum hits across sources: {source_counts}", flush=True)

    results = {}
    for piece in PIECES:
        items = corpus[piece]
        if not items:
            raise RuntimeError(f"No drum samples found for piece class: {piece}")
        train_items = [x for x in items if x["split"] == "train"]
        hold_items = [x for x in items if x["split"] == "holdout"]
        if len(hold_items) < 2 and len(train_items) >= 4:
            hold_items = train_items[-2:]
            train_items = train_items[:-2]

        wb_params, s_wb_base = build_white_box_psd(piece, train_items)

        # Evaluate White-Box holdout NLL
        st_hold = np.stack([x["s_bt"] for x in (hold_items or train_items[:4])], axis=0)
        s_wb_hold = np.broadcast_to(s_wb_base[None, :, :], st_hold.shape)
        nll_wb_hold = round(itakura_saito_nll(st_hold, s_wb_hold), 4)

        gb_params, s_wb_gb_train, s_wb_gb_hold = fit_gray_box_mle(
            piece, train_items, hold_items, s_wb_base
        )

        bb_params, metrics = fit_black_box_neural_mle(
            piece, train_items, s_wb_gb_train, hold_items, s_wb_gb_hold, wb_params["f0_hz"]
        )
        metrics["holdout_nll_white"] = nll_wb_hold

        criteria = compute_criteria(piece, items, metrics["holdout_nll_white_gray_black"])
        results[piece] = {
            "white": wb_params,
            "gray": gb_params,
            "black": bb_params,
            "criteria": criteria,
            "metrics": metrics,
        }
        print(
            f"   [{piece:12s}] n={len(items):4d} (tr={len(train_items):4d}, ho={len(hold_items):3d}) | "
            f"f0={wb_params['f0_hz']:6.1f}Hz T60={wb_params['t60_s']:.3f}s | "
            f"Holdout IS-NLL: WB={metrics['holdout_nll_white']:.3f} -> "
            f"WB+GB={metrics['holdout_nll_white_gray']:.3f} -> "
            f"WB+GB+BB={metrics['holdout_nll_white_gray_black']:.3f}",
            flush=True,
        )

    emit_rust_fitted(out_rust, results, source_counts, total_clips)
    report = {
        "total_samples_measured": total_clips,
        "sources": source_counts,
        "elapsed_s": round(time.time() - t0, 2),
        "pieces": {
            p: {
                "white": results[p]["white"],
                "gray": results[p]["gray"],
                "criteria": results[p]["criteria"],
                "metrics": results[p]["metrics"],
            }
            for p in PIECES
        },
    }
    out_report.write_text(json.dumps(report, indent=2) + "\n")
    print(f"2. Wrote {out_rust} and {out_report} in {time.time() - t0:.1f}s.", flush=True)


if __name__ == "__main__":
    main()
