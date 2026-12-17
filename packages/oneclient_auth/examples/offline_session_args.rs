//! Prints, as a JSON list, the game arguments the launcher gives an OFFLINE account
//!
//! CI starts a real Minecraft client with exactly these (see tools/ci/offline_multiplayer.py),
//! so a change to the launcher's session arguments is what that test exercises
//!
//! usage: offline_session_args <version.json> <username> <game dir> <assets dir>

use std::path::PathBuf;

use interfrost::api::minecraft::{Argument, VersionType};
use oneclient_auth::{offline_account, offline_uuid};
use oneclient_common::Resolution;
use oneclient_mc::{SessionKind, minecraft_arguments};

fn main() {
    let mut args = std::env::args().skip(1);
    let version_json = PathBuf::from(args.next().expect("version.json"));
    let username = args.next().expect("username");
    let game_dir = PathBuf::from(args.next().expect("game dir"));
    let assets_dir = PathBuf::from(args.next().expect("assets dir"));

    let version: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&version_json).expect("read version.json"))
            .expect("parse version.json");
    let game: Vec<Argument> =
        serde_json::from_value(version["arguments"]["game"].clone()).expect("game arguments");
    let id = version["id"].as_str().expect("id").to_owned();
    let asset_index = version["assetIndex"]["id"].as_str().expect("assetIndex").to_owned();

    // the same way the launcher makes the account it launches with
    let account = offline_account(username.clone());
    assert_eq!(account.id, offline_uuid(&username));

    let args = minecraft_arguments(
        Some(&game),
        None,
        &account.access_token,
        &account.username,
        account.id,
        SessionKind::Offline,
        &id,
        &asset_index,
        &game_dir,
        &assets_dir,
        VersionType::Release,
        Resolution::new(854, 480),
        "amd64",
    )
    .expect("minecraft_arguments");

    println!(
        "{}",
        serde_json::json!({ "uuid": account.id.to_string(), "args": args })
    );
}
