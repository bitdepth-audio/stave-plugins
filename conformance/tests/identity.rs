//! Every plugin's identity, pinned: the CLAP id and the VST3 component
//! and controller class ids hosts key saved sessions on. These are the
//! values the v0.2.2 builds shipped (read back from the built bundles);
//! they never change. A plugin whose identity moved here would load as
//! a missing plugin in every saved session.


/// A VST3 class id as hosts print it: its sixteen bytes in hex.
fn hex(tuid: &[u8]) -> String {
    tuid.iter().map(|b| format!("{b:02X}")).collect()
}

macro_rules! identities {
    ($($name:ident = $plugin:ty, $clap:literal, $component:literal, $controller:literal;)*) => {$(
        #[test]
        fn $name() {
            let id = stave::identity::<$plugin>();
            assert_eq!(id.clap, $clap, "CLAP id");
            assert_eq!(hex(&id.vst3_component), $component, "VST3 component class id");
            assert_eq!(hex(&id.vst3_controller), $controller, "VST3 controller class id");
        }
    )*};
}

identities! {
    alnico = stave_alnico_vst3::Alnico, "audio.bitdepth.alnico.vst3", "63188015006256FD2328F23ADFDC95BF", "42EC9CDF0628F2904AD8878A70737CD8";
    aeolian = stave_aeolian_vst3::Aeolian, "audio.bitdepth.aeolian.vst3", "1109FB578C770B3FDE422D024153C104", "88E6EFD3F14BF1D72EADEF5823F72554";
    anvil = stave_anvil_vst3::Anvil, "audio.bitdepth.anvil.vst3", "5A908C8884EC0CD91727EBCC38EB1EFE", "E2F5272C4B153E7CB777CA1096D452A6";
    ballast = stave_ballast_vst3::Ballast, "audio.bitdepth.ballast.vst3", "E4AA46FECA6C6C9EFC25F8582D1FE085", "A1D15FAD6FDC83B177CB7E61395D5E61";
    chime = stave_chime_vst3::Chime, "audio.bitdepth.chime.vst3", "3E92B7C14A5D4E88B1F0A6D222810001", "3E92B7C14A5D4E88B1F0A6D222810002";
    dynamo = stave_dynamo_vst3::Dynamo, "audio.bitdepth.dynamo.vst3", "8A29C64A4FC494A70755565D7AFF1F4D", "7263AFDAD9CADF8925C02CF87B51E498";
    eddy = stave_eddy_vst3::Eddy, "audio.bitdepth.eddy.vst3", "5A7FEDD96E5E4F889D6D7E1155E90001", "5A7FEDD96E5E4F889D6D7E1155E90002";
    engram = stave_engram_vst3::Engram, "audio.bitdepth.engram.vst3", "9D173A5CD2BFAA66F030659FAA5CF54C", "98623D49E19F9168A90E8C84F7C87EDC";
    forge = stave_forge_vst3::Forge, "audio.bitdepth.forge.vst3", "5A7FE1016E5E4F889D6D7E1155E82001", "5A7FE1016E5E4F889D6D7E1155E82002";
    halo = stave_halo_vst3::Halo, "audio.bitdepth.halo.vst3", "B5D1B29388B54BE7A96D3431D624F842", "49084B2FAD5D41A8BBC0A431B9378EE4";
    heirloom = stave_heirloom_vst3::Heirloom, "audio.bitdepth.heirloom.vst3", "68E5A59A63E215C202E460FC637F31D7", "997883ABFACDA95233F55080D9A58D26";
    multiband_comp = stave_multiband_comp_vst3::MultibandComp, "audio.bitdepth.multibandcomp.vst3", "5A7FCC1C6E5E4F889D6D7E1155E76BE1", "5A7FCC1C6E5E4F889D6D7E1155E76BE2";
    opal = stave_opal_vst3::Opal, "audio.bitdepth.opal.vst3", "6B47D2A991E34C778AF5B0E133920001", "6B47D2A991E34C778AF5B0E133920002";
    revenant = stave_revenant_vst3::Revenant, "audio.bitdepth.revenant.vst3", "6774941E457E446D62BC0705061C8A4A", "CE9351551A4A48A16524FDBEA4DFB0B5";
    ribbon = stave_ribbon_vst3::Ribbon, "audio.bitdepth.ribbon.vst3", "57D986BC6E8207EB51A73C99D1CD583C", "78955EAB3D6B1CFCE191FB7FCF075A71";
    saga = stave_saga_vst3::Saga, "audio.bitdepth.saga.vst3", "C0765B4B46762B108645B824889E2C27", "039D76AD9D871B51582038D9EA200920";
    smear = stave_smear_vst3::Smear, "audio.bitdepth.smear.vst3", "5A7FDD1D6E5E4F889D6D7E1155E76BF1", "5A7FDD1D6E5E4F889D6D7E1155E76BF2";
    tolex = stave_tolex_vst3::Tolex, "audio.bitdepth.tolex.vst3", "EB796B35EDF8C2C4F9C39DCABD83B4C7", "5E690385BCCBE4AB9D21E046541F0AC3";
    undertow = stave_undertow_vst3::Undertow, "audio.bitdepth.undertow.vst3", "3CFFB5E11AFB15B528451D5FACC978B1", "508DB483089E41B26C6290723FB87A64";
    lodestone = stave_lodestone_vst3::Lodestone, "audio.bitdepth.lodestone.vst3", "800B25564D52146AC702FD2B6732C350", "E36212FEFE38838BB8F955CAEA2A5F25";
    meridian = stave_meridian_vst3::Meridian, "audio.bitdepth.meridian.vst3", "2F85AEE642128F7EF22003E792EA5B33", "7047BB4E0FB47F38C69AF8F39A1E8BDB";
    contour = stave_contour_vst3::Contour, "audio.bitdepth.contour.vst3", "0B81CDA5E8ECD7E32689B49F85AA59AC", "4034A37D1456454E002D71247E2A603D";
    lucid = stave_lucid_vst3::Lucid, "audio.bitdepth.lucid.vst3", "D631C9DEA3288A1E56E846344EB500FF", "18D83639215BF7C49742CF1F9BA10995";
    shiver = stave_shiver_vst3::Shiver, "audio.bitdepth.shiver.vst3", "D3C0C8FEB30F6E4587ABFC550C42E3BC", "6AA3AC9AD7D1BFFB1AAC85BC88EE8D99";
    vault = stave_vault_vst3::Vault, "audio.bitdepth.vault.vst3", "B08D3A3D7965C2F26A8988F628E796EC", "937A36190C719553091740BAD89EAFD4";
    replica = stave_replica_vst3::Replica, "audio.bitdepth.replica.vst3", "8D8E8317C6679C794FAE9B0A3FF8CFF5", "BB0499C0BE8715DB33441D809114493F";
    worldline = stave_worldline_vst3::Worldline, "audio.bitdepth.worldline.vst3", "79A62045C16CB12475039BF20F8D933A", "3E75CE5A5F25872333CABB77181FC80F";
    splinter = stave_splinter_vst3::Splinter, "audio.bitdepth.splinter.vst3", "F66D951F5772715657B1F81A724A1F1B", "5FBB4C65A37DCDD775AB3DD7E17AA17E";
    streak = stave_streak_vst3::Streak, "audio.bitdepth.streak.vst3", "0259BC7FB51ED5C2AF6F13929F7B9D8E", "83074502E1FAECB4B8AEADC5422B2206";
    fracture = stave_fracture_vst3::Fracture, "audio.bitdepth.fracture.vst3", "FF8F572708527AB6DCEDD3340FBD8A40", "73B936538690B28C7EC27B12A2186657";
    strata = stave_strata_vst3::Strata, "audio.bitdepth.strata.vst3", "EADC4E27BD88D9D603D00AFA0D2A4804", "E2F96287649D784A4CB3596D4DD931AB";
    timber = stave_timber_vst3::Timber, "audio.bitdepth.timber.vst3", "714B3E208D414C92A6F05E193B82D401", "714B3E208D414C92A6F05E193B82D402";
}
