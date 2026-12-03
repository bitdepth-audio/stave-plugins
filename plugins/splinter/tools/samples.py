"""Splinter's sample set: fetch the accepted sources, then build the bundled
one-shots from them, with one manifest row per bundled file.

Runs on a remote build box (never the laptop), in a virtualenv with numpy and
soundfile. Downloaded archives are data: nothing inside them is executed.

    python3 -I samples.py fetch SRC_DIR [--origins samples/origins.csv]
    python3 -I samples.py build SRC_DIR OUT_DIR

Every source is a git repository pinned to a commit. `fetch` verifies its
license at that commit (the repository's own LICENSE file) before
downloading, and refuses anything that is not CC0 1.0, public domain or
CC BY 4.0 (docs/drums/sources.md on drums/foundation). With `--origins` it
fetches exactly the files a committed origins.csv names and checks each
against its sha256 (how CI and every machine rebuild the one-shots, which
are not in git); without, it lists the pinned trees for the articulations'
globs (authoring a new set).
`build` picks the best round robins, folds the close and overhead mics to
mono, trims the tails, normalises loudness per articulation and writes 16-bit
WAVs, `manifest.csv` (path, source, url, license, author, sha256,
retrieved_at), `origins.csv` (every source file each bundled file came from,
with its sha256) and `CREDITS.md`.
"""
import csv
import glob
import hashlib
import json
import os
import re
import sys
import time
import urllib.parse
import urllib.request

import numpy as np
import soundfile as sf

UA = {"User-Agent": "bitdepth-drums-fetch/0.1"}
ACCEPTED = {"CC0-1.0", "CC-BY-4.0", "public-domain"}

KARORYFER_AUTHOR = "Karoryfer Samples"
VCSL_AUTHOR = "Versilian Studios and the VCSL contributors"
VIRTUOSITY_AUTHOR = "Versilian Studios (drummer Austin McMahon, recorded at Virtuosity Musical Instruments)"
DRS_AUTHOR = "DrumGizmo.org (Lars Muldjord and Deva; kit by Jes Eiler of DRSDrums)"

SOURCES = {
    "karoryfer.big-rusty-drums": dict(
        repo="sfzinstruments/karoryfer.big-rusty-drums",
        commit="f07ce00df34a46b6b08375be56fe116cf15782bc",
        author=KARORYFER_AUTHOR,
        title="Karoryfer Big Rusty Drums",
    ),
    "karoryfer.unruly-drums": dict(
        repo="sfzinstruments/karoryfer.unruly-drums",
        commit="9bf75c2a1392f190cd1c264645653629f0b3a097",
        author=KARORYFER_AUTHOR,
        title="Karoryfer Unruly Drums",
    ),
    "vcsl": dict(
        repo="sgossner/VCSL",
        commit="c1ea7bcc3c7309650ab0da9d15c9cd1fbc4a4c7e",
        author=VCSL_AUTHOR,
        title="Versilian Community Sample Library",
    ),
    "virtuosity-drums": dict(
        repo="sfzinstruments/virtuosity_drums",
        commit="9f04cf9a734527edfbb0a4eee1f674e45bbf71bc",
        author=VIRTUOSITY_AUTHOR,
        title="Virtuosity Drums",
    ),
    # CC BY 4.0: credit is required. CREDITS.md carries it, and DrumGizmo
    # asks that it appear wherever other credits (e.g. to performers) do.
    "drumgizmo.drskit": dict(
        repo="sfzinstruments/DrumGizmo.DRSKit",
        commit="b01448990a31f722542f1812e56159a97a6a2a82",
        author=DRS_AUTHOR,
        title="DrumGizmo DRSKit",
    ),
}


def raw_url(name, path):
    s = SOURCES[name]
    return f"https://raw.githubusercontent.com/{s['repo']}/{s['commit']}/{urllib.parse.quote(path)}"


def tree_url(name):
    s = SOURCES[name]
    return f"https://github.com/{s['repo']}/tree/{s['commit']}"


BRD, UD, VCSL = "karoryfer.big-rusty-drums", "karoryfer.unruly-drums", "vcsl"
VIRT, DRS = "virtuosity-drums", "drumgizmo.drskit"
VIRT_S = "Samples/{mic}/{drum}/{mic}_{drum}_{art}_vl*.flac"
DRS_S = "DrumGizmo/DRSKit/Samples/{inst}/*-{inst}-{mic}.flac"

# The articulations, in key order (the SPLINTER block, C3 = 60 upward).
# Each: id, source, a glob per mic with its fold-down weight, the longest
# it may ring, and how its takes are told apart:
#   - a source that numbers its own layers and round robins (`_vl3_rr2`)
#     keeps them (layers re-ordered by measured loudness);
#   - a source that only orders its hits by strength (Virtuosity's `_vl7`,
#     DrumGizmo's `7-`) is pooled, sorted by measured loudness and cut into
#     `layers` contiguous groups (POOLED).
# OH weights stay low: the overhead arrives a few ms after the close mic
# and a mono fold of the two comb-filters if the overhead is loud.
def virt(drum, art, close):
    return [(VIRT_S.format(mic=close, drum=drum, art=art), 1.0), (VIRT_S.format(mic="oh", drum=drum, art=art), 0.35)]


def drs(inst, mics):
    return [(DRS_S.format(inst=inst, mic=m), w) for m, w in mics]


VIRT_KEY = re.compile(r"_([a-z]+\d?)_vl(\d+)\.flac$")  # (variant, hit)
DRS_KEY = re.compile(r"^(\d+)-")  # (hit)
POOLED = "pooled"

ARTICULATIONS = [
    ("rimshot", BRD, [("Samples/snare_14/rimshot/top/sn_rims_vl*_rr*.flac", 1.0),
                      ("Samples/snare_14/rimshot/oh/sn_rims_vl*_rr*.flac", 0.35)], 2.0, None),
    ("xstick", UD, [("Samples/s14/top/rr*/s14_sstick_vl*_rr*.flac", 1.0),
                    ("Samples/s14/ohl/rr*/s14_sstick_vl*_rr*.flac", 0.25),
                    ("Samples/s14/ohr/rr*/s14_sstick_vl*_rr*.flac", 0.25)], 1.5, None),
    ("rimtip", UD, [("Samples/s14/top/rr*/s14_rctip_vl*_rr*.flac", 1.0),
                    ("Samples/s14/ohl/rr*/s14_rctip_vl*_rr*.flac", 0.25),
                    ("Samples/s14/ohr/rr*/s14_rctip_vl*_rr*.flac", 0.25)], 1.2, None),
    ("rimshank", UD, [("Samples/s22/top/rr*/s22_rcshank_vl*_rr*.flac", 1.0),
                      ("Samples/s22/ohl/rr*/s22_rcshank_vl*_rr*.flac", 0.25),
                      ("Samples/s22/ohr/rr*/s22_rcshank_vl*_rr*.flac", 0.25)], 1.2, None),
    ("snshell", BRD, [("Samples/snare_14/sc/top/sn_sc_vl*_rr*.flac", 1.0),
                      ("Samples/snare_14/sc/oh/sn_sc_vl*_rr*.flac", 0.35)], 1.2, None),
    ("tomrim", BRD, [("Samples/tom_18/rc/cl/t18_rc_vl*_rr*.flac", 1.0),
                     ("Samples/tom_18/rc/oh/t18_rc_vl*_rr*.flac", 0.35)], 1.5, None),
    ("tomshell", BRD, [("Samples/tom_15/sc/cl/t15_sc_vl*_rr*.flac", 1.0),
                       ("Samples/tom_15/sc/oh/t15_sc_vl*_rr*.flac", 0.35)], 1.5, None),
    ("kickhoop", BRD, [("Samples/kick_24/rc/cl/k_rc_vl*_rr*.flac", 1.0),
                       ("Samples/kick_24/rc/oh/k_rc_vl*_rr*.flac", 0.35)], 1.2, None),
    ("holder", BRD, [("Samples/kick_24/tc/cl/k_tc_vl*_rr*.flac", 1.0),
                     ("Samples/kick_24/tc/oh/k_tc_vl*_rr*.flac", 0.35)], 1.2, None),
    ("hatstand", BRD, [("Samples/hihat_14/perc/cl/ht_perc_vl*_rr*.flac", 1.0),
                       ("Samples/hihat_14/perc/oh/ht_perc_vl*_rr*.flac", 0.35)], 0.9, None),
    ("sticks", VCSL, [("Membranophones/Struck Membranophones/Snare Drum, Modern 1/Snare2_stick_v*_rr*_Mid.wav", 1.0),
                      ("Membranophones/Struck Membranophones/Snare Drum, Modern 3/Snare4_stick_v*_rr*_Mid.wav", 1.0)], 0.6, None),
    ("bell", BRD, [("Samples/ride_22/bl/cl/rd_bl_vl*_rr*.flac", 1.0),
                   ("Samples/ride_22/bl/oh/rd_bl_vl*_rr*.flac", 0.35)], 2.5, None),
    # The second block (C4 = 72 upward).
    ("kickshell", BRD, [("Samples/kick_24/sc/cl/k_sc_vl*_rr*.flac", 1.0),
                        ("Samples/kick_24/sc/oh/k_sc_vl*_rr*.flac", 0.35)], 1.2, None),
    ("floorshell", BRD, [("Samples/tom_18/sc/cl/t18_sc_vl*_rr*.flac", 1.0),
                         ("Samples/tom_18/sc/oh/t18_sc_vl*_rr*.flac", 0.35)], 1.5, None),
    ("bigshell", BRD, [("Samples/tom_22/sc/cl/t22_sc_vl*_rr*.flac", 1.0),
                       ("Samples/tom_22/sc/oh/t22_sc_vl*_rr*.flac", 0.35)], 1.8, None),
    ("rackrim", BRD, [("Samples/tom_15/rc/cl/t15_rc_vl*_rr*.flac", 1.0),
                      ("Samples/tom_15/rc/oh/t15_rc_vl*_rr*.flac", 0.35)], 1.5, None),
    ("bigrim", BRD, [("Samples/tom_22/rc/cl/t22_rc_vl*_rr*.flac", 1.0),
                     ("Samples/tom_22/rc/oh/t22_rc_vl*_rr*.flac", 0.35)], 1.8, None),
    ("hatshank", BRD, [("Samples/hihat_14/tc_s/cl/ht_tc_s_vl*_rr*.flac", 1.0),
                       ("Samples/hihat_14/tc_s/oh/ht_tc_s_vl*_rr*.flac", 0.35)], 0.9, None),
    ("crashshank", DRS, drs("Crash_left_shank", [("OHL", 1.0), ("OHR", 0.35)]), 2.5, (DRS_KEY, 3)),
    ("buzz", VIRT, virt("snare", "buzz", "snaremic"), 1.5, (VIRT_KEY, 3)),
    ("stickshot", VIRT, virt("snare", "stickshot*", "snaremic"), 1.2, (VIRT_KEY, 6)),
    ("tomxstick", VIRT, virt("ltom", "crossstick", "mid"), 2.0, (VIRT_KEY, 3)),
    ("tomrimshot", VIRT, virt("ltom", "rimshot", "mid"), 2.0, (VIRT_KEY, 3)),
]

TAKE = re.compile(r"_(?:vl|v)(\d+)_rr(\d+)")
KEEP_RR = 4  # round robins kept per layer: the ones closest to the layer's median
TARGET_RMS_DB = -20.0  # the loudest layer's first 100 ms, per articulation
PEAK_CEILING_DB = -1.0
RATES = (44_100, 48_000)  # the sources' own rates; the voice resamples per take


def get(url):
    return urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120)


def verify_license(name):
    """The license as the source's own repository states it, at the pinned commit."""
    text = get(raw_url(name, "LICENSE")).read().decode("utf-8", "replace")
    if "CC0 1.0 Universal" in text and "ShareAlike" not in text and "NonCommercial" not in text:
        return "CC0-1.0"
    if "Attribution 4.0 International" in text and "ShareAlike" not in text and "NonCommercial" not in text:
        return "CC-BY-4.0"
    raise SystemExit(f"{name}: license at {raw_url(name, 'LICENSE')} is not an accepted one")


def iso(ts):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(ts))


def download(name, path, dest, sha=None):
    target = os.path.join(dest, path)
    if not os.path.realpath(target).startswith(os.path.realpath(dest) + os.sep):
        raise SystemExit(f"refusing a path outside the source dir: {path}")
    if not (os.path.exists(target) and (sha is None or sha256(target) == sha)):
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with get(raw_url(name, path)) as r, open(target + ".part", "wb") as f:
            f.write(r.read())
        os.replace(target + ".part", target)
    if sha is not None and sha256(target) != sha:
        raise SystemExit(f"{name}/{path}: sha256 {sha256(target)} is not the recorded {sha}")


def fetch(src, origins=None):
    os.makedirs(src, exist_ok=True)
    wanted = {}
    if origins:
        with open(origins, newline="") as fh:
            for row in csv.DictReader(fh):
                wanted.setdefault(row["source"], {})[row["origin"]] = row["origin_sha256"]
    for name, s in SOURCES.items():
        lic = verify_license(name)
        dest = os.path.join(src, name)
        os.makedirs(dest, exist_ok=True)
        with open(os.path.join(dest, "LICENSE.verified"), "w") as fh:
            fh.write(f"{lic}\n{raw_url(name, 'LICENSE')}\n{iso(time.time())}\n")
        print(f"{name}: {lic} at {s['commit'][:12]}", flush=True)
        if origins:
            files = wanted.get(name, {})
        else:
            tree = json.load(get(f"https://api.github.com/repos/{s['repo']}/git/trees/{s['commit']}?recursive=1"))
            globs = [g for _, srcname, mics, _, _ in ARTICULATIONS if srcname == name for g, _ in mics]
            files = {t["path"]: None for t in tree["tree"] if t["type"] == "blob" and any(glob_match(t["path"], g) for g in globs)}
        for path, sha in sorted(files.items()):
            download(name, path, dest, sha)
        print(f"  {len(files)} files", flush=True)


def glob_match(name, pattern):
    rx = "^" + re.escape(pattern).replace(r"\*", "[^/]*") + "$"
    return re.match(rx, name) is not None


def retrieved_at(src, name):
    return open(os.path.join(src, name, "LICENSE.verified")).read().split("\n")[2]


def sha256(path):
    with open(path, "rb") as fh:
        return hashlib.sha256(fh.read()).hexdigest()


def env_db(x, hop):
    n = len(x) // hop
    e = np.sqrt(np.mean(x[: n * hop].reshape(n, hop) ** 2, axis=1)) + 1e-12
    return 20 * np.log10(e)


def features(x, rate):
    """Loudness of the first 100 ms and spectral centroid: what a take is."""
    seg = x[: int(0.1 * rate)]
    rms = 20 * np.log10(np.sqrt(np.mean(seg**2)) + 1e-12)
    spec = np.abs(np.fft.rfft(seg * np.hanning(len(seg))))
    f = np.fft.rfftfreq(len(seg), 1 / rate)
    return rms, float((spec * f).sum() / (spec.sum() + 1e-12))


def fold(paths_weights):
    """Close and overhead mics summed to mono, aligned at the take's start;
    with the take's sample rate (every mic must share it)."""
    out, rate = None, None
    for path, w in paths_weights:
        x, sr = sf.read(path, always_2d=True, dtype="float64")
        if sr not in RATES:
            raise SystemExit(f"{path}: {sr} Hz, expected one of {RATES}")
        if rate is not None and sr != rate:
            raise SystemExit(f"{path}: {sr} Hz, the take's other mics are {rate} Hz")
        rate = sr
        m = x.mean(axis=1) * w
        if out is None:
            out = m
        else:
            n = max(len(out), len(m))
            out = np.pad(out, (0, n - len(out))) + np.pad(m, (0, n - len(m)))
    return out, rate


def trim(x, max_s, rate):
    """Start 1 ms before the onset; end where the ring meets the noise floor
    (or 60 dB down) or at max_s, with a half-cosine fade."""
    peak = np.max(np.abs(x))
    onset = int(np.argmax(np.abs(x) > peak * 0.05))
    x = x[max(0, onset - int(0.001 * rate)) :]
    hop = int(0.005 * rate)
    e = env_db(x, hop)
    floor = np.percentile(e[int(len(e) * 0.7) :], 20) if len(e) > 20 else -120
    limit = max(e.max() - 60.0, floor + 6.0)
    above = np.nonzero(e > limit)[0]
    end = min(len(x), (above[-1] + 1) * hop + int(0.02 * rate), int(max_s * rate))
    x = x[:end].copy()
    fade = min(int(0.25 * end), int(0.4 * rate))
    x[end - fade :] *= 0.5 * (1 + np.cos(np.linspace(0, np.pi, fade)))
    return x


def closest_to_median(ks, feats):
    """The KEEP_RR takes of a layer nearest its median loudness and colour."""
    med = np.median([feats[k][0] for k in ks]), np.median([feats[k][1] for k in ks])
    score = {k: abs(feats[k][0] - med[0]) / 1.5 + abs(np.log2(feats[k][1] / med[1])) / 0.15 for k in ks}
    return sorted(sorted(ks, key=lambda k: score[k])[:KEEP_RR])


def build(src, out):
    os.makedirs(out, exist_ok=True)
    for old in glob.glob(os.path.join(out, "*", "*.wav")):
        os.remove(old)
    licenses = {name: open(os.path.join(src, name, "LICENSE.verified")).read().split("\n")[0] for name in SOURCES}
    for name, lic in licenses.items():
        if lic not in ACCEPTED:
            raise SystemExit(f"{name}: {lic} is not accepted")
    rows, origins, report = [], [], []
    rng = np.random.default_rng(0x5_1173)
    for art, name, mics, max_s, pooled in ARTICULATIONS:
        base = os.path.join(src, name)
        key_rx = pooled[0] if pooled else TAKE
        takes = {}
        for pattern, w in mics:
            for p in sorted(glob.glob(os.path.join(base, pattern))):
                m = key_rx.search(os.path.basename(p))
                if m is None:
                    raise SystemExit(f"{art}: {p} does not name its take")
                key = tuple(int(g) if g.isdigit() else g for g in m.groups())
                takes.setdefault(key, []).append((p, w))
        if not takes:
            raise SystemExit(f"{art}: no source files under {base}")
        n_mics_first = len(next(iter(takes.values())))
        audio = {}
        for key, pw in takes.items():
            if name != VCSL and len(pw) != n_mics_first:
                raise SystemExit(f"{art}: take {key} has {len(pw)} mics, expected {n_mics_first}")
            audio[key] = (*fold(pw), pw)
        rates = {a[1] for a in audio.values()}
        if len(rates) != 1:
            raise SystemExit(f"{art}: takes at several rates {rates}")
        rate = rates.pop()
        feats = {k: features(trim(audio[k][0], max_s, rate), rate) for k in audio}
        layer_takes = []
        if pooled:
            # Hits ordered only by strength: sort by measured loudness and
            # cut into contiguous layers.
            ordered = sorted(audio, key=lambda k: feats[k][0])
            for chunk in np.array_split(np.arange(len(ordered)), pooled[1]):
                ks = closest_to_median([ordered[i] for i in chunk], feats)
                layer_takes.append((float(np.mean([feats[k][0] for k in ks])), ks[0], ks))
        else:
            for v in sorted({k[0] for k in audio}):
                ks = closest_to_median(sorted(k for k in audio if k[0] == v), feats)
                layer_takes.append((float(np.mean([feats[k][0] for k in ks])), v, ks))
        # Layers ordered by loudness, not by their source numbering.
        layer_takes.sort()
        trimmed = {k: trim(audio[k][0], max_s, rate) for _, _, ks in layer_takes for k in ks}
        top_loud = layer_takes[-1][0]
        gain_db = TARGET_RMS_DB - top_loud
        peak_db = 20 * np.log10(max(np.max(np.abs(x)) for x in trimmed.values()))
        gain_db = min(gain_db, PEAK_CEILING_DB - peak_db)
        g = 10 ** (gain_db / 20)
        os.makedirs(os.path.join(out, art), exist_ok=True)
        secs = 0.0
        for li, (loud, v, ks) in enumerate(layer_takes, start=1):
            for ri, k in enumerate(ks, start=1):
                x = trimmed[k] * g
                tpdf = (rng.random(len(x)) - rng.random(len(x))) / 32768.0
                pcm = np.clip(np.round((x + tpdf) * 32767.0), -32768, 32767).astype(np.int16)
                rel = f"{art}/{art}_v{li}_rr{ri}.wav"
                path = os.path.join(out, rel)
                sf.write(path, pcm, rate, subtype="PCM_16")
                secs += len(pcm) / rate
                srcs = audio[k][2]
                rel_srcs = [os.path.relpath(p, base) for p, _ in srcs]
                rows.append([rel, f"{SOURCES[name]['title']}: {' + '.join(rel_srcs)}", tree_url(name),
                             licenses[name], SOURCES[name]["author"], sha256(path), retrieved_at(src, name)])
                for p, w in srcs:
                    origins.append([rel, name, os.path.relpath(p, base), f"{w:.2f}", sha256(p)])
        report.append(f"{art:10s} {name:28s} layers {len(layer_takes)} rr {[len(ks) for _, _, ks in layer_takes]}"
                      f" gain {gain_db:+5.1f} dB  {secs:5.1f} s")
    with open(os.path.join(out, "manifest.csv"), "w", newline="") as fh:
        w = csv.writer(fh, lineterminator="\n")
        w.writerow(["path", "source", "url", "license", "author", "sha256", "retrieved_at"])
        w.writerows(rows)
    with open(os.path.join(out, "origins.csv"), "w", newline="") as fh:
        w = csv.writer(fh, lineterminator="\n")
        w.writerow(["path", "source", "origin", "fold_weight", "origin_sha256"])
        w.writerows(origins)
    write_credits(out, rows)
    print("\n".join(report))


def write_credits(out, rows):
    by = {}
    for r in rows:
        title = r[1].split(":")[0]
        by.setdefault((title, r[2], r[3], r[4]), []).append(r[0].split("/")[0])
    lines = [
        "# Splinter credits",
        "",
        "Generated by `tools/samples.py` from `manifest.csv`; do not edit by hand.",
        "Every bundled one-shot is derived (mic fold-down, trim, gain, 16-bit) from",
        "the sources below, under the license each states at its origin.",
        "",
        "| source | author | license | articulations | origin |",
        "|---|---|---|---|---|",
    ]
    for (title, url, lic, author), arts in sorted(by.items()):
        uniq = ", ".join(dict.fromkeys(arts))
        lines.append(f"| {title} | {author} | {lic} | {uniq} | {url} |")
    by_lic = sorted({(title, lic) for (title, _, lic, _) in by if lic == "CC-BY-4.0"})
    if by_lic:
        lines += [
            "",
            "CC BY 4.0 requires credit: " + ", ".join(t for t, _ in by_lic) + " (the articulations above) must be",
            "credited wherever Splinter's credits appear. DrumGizmo asks that music made with its samples",
            "credit \"Drum samples provided by DrumGizmo.org\" wherever other credits (e.g. to performers) appear.",
        ]
    lines.append("")
    with open(os.path.join(out, "CREDITS.md"), "w") as fh:
        fh.write("\n".join(lines))


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "fetch":
        fetch(sys.argv[2])
    elif len(sys.argv) == 5 and sys.argv[1] == "fetch" and sys.argv[3] == "--origins":
        fetch(sys.argv[2], sys.argv[4])
    elif len(sys.argv) == 4 and sys.argv[1] == "build":
        build(sys.argv[2], sys.argv[3])
    else:
        raise SystemExit(__doc__)
