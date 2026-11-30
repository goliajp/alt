//! The configuration and backup types held to recorded bytes and verdicts.

use alt_json_testkit::fixtures::{assert_stored, verify_file};

use crate::change_links::ChannelConfig;
use crate::operator::Config;
use crate::operator::backup::{Manifest, SignedManifest};

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/json");

#[test]
fn recorded_bytes_and_verdicts() {
    verify_file::<Config>(DIR, "operator-Config");
    verify_file::<ChannelConfig>(DIR, "change_links-ChannelConfig");
    verify_file::<Manifest>(DIR, "backup-Manifest");
    verify_file::<SignedManifest>(DIR, "backup-SignedManifest");
}

/// The shipped configuration, in the compact and the indented form that
/// provisioning compares with the file it wrote earlier.
#[test]
fn shipped_configuration_is_written_as_recorded() {
    let config: Config = alt_json::from_str(include_str!("../example-config.json")).unwrap();
    let written = format!(
        "{}\n{}\n",
        alt_json::to_string(&config).unwrap(),
        alt_json::to_string_pretty(&config).unwrap()
    );
    assert_stored(&format!("{DIR}/example-config.txt"), &written);
}

/// The actions of the record of operations and the reasons evidence does not
/// count by, as whoever has words for them reads the list: a word added to
/// either table is one this file is recorded with anew.
#[test]
fn the_words_a_page_has_text_for_are_listed_as_recorded() {
    let listed = |words: &[&'static str]| {
        let mut listed = words.to_vec();
        listed.sort();
        let all = listed.len();
        listed.dedup();
        assert_eq!(listed.len(), all, "a word is in its table twice");
        listed
    };
    let values = alt_json::json!({
        "audit_actions": listed(alt_server_store::AUDIT_ACTIONS),
        "evidence_reasons": listed(alt_task::reason::ALL),
    });
    let written = alt_json::to_string_pretty(&values).unwrap() + "\n";
    assert_stored(
        concat!(env!("CARGO_MANIFEST_DIR"), "/service-values.json"),
        &written,
    );
}
