//! Disk streaming (docs/sampler/design.md §4). A streamed sample keeps
//! only its head (and its loop) in memory; each voice has a [`Slot`]: a
//! ring that one process-wide streamer thread fills from the file ahead
//! of the voice. The audio thread never touches the disk: it writes a
//! request and reads frames the streamer has published, through atomics
//! alone. A frame not there in time plays as silence and is counted
//! ([`Bank::underruns`]); every test asserts the count stays 0.
//!
//! ```text
//! audio thread (voice)                 streamer thread
//! request {sample, from, to}           sees gen change → restarts at `from`
//! gen += 1 (Release)  ───────────────▶ reads the file, converts to f32,
//! consumed = lowest frame still needed  writes ring[count % R], then
//! reads ring[k] for k < written  ◀───── written = (gen, count) (Release)
//! ```
//!
//! Written and consumed counts carry the generation they belong to, so a
//! frame of an earlier request is never played after a retarget.

use std::cell::UnsafeCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use crate::wav::{self, WavInfo};

/// Frames each streamed sample keeps resident from its start.
pub const PRELOAD: usize = 8_192;
/// Frames a voice's ring holds.
pub const RING: usize = 16_384;
/// Frames the streamer reads at once.
pub const CHUNK: usize = 4_096;
/// The streamer's period.
pub const PERIOD: Duration = Duration::from_millis(1);
/// The highest playback ratio a streamed voice may run at: the preload
/// covers `PRELOAD / MAX_RATIO` output frames of disk latency.
pub const MAX_RATIO: f64 = 4.0;

const GEN_SHIFT: u32 = 40;
const COUNT_MASK: u64 = (1 << GEN_SHIFT) - 1;

fn pack(gen: u32, count: u64) -> u64 {
    (u64::from(gen) << GEN_SHIFT) | (count & COUNT_MASK)
}

fn unpack(x: u64) -> (u32, u64) {
    ((x >> GEN_SHIFT) as u32, x & COUNT_MASK)
}

/// What to do when a frame is not there in time.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Deadline {
    /// Play silence and count an underrun. For live audio.
    Realtime,
    /// Wait for the streamer (spin, then yield). For offline bounces and
    /// tests: output is then identical to a fully resident render.
    Offline,
}

/// Where a streamed sample's audio lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SampleFile {
    pub path: PathBuf,
    pub info: WavInfo,
}

/// One voice's ring and its request, shared by the voice (audio thread)
/// and the streamer.
pub struct Slot {
    gen: AtomicU32,
    sample: AtomicU32,
    from: AtomicU64,
    to: AtomicU64,
    /// (gen, frames written of the current run), by the streamer.
    written: AtomicU64,
    /// (gen, lowest frame of the run the voice may still read), by the voice.
    consumed: AtomicU64,
    /// `RING` frames × `channels`, interleaved.
    ring: UnsafeCell<Box<[f32]>>,
    /// The streamer's own progress (only the streamer touches it).
    side: UnsafeCell<Side>,
}

#[derive(Default)]
struct Side {
    gen: u32,
    next: u64,
    count: u64,
}

// SAFETY: the ring's cells are written by the streamer only where the
// voice cannot be reading (`[count, consumed + RING)`, the published
// counts ordering both sides) and read by the voice only below the
// published `written`; `side` is the streamer's alone. See the module
// docs and tests/stream.rs's loom model.
unsafe impl Sync for Slot {}
// SAFETY: as above; the slot owns its buffers.
unsafe impl Send for Slot {}

impl Slot {
    fn new(channels: usize) -> Self {
        Self {
            gen: AtomicU32::new(0),
            sample: AtomicU32::new(0),
            from: AtomicU64::new(0),
            to: AtomicU64::new(0),
            written: AtomicU64::new(0),
            consumed: AtomicU64::new(0),
            ring: UnsafeCell::new(vec![0.0; RING * channels].into_boxed_slice()),
            side: UnsafeCell::new(Side::default()),
        }
    }
}

/// The streaming slots of one pool, and the instrument's files.
pub struct Bank {
    files: Box<[Option<SampleFile>]>,
    channels: usize,
    slots: Box<[Slot]>,
    underruns: AtomicU64,
    deadline: AtomicBool,
    nocache: bool,
}

impl Bank {
    /// `voices` slots over `files` (one per sample; `None` = resident).
    /// Registers with the process's streamer. Allocates.
    pub fn new(files: Box<[Option<SampleFile>]>, voices: usize, channels: usize) -> Arc<Self> {
        let bank = Arc::new(Self {
            files,
            channels,
            slots: (0..voices).map(|_| Slot::new(channels)).collect(),
            underruns: AtomicU64::new(0),
            deadline: AtomicBool::new(false),
            nocache: std::env::var_os("SAMPLECORE_NOCACHE").is_some(),
        });
        streamer().register(Arc::downgrade(&bank));
        bank
    }

    /// Frames played as silence because the disk was late.
    pub fn underruns(&self) -> u64 {
        self.underruns.load(Ordering::Relaxed)
    }

    pub fn set_deadline(&self, d: Deadline) {
        self.deadline.store(d == Deadline::Offline, Ordering::Relaxed);
    }

    fn offline(&self) -> bool {
        self.deadline.load(Ordering::Relaxed)
    }

    /// Ask slot `i` for `sample`'s frames `[from, to)`. Realtime.
    pub fn request(&self, i: usize, sample: u32, from: u64, to: u64) -> u32 {
        let s = &self.slots[i];
        s.sample.store(sample, Ordering::Relaxed);
        s.from.store(from, Ordering::Relaxed);
        s.to.store(to, Ordering::Relaxed);
        let gen = s.gen.load(Ordering::Relaxed).wrapping_add(1) & ((1 << (64 - GEN_SHIFT)) - 1) as u32;
        s.consumed.store(pack(gen, 0), Ordering::Relaxed);
        s.gen.store(gen, Ordering::Release);
        gen
    }

    /// Let slot `i`'s current run go on to `to` (its frames so far stay
    /// good). Realtime.
    pub fn extend(&self, i: usize, to: u64) {
        self.slots[i].to.store(to, Ordering::Release);
    }

    /// What slot `i` holds now for `gen`: frames of the run published.
    #[inline]
    pub fn available(&self, i: usize, gen: u32) -> u64 {
        let (g, n) = unpack(self.slots[i].written.load(Ordering::Acquire));
        if g == gen {
            n
        } else {
            0
        }
    }

    /// The voice no longer needs frames of its run below `k`.
    #[inline]
    pub fn consume(&self, i: usize, gen: u32, k: u64) {
        self.slots[i].consumed.store(pack(gen, k), Ordering::Release);
    }

    /// Frame `k` of slot `i`'s run, channel `c`, if published (`avail`
    /// is what [`available`](Self::available) returned). In
    /// [`Deadline::Offline`] waits for it.
    #[inline]
    pub fn frame(&self, i: usize, gen: u32, k: u64, c: usize, avail: &mut u64) -> Option<f32> {
        if k >= *avail {
            *avail = self.available(i, gen);
            if k >= *avail && self.offline() {
                let mut spins = 0u32;
                while k >= *avail {
                    spins += 1;
                    if spins > 64 {
                        std::thread::yield_now();
                    }
                    *avail = self.available(i, gen);
                }
            }
            if k >= *avail {
                return None;
            }
        }
        let ring = self.slots[i].ring.get();
        let at = (k as usize % RING) * self.channels + c;
        // SAFETY: `k < written`, so the streamer published this cell
        // (Acquire above) and will not write it again while `consumed`
        // (published by this voice) is at or below `k`.
        Some(unsafe { (*ring).as_ptr().add(at).read() })
    }

    /// Frames `k..k + n` of slot `i`'s run in one piece of the ring
    /// (interleaved, the bank's channels), if they are published and do
    /// not wrap. In [`Deadline::Offline`] waits for them.
    #[inline]
    pub fn window(&self, i: usize, gen: u32, k: u64, n: usize, avail: &mut u64) -> Option<&[f32]> {
        let at = k as usize % RING;
        if at + n > RING {
            return None;
        }
        let last = k + n as u64 - 1;
        // Publishes (and in Offline, waits for) everything up to `last`.
        self.frame(i, gen, last, 0, avail)?;
        let ring = self.slots[i].ring.get();
        // SAFETY: every frame of the window is below `written` (checked
        // just above), so the streamer will not write these cells while
        // `consumed` (this voice's) is at or below `k`.
        Some(unsafe { core::slice::from_raw_parts((*ring).as_ptr().add(at * self.channels), n * self.channels) })
    }

    /// The channels each frame of a ring holds.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Count `n` frames played as silence.
    #[inline]
    pub fn underrun(&self, n: u64) {
        self.underruns.fetch_add(n, Ordering::Relaxed);
    }

    /// One streamer pass over this bank's slots: refill what has room.
    fn service(&self, files: &mut FileCache, scratch: &mut Vec<u8>) {
        for s in self.slots.iter() {
            let gen = s.gen.load(Ordering::Acquire);
            // SAFETY: only the streamer thread touches `side`.
            let side = unsafe { &mut *s.side.get() };
            if gen != side.gen {
                side.gen = gen;
                side.next = s.from.load(Ordering::Relaxed);
                side.count = 0;
                s.written.store(pack(gen, 0), Ordering::Release);
            }
            let to = s.to.load(Ordering::Acquire);
            let Some(Some(file)) = self.files.get(s.sample.load(Ordering::Relaxed) as usize) else { continue };
            while side.next < to {
                let (cg, consumed) = unpack(s.consumed.load(Ordering::Acquire));
                let consumed = if cg == gen { consumed } else { 0 };
                let room = (consumed + RING as u64).saturating_sub(side.count);
                let n = room.min(CHUNK as u64).min(to - side.next);
                if n < (CHUNK as u64).min(to - side.next) {
                    break;
                }
                if s.gen.load(Ordering::Acquire) != gen {
                    break;
                }
                let ch = usize::from(file.info.channels);
                let bytes = n as usize * ch * usize::from(file.info.width);
                scratch.resize(bytes, 0);
                let offset = file.info.data_offset + side.next * (ch * usize::from(file.info.width)) as u64;
                if files.read(&file.path, offset, &mut scratch[..bytes], self.nocache).is_err() {
                    break;
                }
                let ring = s.ring.get();
                let mut tmp = [0.0f32; 2];
                for f in 0..n as usize {
                    wav::convert(&file.info, &scratch[f * ch * usize::from(file.info.width)..(f + 1) * ch * usize::from(file.info.width)], &mut tmp[..ch]);
                    let at = ((side.count + f as u64) as usize % RING) * self.channels;
                    for c in 0..self.channels {
                        // SAFETY: frames in [count, consumed + RING) are
                        // not readable by the voice until `written`
                        // covers them.
                        unsafe { (*ring).as_mut_ptr().add(at + c).write(tmp[c.min(ch - 1)]) };
                    }
                }
                side.next += n;
                side.count += n;
                s.written.store(pack(gen, side.count), Ordering::Release);
            }
        }
    }
}

/// Open files, least recently used first out (a library has more
/// samples than a process may have files open).
struct FileCache {
    open: Vec<(PathBuf, std::fs::File)>,
}

const OPEN_FILES: usize = 128;

impl FileCache {
    fn read(&mut self, path: &PathBuf, offset: u64, buf: &mut [u8], nocache: bool) -> std::io::Result<()> {
        let i = match self.open.iter().position(|(p, _)| p == path) {
            Some(i) => i,
            None => {
                let f = std::fs::File::open(path)?;
                #[cfg(target_os = "macos")]
                if nocache {
                    use std::os::fd::AsRawFd;
                    // SAFETY: F_NOCACHE on a file we own; no memory involved.
                    unsafe { libc::fcntl(f.as_raw_fd(), libc::F_NOCACHE, 1) };
                }
                #[cfg(not(target_os = "macos"))]
                let _ = nocache;
                if self.open.len() >= OPEN_FILES {
                    self.open.remove(0);
                }
                self.open.push((path.clone(), f));
                self.open.len() - 1
            }
        };
        let entry = self.open.remove(i);
        let r = read_at(&entry.1, offset, buf);
        self.open.push(entry);
        r
    }
}

#[cfg(unix)]
fn read_at(f: &std::fs::File, offset: u64, buf: &mut [u8]) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    f.read_exact_at(buf, offset)
}

#[cfg(windows)]
fn read_at(f: &std::fs::File, mut offset: u64, mut buf: &mut [u8]) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        let n = f.seek_read(buf, offset)?;
        if n == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        buf = &mut buf[n..];
        offset += n as u64;
    }
    Ok(())
}

/// The process's streamer: one thread for every bank.
pub struct Streamer {
    banks: Mutex<Vec<Weak<Bank>>>,
}

impl Streamer {
    fn register(&self, bank: Weak<Bank>) {
        self.banks.lock().unwrap_or_else(|e| e.into_inner()).push(bank);
    }

    fn run(&self) {
        let mut files = FileCache { open: Vec::new() };
        let mut scratch = Vec::new();
        let mut live: Vec<Arc<Bank>> = Vec::new();
        loop {
            {
                let mut banks = self.banks.lock().unwrap_or_else(|e| e.into_inner());
                banks.retain(|w| w.strong_count() > 0);
                live.extend(banks.iter().filter_map(Weak::upgrade));
            }
            for b in &live {
                b.service(&mut files, &mut scratch);
            }
            live.clear();
            std::thread::sleep(PERIOD);
        }
    }
}

/// The streamer, started on first use.
pub fn streamer() -> &'static Streamer {
    static STREAMER: OnceLock<&'static Streamer> = OnceLock::new();
    STREAMER.get_or_init(|| {
        let s: &'static Streamer = Box::leak(Box::new(Streamer { banks: Mutex::new(Vec::new()) }));
        std::thread::Builder::new().name("samplecore-streamer".into()).spawn(move || s.run()).expect("spawn the streamer thread");
        s
    })
}

/// Bytes of rings for `voices` slots of `channels`.
pub fn ring_bytes(voices: usize, channels: usize) -> usize {
    voices * RING * channels * 4
}

/// The file each of `inst`'s samples streams from (`None` = resident).
pub fn files_of(inst: &crate::Instrument) -> Box<[Option<SampleFile>]> {
    inst.samples.iter().map(|s| s.file.clone()).collect()
}

/// Open a WAV for streaming: its head resident (all of it when short),
/// the rest left on disk.
pub fn open(path: &std::path::Path) -> Result<crate::sfz::LoadedSample, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let info = wav::scan(&mut f).map_err(|e| e.to_string())?;
    if info.channels > 2 {
        return Err(format!("{} channels (mono or stereo only)", info.channels));
    }
    let file = SampleFile { path: path.to_path_buf(), info };
    let frames = info.frames as usize;
    // A short sample is resident whole: streaming it would cost a ring
    // for less than its head.
    let head = if frames <= 2 * PRELOAD { frames } else { PRELOAD };
    let data = crate::sample::read_frames(&file, 0, head as u64)?;
    let sample = if head < frames {
        crate::Sample::streamed(file, data)
    } else if info.channels == 2 {
        crate::Sample::stereo(info.rate as f32, data)
    } else {
        crate::Sample::mono(info.rate as f32, data)
    };
    Ok(crate::sfz::LoadedSample { sample, smpl_loop: info.smpl_loop })
}

/// Load SFZ `text` (as if at `file`) with its samples streamed.
pub fn load_sfz(text: &str, file: &std::path::Path) -> Result<crate::sfz::Loaded, Vec<crate::sfz::SfzError>> {
    crate::sfz::load(text, file, &mut |p| std::fs::read_to_string(p).map_err(|e| e.to_string()), &mut open)
}

/// Load the SFZ file at `path` with its samples streamed.
pub fn load_sfz_file(path: &std::path::Path) -> Result<crate::sfz::Loaded, Vec<crate::sfz::SfzError>> {
    let text = std::fs::read_to_string(path).map_err(|e| vec![crate::sfz::SfzError::at(path, 0, "", e.to_string())])?;
    load_sfz(&text, path)
}
