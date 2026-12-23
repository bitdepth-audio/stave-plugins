//! Every check Vault owes (validation, no allocation, perf, the face's
//! laws, host behaviour), from one line. The hard per-machine CPU
//! ceilings are Vault's own laws: `budget.rs`.

stave_test::plugin_checks!(stave_vault_vst3::Vault, {
    perf: vec![PerfCase { name: "DEFAULT", set: &[] }],
});

#[test]
fn controller_pages_and_macros_name_valid_parameters() {
    use stave::prelude::{AnyParam, Plugin};
    let params = stave_vault_vst3::VaultParams::default();
    let controls = stave_vault_vst3::Vault::controls(&params);
    assert_eq!(controls.pages.len(), 3);
    assert_eq!(controls.macros.len(), 4);
    controls.check(&params).expect("plugin controller declaration");
    assert_eq!(params.mix.meta().role, Some(stave::Role::Mix));
}
