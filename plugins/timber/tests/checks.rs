//! Every check Timber owes (VST3 & CLAP host behaviour, zero allocation under
//! a full note/controller storm, CPU budget compliance, and face layout laws).

stave_test::plugin_checks!(stave_timber_vst3::Timber, {
    perf: vec![
        PerfCase { name: "STUDIO", set: &[] },
        PerfCase { name: "ANALOGUE_808", set: &[("circuit", 1.0), ("room", 0.0)] },
        PerfCase { name: "FULL_HYBRID", set: &[("circuit", 0.5), ("punch", 1.6), ("neural", 1.3), ("room", 0.8), ("bleed", 0.8)] },
    ],
});

#[test]
fn controller_pages_and_macros_name_valid_parameters() {
    use stave::prelude::{AnyParam, Plugin};
    let params = stave_timber_vst3::TimberParams::default();
    let controls = stave_timber_vst3::Timber::controls(&params);
    assert_eq!(controls.pages.len(), 3);
    assert_eq!(controls.macros.len(), 4);
    controls.check(&params).expect("plugin controller declaration");
    assert_eq!(params.output.meta().role, Some(stave::Role::Gain));
}
