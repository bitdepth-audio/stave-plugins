//! `drumcore` — Bitdepth's unified multi-paradigm drum synthesis engine
//! (`docs/drums/design.md`), combining:
//!
//! 1. **White-Box Modeling (`body/`, `circuit/`)**:
//!    - First-principles physical mechanics: circular drumhead Bessel-zero
//!      modes with strike-position weighting & Kirchhoff–Carrier amplitude-squared
//!      tension pitch glide (`Membrane`), thin-plate modes + von Kármán nonlinear
//!      shimmer cascade (`Cymbal`), unilateral snare-wire-to-head collision &
//!      coil rattle (`Wires`), and Hertzian stick/beater contact force (`Contact`).
//!    - Analogue drum-machine circuits: TPT RC bridged-T damped sine oscillator
//!      with sweep capacitor & trigger diode click (`BridgedT`), 6-Schmitt-trigger
//!      CMOS XOR metallic network (`SixOscMetal`), and 4-pulse sawtooth RC
//!      handclap burst generator (`BurstClap`).
//! 2. **Gray-Box Modeling (`gray`, `mics`)**:
//!    - System-identified Wiener–Hammerstein stage (`GrayStage`: linear
//!      pre-emphasis `H(z)` → asymmetric exact-antiderivative ADAA saturation →
//!      body/air radiation filter `G(z)`), measured velocity-to-gain &
//!      velocity-to-brightness curves, and multi-mic studio bleed & arrival
//!      matrix (`Mics`).
//! 3. **Black-Box Modeling (`learned`, `fitted`)**:
//!    - Real-time zero-allocation `6 -> 12 -> 20` neural transient &
//!      spectral-residual synthesizer (`NeuralResidual`), trained offline via
//!      Maximum Likelihood Estimation (Itakura–Saito + multi-resolution
//!      log-spectral Gaussian NLL) over all local reference drum recordings
//!      with zero copyrighted waveforms embedded.
//!
//! Realtime contract: `DrumKit`, pieces, and mics allocate only in `new`/`prepare`;
//! `strike`, `tick`, `trigger_key`, and setters are allocation-, lock-, and
//! syscall-free. Silent bodies sleep with zeroed states (no denormals).

pub mod body;
pub mod circuit;
pub mod fitted;
pub mod gray;
pub mod groove;
pub mod kit;
pub mod learned;
pub mod mics;
pub mod piece;
pub mod prim;
pub mod tracker;

pub use fitted::{FittedModel, PieceCriteria, WhitePrior, TOTAL_TRAINING_SAMPLES};
pub use gray::{GraySpec, GrayStage, SHELL_FIR_TAPS};
pub use groove::{GroovePlayer, GrooveStyle};
pub use kit::{map_midi_key, DrumKit};
pub use learned::{LearnedSpec, NeuralResidual};
pub use mics::{KitBuses, MicMix, Mics, RoomProfile};
pub use piece::{Piece, PieceId, Voicing};
pub use samplecore::{bipolar, stream, unit, Hit};
pub use tracker::AudioTracker;
