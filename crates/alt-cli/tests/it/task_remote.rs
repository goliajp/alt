#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod adopt;
mod base;
mod browser;
mod calls;
mod changes;
mod delivery;
mod handover;
mod people;
mod served;
mod server;
mod settings;
mod shown;
mod unsafe_history;
use alt_crypto::ed25519::SigningKey;
use alt_json::{Value, json};
use alt_os::process::Command;
use alt_pg::Client;
use alt_remote_protocol::{ActorKind, Attribution, DeploymentMode};
use alt_repository_service::{Grant, RefSelector};
use alt_server::{HttpOptions, StoreFactory};
use alt_server_store::{ByteStore, Credential, InstanceSpec, Store};
use browser::{browser_json, browser_login};
use calls::{connect, git, ok, preview, run, string, value};
use served::{future, limits};
pub(crate) use server::Server;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Output,
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

#[test]
#[ignore = "requires isolated PostgreSQL, loopback HTTP, real Git and disk-backed runner; exercised by closing gate"]
fn two_clients_continue_original_task_revalidate_review_publish_and_export_without_forged_history()
{
    let mut server = Server::new();
    std::fs::create_dir_all(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = crate::scene::Scene::new_in(env!("CARGO_TARGET_TMPDIR"));
    let scratch = crate::scene::Scene::new_in(std::env::var_os("HOME").unwrap());
    let clients = handover::clients(&server, &root);
    let started = handover::start(&server, &clients, &root, &scratch);
    let continued = handover::continue_on_second_client(&server, &clients, &started);
    let integrated = handover::review_and_export(&mut server, &clients, &continued, &root);
    let proposed = delivery::propose_and_approve_in_browser(
        &server,
        &clients,
        &started,
        &continued,
        &integrated,
        &root,
    );
    delivery::approve_and_publish(&server, &clients, &started, &integrated, &proposed);
    delivery::verify_delivery(
        &mut server,
        &clients,
        &started,
        &continued,
        &integrated,
        &proposed,
        &root,
    );
    delivery::recover(&mut server, &started, &integrated, &proposed, &root);
}
