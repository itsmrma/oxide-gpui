use oxide_core::{DebugOverride, InstallChannel, UpdatePlan};
use semver::Version;

#[test]
fn debug_override_module_is_gated_by_debug_assertions() {
    let source = include_str!("../src/updates.rs");
    let gate = "#[cfg(debug_assertions)]\nmod debug_override";
    assert!(
        source.contains(gate),
        "updates.rs must gate mod debug_override with #[cfg(debug_assertions)]"
    );

    let feed_pos = source
        .find("OXIDE_UPDATE_FEED")
        .expect("OXIDE_UPDATE_FEED must be present in debug_override");
    let release_gate_pos = source
        .find("#[cfg(not(debug_assertions))]")
        .expect("release fallback must be present");
    let gate_pos = source.find(gate).expect("gate must exist");
    assert!(
        feed_pos > gate_pos && feed_pos < release_gate_pos,
        "OXIDE_UPDATE_FEED must only be read inside #[cfg(debug_assertions)] mod debug_override"
    );
}

#[test]
fn release_update_plan_ignores_debug_overrides() {
    let version = Version::new(1, 0, 1);
    let overrides = DebugOverride {
        feed: Some("http://127.0.0.1:9999/latest.json".to_string()),
        channel: Some(InstallChannel::InApp),
    };
    let plan = UpdatePlan::resolve(&version, None, false, &overrides);
    assert_eq!(plan.channel, InstallChannel::Development);
    assert_ne!(plan.feed, "http://127.0.0.1:9999/latest.json");
}
