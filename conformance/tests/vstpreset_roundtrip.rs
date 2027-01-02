//! Every plugin's factory presets as `.vstpreset` files, round-tripped:
//! each program exported through the VST3 build's own `getState`
//! (`stave presets export`, as the installers ship them), then loaded
//! into a fresh VST3 instance and into a fresh CLAP instance through the
//! plugin's `clap.preset-load`. Both must hold the exported state bytes
//! and sound bit-identical to an instance with that program selected;
//! a plugin declared non-deterministic (`name = crate, budget;`) gets the
//! harness's −90 dBFS budget instead. None is today.

use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use stave_host::clap::{ClapInstance, EntryDescriptor};
use stave_host::config::{HostConfig, SampleRate};
use stave_host::drive::Driver;
use stave_host::instance::Instance;
use stave_host::note::NoteSchedule;
use stave_host::plugin::{EntryPoints, LoadedPlugin};
use stave_host::preset::export_programs;
use stave_measure::signal::Sine;

const RATE: f64 = 48_000.0;
const BLOCK: usize = 256;
const FRAMES: u64 = 4096;
/// The harness's budget for a plugin that declares non-determinism.
const BUDGET_DB: f64 = -90.0;

fn config() -> HostConfig {
    HostConfig {
        sample_rate: SampleRate::new(RATE).unwrap(),
        max_block: NonZeroUsize::new(BLOCK).unwrap(),
        ..HostConfig::default()
    }
}

/// The same input into `inst`: a sine for an effect, a held chord for an
/// instrument (each ignores the other).
fn output(inst: &mut dyn Instance) -> Vec<Vec<f32>> {
    let signal = Sine {
        frequency_hz: 997.0,
        amplitude: 0.25,
        sample_rate: RATE,
    };
    let notes = NoteSchedule::held(&[60, 64, 67], 0.8);
    let capture = Driver::with_block(inst, BLOCK).capture(FRAMES, &signal, &notes);
    capture.slices().into_iter().map(<[f32]>::to_vec).collect()
}

/// The loudest difference between two outputs, in dBFS.
fn difference_db(a: &[Vec<f32>], b: &[Vec<f32>]) -> f64 {
    let peak = a
        .iter()
        .flatten()
        .zip(b.iter().flatten())
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f32, f32::max);
    20.0 * f64::from(peak).log10()
}

fn same_sound(
    plugin: &str,
    preset: &Path,
    via: &str,
    want: &[Vec<f32>],
    got: &[Vec<f32>],
    exact: bool,
) {
    if exact {
        assert!(
            want == got,
            "{plugin}: {} through {via} sounds different ({:.1} dBFS)",
            preset.display(),
            difference_db(want, got)
        );
    } else {
        let db = difference_db(want, got);
        assert!(
            db <= BUDGET_DB,
            "{plugin}: {} through {via} is {db:.1} dBFS off",
            preset.display()
        );
    }
}

/// `plugin`'s presets through its VST3 entry points and CLAP entry;
/// `name` is the one its `Info` declares, checked so a test can only
/// pass on the plugin it names, and `declared` how many factory presets
/// it declares.
fn round_trip(
    plugin: &str,
    name: &str,
    declared: usize,
    vst3: fn() -> EntryPoints,
    clap: &'static EntryDescriptor,
    exact: bool,
) {
    let dir = std::env::temp_dir().join(format!(
        "vstpreset-roundtrip-{}-{plugin}",
        std::process::id()
    ));
    let mut source = LoadedPlugin::from_entry_points(vst3(), config()).unwrap();
    assert_eq!(
        source.info().class.name,
        name,
        "{plugin}: the VST3 entry is another plugin's"
    );
    let vendor = source.info().class.vendor.clone();
    let program = source.params().into_iter().find(|p| p.program);
    let files: Vec<PathBuf> = export_programs(&mut source, &dir, &vendor, name).unwrap();
    assert_eq!(
        files.len(),
        declared,
        "{plugin}: one file per factory preset"
    );
    assert!(
        files
            .iter()
            .all(|f| f.starts_with(dir.join(&vendor).join(name))),
        "{plugin}: presets go in <vendor>/<plugin>/, where hosts and CLAP discovery look"
    );

    for (index, file) in files.iter().enumerate() {
        let program = program.as_ref().unwrap();
        let preset = stave_preset_bytes(file);

        let mut selected = LoadedPlugin::from_entry_points(vst3(), config()).unwrap();
        selected.set_param(&program.name, index as f64).unwrap();
        let want = output(&mut selected);

        let mut fresh = LoadedPlugin::from_entry_points(vst3(), config()).unwrap();
        fresh
            .load_preset(file)
            .unwrap_or_else(|e| panic!("{plugin}: VST3 load of {}: {e}", file.display()));
        assert_eq!(
            fresh.save_state().unwrap(),
            preset,
            "{plugin}: {} VST3 state",
            file.display()
        );
        same_sound(plugin, file, "VST3", &want, &output(&mut fresh), exact);

        let mut clap_inst = ClapInstance::from_entry(clap, config()).unwrap();
        assert_eq!(
            clap_inst.info().name,
            name,
            "{plugin}: the CLAP entry is another plugin's"
        );
        clap_inst
            .load_preset(file)
            .unwrap_or_else(|e| panic!("{plugin}: CLAP preset-load of {}: {e}", file.display()));
        assert_eq!(
            clap_inst.save_state().unwrap(),
            preset,
            "{plugin}: {} CLAP state",
            file.display()
        );
        same_sound(
            plugin,
            file,
            "CLAP preset-load",
            &want,
            &output(&mut clap_inst),
            exact,
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The `Comp` chunk a file carries: the state the VST3 build exported.
fn stave_preset_bytes(file: &Path) -> Vec<u8> {
    let bytes = std::fs::read(file).unwrap();
    let preset = stave_preset::VstPreset::parse(&bytes).unwrap();
    preset.component().expect("a Comp chunk").to_vec()
}

/// One plugin's VST3 entry points and CLAP entry, made from its type:
/// every plugin crate linked into this test defines the same
/// `#[no_mangle]` entry symbols, so `entry_points!` would reach
/// whichever one the linker kept for all of them.
macro_rules! round_trips {
    ($($name:ident = $plugin:ty $(, $budget:ident)?;)*) => {$(
        #[test]
        fn $name() {
            use std::ffi::c_void;
            use stave::__export::{clap, vst3, Shell};
            type P = Shell<$plugin>;
            extern "C" fn enter(_: *mut c_void) -> bool {
                true
            }
            extern "C" fn exit() -> bool {
                true
            }
            extern "C" fn factory() -> *mut vst3::sys::FUnknown {
                vst3::wrapper::factory::<P>()
            }
            unsafe extern "C" fn telemetry(c: *mut c_void) -> *const vst3::stave_core::Telemetry {
                // SAFETY: the host passes an interface of an instance this factory made.
                unsafe { vst3::wrapper::telemetry_for::<P>(c) }
            }
            fn entry() -> EntryPoints {
                EntryPoints {
                    bundle_entry: enter,
                    bundle_exit: exit,
                    get_factory: factory,
                    telemetry_for: Some(telemetry),
                }
            }
            static CLAP: clap::sys::ClapPluginEntry = clap::wrapper::entry::<P>();
            // SAFETY: a `ClapPluginEntry` is a `clap_plugin_entry`.
            let clap = unsafe { &*(std::ptr::addr_of!(CLAP) as *const EntryDescriptor) };
            let exact = <[&str]>::is_empty(&[$(stringify!($budget))?]);
            let name = <$plugin as stave::Plugin>::INFO.name;
            let declared = <$plugin as stave::Plugin>::presets(&Default::default()).len();
            round_trip(stringify!($name), name, declared, entry, clap, exact);
        }
    )*};
}

round_trips! {
    aeolian = stave_aeolian_vst3::Aeolian;
    alnico = stave_alnico_vst3::Alnico;
    anvil = stave_anvil_vst3::Anvil;
    ballast = stave_ballast_vst3::Ballast;
    chime = stave_chime_vst3::Chime;
    contour = stave_contour_vst3::Contour;
    dynamo = stave_dynamo_vst3::Dynamo;
    eddy = stave_eddy_vst3::Eddy;
    engram = stave_engram_vst3::Engram;
    forge = stave_forge_vst3::Forge;
    fracture = stave_fracture_vst3::Fracture;
    halo = stave_halo_vst3::Halo;
    heirloom = stave_heirloom_vst3::Heirloom;
    lodestone = stave_lodestone_vst3::Lodestone;
    lucid = stave_lucid_vst3::Lucid;
    meridian = stave_meridian_vst3::Meridian;
    multiband_comp = stave_multiband_comp_vst3::MultibandComp;
    opal = stave_opal_vst3::Opal;
    replica = stave_replica_vst3::Replica;
    revenant = stave_revenant_vst3::Revenant;
    ribbon = stave_ribbon_vst3::Ribbon;
    saga = stave_saga_vst3::Saga;
    shiver = stave_shiver_vst3::Shiver;
    smear = stave_smear_vst3::Smear;
    splinter = stave_splinter_vst3::Splinter;
    strata = stave_strata_vst3::Strata;
    streak = stave_streak_vst3::Streak;
    timber = stave_timber_vst3::Timber;
    tolex = stave_tolex_vst3::Tolex;
    undertow = stave_undertow_vst3::Undertow;
    vault = stave_vault_vst3::Vault;
    worldline = stave_worldline_vst3::Worldline;
}
