"""Download redistributable drum sources, verify each license at its origin, and
write docs/drums/manifest.csv rows (path, source, url, license, author, sha256,
retrieved_at). Runs on a remote build box, never on the laptop. Usage:
  python3 fetch_sources.py OUT_DIR MANIFEST_CSV
"""
import csv, hashlib, io, json, os, re, sys, time, urllib.request, zipfile

UA = {"User-Agent": "bitdepth-drums-fetch/0.1"}
KARORYFER = [  # (repo, release asset)
    ("karoryfer.big-rusty-drums", "v1.100/Big_Rusty_Drums_1100.zip"),
    ("karoryfer.frankensnare", "v2.100/Frankensnare_2100.zip"),
    ("karoryfer.swirly-drums", "v1.104/Swirly.Drums_1104.zip"),
    ("karoryfer.unruly-drums", "v1.100/Unruly_Drums_1100.zip"),
    ("karoryfer.gogodze-phu-vol-ii", "v1.001/Karoryfer_Gogodze_Phu_vol_II.v1.001.zip"),
]
AUDIO = re.compile(r"\.(wav|flac|ogg|aif|aiff)$", re.I)

def get(url):
    return urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=120)

def repo_license(repo):
    """The license as the kit's own repository states it (LICENSE, then README)."""
    for f in ("LICENSE", "LICENSE.md", "LICENSE.txt", "README.md"):
        try:
            t = get(f"https://raw.githubusercontent.com/sfzinstruments/{repo}/master/{f}").read().decode("utf-8", "replace")
        except Exception:
            try:
                t = get(f"https://raw.githubusercontent.com/sfzinstruments/{repo}/main/{f}").read().decode("utf-8", "replace")
            except Exception:
                continue
        if re.search(r"CC0|Creative Commons Zero|public domain", t, re.I):
            return "CC0-1.0", f
        if re.search(r"Attribution 4\.0|CC.BY.4\.0", t, re.I) and not re.search(r"ShareAlike|NonCommercial", t, re.I):
            return "CC-BY-4.0", f
    return None, None

def main(out, manifest):
    os.makedirs(out, exist_ok=True)
    new = not os.path.exists(manifest)
    with open(manifest, "a", newline="") as fh:
        w = csv.writer(fh)
        if new:
            w.writerow(["path", "source", "url", "license", "author", "sha256", "retrieved_at"])
        for repo, asset in KARORYFER:
            lic, where = repo_license(repo)
            print(f"{repo}: license {lic} (from {where})", flush=True)
            if lic not in ("CC0-1.0", "CC-BY-4.0"):
                print(f"  SKIPPED: license not verified as accepted", flush=True)
                continue
            url = f"https://github.com/sfzinstruments/{repo}/releases/download/{asset}"
            zpath = os.path.join(out, os.path.basename(asset))
            if not os.path.exists(zpath):
                t0 = time.time()
                with get(url) as r, open(zpath + ".part", "wb") as f:
                    while chunk := r.read(1 << 20):
                        f.write(chunk)
                os.rename(zpath + ".part", zpath)
                print(f"  downloaded {os.path.getsize(zpath)/1e9:.2f} GB in {time.time()-t0:.0f}s", flush=True)
            dest = os.path.join(out, repo)
            n = 0
            with zipfile.ZipFile(zpath) as z:
                for info in z.infolist():
                    if info.is_dir() or not AUDIO.search(info.filename):
                        continue
                    target = os.path.join(dest, info.filename)
                    os.makedirs(os.path.dirname(target), exist_ok=True)
                    data = z.read(info)
                    with open(target, "wb") as f:
                        f.write(data)
                    w.writerow([os.path.relpath(target, out), repo, url, lic, "Karoryfer Samples",
                                hashlib.sha256(data).hexdigest(), time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())])
                    n += 1
            os.remove(zpath)
            print(f"  {n} audio files", flush=True)

if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
