//! `stave-moduleinfo BUNDLE.vst3 VERSION`: load the bundle, read the
//! audio-module class its factory declares, and write the VST3 SDK's
//! `Contents/Resources/moduleinfo.json` (SDK 3.7+). Hosts (Bloom, Cubase,
//! Live) read it to list a plugin by name, vendor and kind without
//! loading the module; without it Bloom cannot tell an instrument from
//! an effect.
use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::json;
use stave_host::config::HostConfig;
use stave_host::plugin::LoadedPlugin;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(bundle), Some(version)) = (args.next().map(PathBuf::from), args.next()) else {
        eprintln!("usage: stave-moduleinfo BUNDLE.vst3 VERSION");
        return ExitCode::from(2);
    };
    let plugin = match LoadedPlugin::open(&bundle, HostConfig::default()) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("stave-moduleinfo: {}: {e}", bundle.display());
            return ExitCode::FAILURE;
        }
    };
    let info = plugin.info();
    let class = &info.class;
    let vendor = info.factory_vendor.clone().unwrap_or_else(|| class.vendor.clone());
    let cid: String = class.cid.iter().map(|b| format!("{b:02X}")).collect();
    // Each once: framework releases before the fix repeat "Instrument|Synth".
    let mut subs: Vec<&str> = Vec::new();
    for s in class.sub_categories.split('|').filter(|s| !s.is_empty()) {
        if !subs.contains(&s) {
            subs.push(s);
        }
    }
    let name = bundle.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let doc = json!({
        "Name": name,
        "Version": version,
        "Factory Info": {
            "Vendor": vendor,
            "URL": "",
            "E-Mail": "",
            "Flags": { "Unicode": true, "Classes Discardable": false, "Component Non Discardable": false },
        },
        "Compatibility": [],
        "Classes": [{
            "CID": cid,
            "Category": class.category,
            "Name": class.name,
            "Vendor": if class.vendor.is_empty() { &vendor } else { &class.vendor },
            "Version": if class.version.is_empty() { &version } else { &class.version },
            "SDKVersion": class.sdk_version,
            "Sub Categories": subs,
            "Class Flags": 0,
            "Cardinality": 2147483647,
            "Snapshots": [],
        }],
    });
    let out = bundle.join("Contents/Resources/moduleinfo.json");
    let text = match serde_json::to_string_pretty(&doc) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("stave-moduleinfo: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = std::fs::create_dir_all(bundle.join("Contents/Resources")).and_then(|()| std::fs::write(&out, text + "\n")) {
        eprintln!("stave-moduleinfo: {}: {e}", out.display());
        return ExitCode::FAILURE;
    }
    drop(plugin);
    ExitCode::SUCCESS
}
