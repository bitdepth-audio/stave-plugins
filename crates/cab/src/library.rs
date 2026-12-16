//! What the engine, the loader thread and the face share about the cab
//! (it rides in the parameter struct, so the face can reach it): the
//! exchange that carries built convolvers to the audio thread, the
//! user's response, the file the face asked for, and what the face shows.
//!
//! The audio thread touches only the exchange and the atomics; the
//! mutexes are the loader's, the face's and the host's state calls'.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::Thread;

use exchange::Exchange;
use stave::dsp::primitives::spectral::Head;
use stave::dsp::{Convolver, Stage};

use super::cabinet::{Cabinet, FACTORY};
use super::impulse::{self, HeadSpectrum, Impulse};

/// The convolver's first partition (run in direct form: zero latency).
const BLOCK: usize = 64;
/// Its largest partition: bounds the costliest block.
const LARGEST: usize = 4_096;

/// The `ir` step that plays the user's file.
pub const USER: u32 = FACTORY as u32;

/// The user's response built for the audio thread: the convolver, the
/// rate it was built at and the user response's serial. The audio thread
/// sends the shell back carrying a convolver it no longer needs, for the
/// loader to drop.
pub struct Payload {
    pub conv: Option<Box<Convolver>>,
    pub rate: f32,
    pub serial: u64,
}

/// The `ir` step past the factory cabinets and USER: the unit impulse
/// that plays while USER has no file (the head as it is).
pub const UNIT: usize = FACTORY + 1;

/// What the face shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// The response that sounds (a cabinet's name, the user's file's, or
    /// "NO FILE").
    pub name: String,
    /// Why the last file chosen did not load.
    pub error: Option<String>,
    /// The user's file was longer than the cab keeps.
    pub cut: bool,
    /// The level-matched response, dB, at `impulse::curve_frequency`.
    pub curve: Vec<f32>,
    /// The user's file, when one is loaded (shown on the USER slot).
    pub user: Option<String>,
}

/// What a built convolver plays: the step, the user response's serial
/// and the rate. The loader builds again when the wanted one differs.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Built {
    pub step: u32,
    pub user: u64,
    pub rate: f32,
}

/// The user's response, and where it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct UserIr {
    pub impulse: Impulse,
    pub path: Option<PathBuf>,
}

pub struct CabLibrary {
    /// The head's factory cabinets, in selector order.
    cabinets: &'static [Cabinet; FACTORY],
    /// What the head feeds the cab, for the loudness matching.
    head: &'static HeadSpectrum,
    pub exchange: Exchange<Payload>,
    /// The rate the engine is prepared at (f32 bits; 0 before prepare).
    rate: AtomicU32,
    /// The audio thread lost a swap (a reset mid-crossfade): build again.
    rebuild: AtomicBool,
    pub(super) stop: AtomicBool,
    /// Counts user responses, so a new one is built even under one name.
    user_serial: AtomicU64,
    /// A user response is loaded (the audio thread's view of `user`).
    user_present: AtomicBool,
    /// A chosen file is being read.
    user_pending: AtomicBool,
    user: Mutex<Option<Arc<UserIr>>>,
    /// A file the face chose, for the loader to read.
    chosen: Mutex<Option<PathBuf>>,
    built: Mutex<Option<Built>>,
    status: Mutex<Status>,
    loader: Mutex<Option<Thread>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl CabLibrary {
    /// A library over the head's `cabinets`, loudness-matched for what
    /// the head feeds them (`head`).
    pub fn new(cabinets: &'static [Cabinet; FACTORY], head: &'static HeadSpectrum) -> Self {
        Self {
            cabinets,
            head,
            exchange: Exchange::default(),
            rate: AtomicU32::new(0),
            rebuild: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            user_serial: AtomicU64::new(0),
            user_present: AtomicBool::new(false),
            user_pending: AtomicBool::new(false),
            user: Mutex::new(None),
            chosen: Mutex::new(None),
            built: Mutex::new(None),
            status: Mutex::new(Status::default()),
            loader: Mutex::new(None),
        }
    }

    /// The head's factory cabinets.
    pub fn cabinets(&self) -> &'static [Cabinet; FACTORY] {
        self.cabinets
    }

    pub fn rate(&self) -> f32 {
        f32::from_bits(self.rate.load(Ordering::Acquire))
    }

    pub fn set_rate(&self, rate: f32) {
        self.rate.store(rate.to_bits(), Ordering::Release);
    }

    /// Audio thread: a swap was lost; the loader offers the response again.
    pub fn request_rebuild(&self) {
        self.rebuild.store(true, Ordering::Release);
    }

    pub(super) fn take_rebuild(&self) -> bool {
        self.rebuild.swap(false, Ordering::AcqRel)
    }

    /// The face chose `path`: the loader reads it (and the selector moves
    /// to USER, by the request's own parameter edit).
    pub fn choose(&self, path: PathBuf) {
        self.user_pending.store(true, Ordering::Release);
        *lock(&self.chosen) = Some(path);
        self.wake();
    }

    pub(super) fn take_chosen(&self) -> Option<PathBuf> {
        lock(&self.chosen).take()
    }

    pub(super) fn end_pending(&self) {
        self.user_pending.store(false, Ordering::Release);
    }

    /// Audio thread: whether a user response is loaded, its serial, and
    /// whether a chosen file is still being read.
    pub fn user_state(&self) -> (bool, u64, bool) {
        (
            self.user_present.load(Ordering::Acquire),
            self.user_serial.load(Ordering::Acquire),
            self.user_pending.load(Ordering::Acquire),
        )
    }

    /// Make `user` the user response (a file read, a session restored).
    pub fn set_user(&self, user: Option<UserIr>) {
        let name = user.as_ref().map(|u| u.impulse.name.clone());
        let present = user.is_some();
        *lock(&self.user) = user.map(Arc::new);
        self.user_serial.fetch_add(1, Ordering::AcqRel);
        self.user_present.store(present, Ordering::Release);
        let mut status = lock(&self.status);
        status.user = name;
        status.error = None;
        drop(status);
        self.wake();
    }

    pub fn user(&self) -> Option<Arc<UserIr>> {
        lock(&self.user).clone()
    }

    pub fn set_error(&self, error: String) {
        lock(&self.status).error = Some(error);
    }

    /// A copy of what the face shows (not for the audio thread).
    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    /// What step `step` at `rate` would build now.
    pub fn wanted(&self, step: u32, rate: f32) -> Built {
        Built { step, user: self.user_serial.load(Ordering::Acquire), rate }
    }

    pub fn built(&self) -> Option<Built> {
        *lock(&self.built)
    }

    /// The response the selector's `step` names now: a cabinet, the
    /// user's (when loaded), or the unit impulse.
    pub fn impulse_for(&self, step: usize) -> Impulse {
        match (self.cabinets.get(step), step == USER as usize) {
            (Some(cabinet), _) => cabinet.impulse(),
            (None, true) => match self.user() {
                Some(user) => user.impulse.clone(),
                None => Impulse::unit(),
            },
            (None, false) => Impulse::unit(),
        }
    }

    /// `impulse`, loudness-matched, as a convolver prepared at `rate`
    /// (allocates: the loader's, or `prepare`'s).
    pub fn convolver(&self, impulse: &Impulse, rate: f32) -> Box<Convolver> {
        let gain = impulse.loudness_gain(self.head);
        let mut conv = Convolver::non_uniform(&impulse.response(gain), BLOCK, LARGEST, Head::Direct);
        conv.prepare(rate);
        Box::new(conv)
    }

    /// Show `want` on the face (its name and level-matched curve) and
    /// record it as built.
    pub fn show(&self, want: Built) {
        let impulse = self.impulse_for(want.step as usize);
        let curve = impulse.curve(impulse.loudness_gain(self.head));
        {
            let mut status = lock(&self.status);
            status.name = impulse.name.clone();
            status.cut = impulse.cut;
            status.curve = curve;
        }
        *lock(&self.built) = Some(want);
    }

    pub fn set_loader(&self, thread: Option<Thread>) {
        *lock(&self.loader) = thread;
    }

    /// Wake the loader (not from the audio thread: it locks).
    pub fn wake(&self) {
        if let Some(t) = lock(&self.loader).as_ref() {
            t.unpark();
        }
    }

    // ------------------------------------------------------------ state

    /// The session's extra state: the user's response itself, so a
    /// session reopens with it wherever the file has gone:
    ///
    /// ```text
    /// anvil-cab 1
    /// name=<shown name>
    /// path=<where it was read from, or empty>
    /// rate=<Hz>
    /// frames=<n>
    /// <blank line, then n little-endian f32 samples>
    /// ```
    ///
    /// Only the first line when there is no user response.
    pub fn encode_state(&self) -> Vec<u8> {
        let mut out = b"anvil-cab 1\n".to_vec();
        if let Some(user) = self.user() {
            let path = user.path.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            let ir = &user.impulse;
            let head = format!(
                "name={}\npath={}\nrate={}\nframes={}\n\n",
                ir.name.replace('\n', " "),
                path.replace('\n', " "),
                ir.rate,
                ir.samples.len()
            );
            out.extend_from_slice(head.as_bytes());
            for s in &ir.samples {
                out.extend_from_slice(&s.to_le_bytes());
            }
        }
        out
    }

    /// The user response a session saved: `Ok(None)` for a session
    /// without one (or from before the cab), `Err` for a damaged one.
    pub fn decode_state(bytes: &[u8]) -> Result<Option<UserIr>, String> {
        let Some(rest) = bytes.strip_prefix(b"anvil-cab 1\n") else {
            return Ok(None);
        };
        if rest.is_empty() {
            return Ok(None);
        }
        let split = rest.windows(2).position(|w| w == b"\n\n").ok_or("cab state: no header end")?;
        let head = std::str::from_utf8(&rest[..split]).map_err(|_| "cab state: header is not text")?;
        let samples = &rest[split + 2..];
        let field = |key: &str| head.lines().find_map(|l| l.strip_prefix(key)).map(str::to_string);
        let name = field("name=").unwrap_or_else(|| "IR".into());
        let path = field("path=").filter(|p| !p.is_empty()).map(PathBuf::from);
        let rate: f32 = field("rate=").and_then(|r| r.parse().ok()).ok_or("cab state: no rate")?;
        let frames: usize = field("frames=").and_then(|n| n.parse().ok()).ok_or("cab state: no length")?;
        if samples.len() != frames * 4 {
            return Err(format!("cab state: {} bytes for {frames} frames", samples.len()));
        }
        let samples = samples.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let impulse = Impulse::conditioned(&name, samples, rate)?;
        Ok(Some(UserIr { impulse, path }))
    }
}

/// Read `path` as the user response (the loader's half of a choice).
pub(super) fn read_user(path: PathBuf) -> Result<UserIr, String> {
    let impulse = impulse::read(&path)?;
    Ok(UserIr { impulse, path: Some(path) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three cabinets of short test responses.
    fn lib() -> CabLibrary {
        fn wav(h: &[f32]) -> &'static [u8] {
            let mut file = Vec::new();
            stave_wav::write(&mut file, 48_000, stave_wav::Sample::F32, &[h.to_vec()]).unwrap();
            Box::leak(file.into_boxed_slice())
        }
        let cabinets = Box::leak(Box::new([
            Cabinet::new("ONE", wav(&[1.0, 0.5])),
            Cabinet::new("TWO", wav(&[0.8, -0.2, 0.1])),
            Cabinet::new("THREE", wav(&[0.5, 0.5])),
        ]));
        CabLibrary::new(cabinets, &impulse::PINK)
    }

    #[test]
    fn the_user_response_round_trips_through_the_session_bit_for_bit() {
        let lib = lib();
        assert_eq!(lib.encode_state(), b"anvil-cab 1\n");
        assert_eq!(CabLibrary::decode_state(&lib.encode_state()), Ok(None));
        let impulse = Impulse::conditioned("My Cab 57", vec![0.9, -0.3, 0.125, 1e-3], 44_100.0).unwrap();
        lib.set_user(Some(UserIr { impulse: impulse.clone(), path: Some("/a b/My Cab 57.wav".into()) }));
        let back = CabLibrary::decode_state(&lib.encode_state()).unwrap().unwrap();
        assert_eq!(back.impulse, impulse);
        assert_eq!(back.path, Some(PathBuf::from("/a b/My Cab 57.wav")));
    }

    #[test]
    fn old_and_damaged_states_load_nothing_or_say_why() {
        assert_eq!(CabLibrary::decode_state(b""), Ok(None), "a session from before the cab");
        assert_eq!(CabLibrary::decode_state(b"replica-state 1\n"), Ok(None));
        assert!(CabLibrary::decode_state(b"anvil-cab 1\nname=x\nrate=48000\nframes=2\n\n\0\0\0\0").is_err());
    }

    #[test]
    fn a_new_user_response_is_wanted_even_under_the_same_step() {
        let lib = lib();
        let before = lib.wanted(USER, 48_000.0);
        let impulse = Impulse::conditioned("x", vec![1.0, 0.5], 48_000.0).unwrap();
        lib.set_user(Some(UserIr { impulse, path: None }));
        assert_ne!(lib.wanted(USER, 48_000.0), before);
        assert!(lib.user_state().0);
        let conv = lib.convolver(&lib.impulse_for(USER as usize), 48_000.0);
        assert_eq!(conv.latency(), 0);
        lib.show(lib.wanted(USER, 48_000.0));
        assert_eq!(lib.status().name, "x");
        assert_eq!(lib.status().user.as_deref(), Some("x"));
        lib.show(lib.wanted(0, 48_000.0));
        assert_eq!(lib.status().name, "ONE");
        lib.set_user(None);
        assert_eq!(lib.impulse_for(USER as usize).name, "NO FILE");
    }
}
