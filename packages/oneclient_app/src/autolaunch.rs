//! Minecraft OneClick: start the last played instance without asking.
//!
//! This only *chooses* what to launch. The launch itself goes through the same
//! pending-launch path a desktop shortcut uses, so account renewal, update
//! checks and the sign-in flow behave exactly as they do for a manual launch.

use std::path::Path;
use std::time::SystemTime;

use oneclient_core::fetch_terms;

/// Command line switches that start the full launcher instead of the game.
const OPT_OUT_FLAGS: [&str; 2] = ["--no-autolaunch", "--manage"];

/// Whether this process should launch the last played instance on startup.
///
/// Only portable builds do. An explicit `--launch`/`--share` request wins over
/// the automatic choice, and `--no-autolaunch` (or `--manage`) opens the
/// launcher so the player can pick another instance.
#[must_use]
pub fn enabled(explicit_request: bool, args: impl IntoIterator<Item = String>) -> bool {
    cfg!(feature = "portable") && decide(explicit_request, args)
}

fn decide(explicit_request: bool, args: impl IntoIterator<Item = String>) -> bool {
    if explicit_request {
        return false;
    }
    !args.into_iter().any(|arg| {
        OPT_OUT_FLAGS
            .iter()
            .any(|flag| arg.eq_ignore_ascii_case(flag))
    })
}

/// The terms screen must never be skipped: a launch is only queued when
/// ordinary startup would also have gone straight to the home screen.
#[must_use]
pub fn startup_would_reach_home(
    seen_onboarding: bool,
    declined_tos: bool,
    accepted_terms: u32,
    accepted_privacy: u32,
    required_terms: u32,
    required_privacy: u32,
) -> bool {
    if !seen_onboarding {
        return false;
    }
    if declined_tos {
        return true;
    }
    accepted_terms >= required_terms && accepted_privacy >= required_privacy
}

/// The folder name of the instance to launch, or `None` when there is nothing
/// to launch yet (first run, no instance ever played, or terms need review).
pub async fn last_used_folder() -> Option<String> {
    let state = crate::launcher::state().ok()?;

    let settings = state.settings.read().clone();
    // Mirrors the startup screen: an unreachable terms document counts as version 1
    let terms = fetch_terms(&state.services.requester).await.ok();
    let required_terms = terms.as_ref().map_or(1, |doc| doc.version);
    let required_privacy = terms.as_ref().map_or(1, |doc| doc.privacy_version());

    if !startup_would_reach_home(
        settings.seen_onboarding,
        settings.declined_tos,
        settings.accepted_tos_version,
        settings.accepted_privacy_version,
        required_terms,
        required_privacy,
    ) {
        tracing::info!("auto-launch skipped: onboarding or the terms still need attention");
        return None;
    }

    let clusters = match state.clusters.list().await {
        Ok(clusters) => clusters,
        Err(err) => {
            tracing::warn!("auto-launch skipped, could not list instances: {err:#}");
            return None;
        }
    };

    crate::utils::last_played_cluster(&clusters)
        .map(|cluster| cluster.folder_name.clone())
        .or_else(|| last_played_by_log(&clusters))
}

/// An instance adopted from a folder copied off another computer has never been launched
/// *here*, so its last-played time is empty. The newest game log in each instance folder
/// still shows which one was played last.
fn last_played_by_log(clusters: &[oneclient_core::clusters::Cluster]) -> Option<String> {
    let root = oneclient_common::paths::clusters_dir().ok()?;
    newest(clusters.iter().map(|cluster| {
        (
            cluster.folder_name.clone(),
            newest_log_time(&root.join(&cluster.folder_name)),
        )
    }))
}

fn newest_log_time(instance_dir: &Path) -> Option<SystemTime> {
    ["logs/latest.log", "cluster-output.log"]
        .iter()
        .filter_map(|rel| std::fs::metadata(instance_dir.join(rel)).ok())
        .filter_map(|meta| meta.modified().ok())
        .max()
}

fn newest(items: impl IntoIterator<Item = (String, Option<SystemTime>)>) -> Option<String> {
    items
        .into_iter()
        .filter_map(|(name, time)| time.map(|time| (name, time)))
        .max_by_key(|(_, time)| *time)
        .map(|(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn a_plain_start_launches_the_last_instance() {
        assert!(decide(false, args(&[])));
    }

    #[test]
    fn an_explicit_launch_or_share_request_wins() {
        assert!(!decide(true, args(&[])));
    }

    #[test]
    fn the_opt_out_flags_open_the_launcher_instead() {
        assert!(!decide(false, args(&["--no-autolaunch"])));
        assert!(!decide(false, args(&["--manage"])));
        assert!(!decide(false, args(&["--NO-AUTOLAUNCH"])));
        assert!(decide(false, args(&["--verbose"])));
    }

    #[test]
    fn first_run_never_auto_launches() {
        assert!(!startup_would_reach_home(false, false, 5, 5, 1, 1));
    }

    #[test]
    fn current_terms_allow_it() {
        assert!(startup_would_reach_home(true, false, 3, 3, 3, 3));
        assert!(startup_would_reach_home(true, false, 4, 4, 3, 3));
    }

    #[test]
    fn newer_terms_must_be_reviewed_first() {
        assert!(!startup_would_reach_home(true, false, 2, 3, 3, 3));
        assert!(!startup_would_reach_home(true, false, 3, 2, 3, 3));
        assert!(!startup_would_reach_home(true, false, 0, 0, 1, 1));
    }

    #[test]
    fn the_newest_game_log_decides_for_adopted_instances() {
        use std::time::Duration;
        let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let later = base + Duration::from_secs(60);

        let pick = newest([
            ("never played".to_string(), None),
            ("older".to_string(), Some(base)),
            ("newer".to_string(), Some(later)),
        ]);
        assert_eq!(pick.as_deref(), Some("newer"));
    }

    #[test]
    fn instances_without_any_log_are_never_chosen() {
        assert_eq!(newest([("fresh".to_string(), None)]), None);
    }

    #[test]
    fn declined_terms_follow_the_normal_startup_route() {
        assert!(startup_would_reach_home(true, true, 0, 0, 3, 3));
    }
}
