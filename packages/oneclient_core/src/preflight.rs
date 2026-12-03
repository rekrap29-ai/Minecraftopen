//! Minecraft OneClick: a read-only look at what an instance needs before it launches.
//!
//! The launcher already skips game files that are present and the right size, and
//! downloads the rest. This does not change that. It only works out, ahead of the launch,
//! *which* files are absent so the player is told exactly what is missing (for example after
//! copying a `metadata` and `clusters` folder from another computer) instead of waiting
//! through silent downloads or meeting a bare error.
//!
//! Nothing here writes to the game folders, and nothing touches the network.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::state::LauncherState;

/// How many names are spelled out before the rest are summed up as a count.
const LISTED: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Official game files. The launcher fetches or rebuilds these by itself.
    WillDownload,
    /// Files that belong to the player. Nothing can fetch them back.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub kind: Kind,
    pub message: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    /// What was found and will be reused as it stands.
    pub found: Vec<String>,
    pub findings: Vec<Finding>,
}

impl Report {
    fn found(&mut self, message: impl Into<String>) {
        self.found.push(message.into());
    }

    fn lacks(&mut self, kind: Kind, message: impl Into<String>) {
        self.findings.push(Finding {
            kind,
            message: message.into(),
        });
    }

    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }

    #[must_use]
    pub fn has_missing(&self) -> bool {
        self.findings.iter().any(|f| f.kind == Kind::Missing)
    }

    fn of_kind(&self, kind: Kind) -> Vec<&str> {
        self.findings
            .iter()
            .filter(|f| f.kind == kind)
            .map(|f| f.message.as_str())
            .collect()
    }

    /// The full report, written to `preflight-report.txt` beside the launcher settings.
    #[must_use]
    pub fn render(&self, instance: &str) -> String {
        let mut out = format!("Minecraft OneClick check for \"{instance}\"\r\n\r\n");
        section(
            &mut out,
            "Found, and reused as it is",
            self.found.iter().map(String::as_str),
        );
        section(
            &mut out,
            "Missing official game files (the launcher downloads these itself)",
            self.of_kind(Kind::WillDownload).into_iter(),
        );
        section(
            &mut out,
            "Missing files of yours (these cannot be downloaded)",
            self.of_kind(Kind::Missing).into_iter(),
        );
        if self.is_clean() {
            out.push_str("Nothing is missing.\r\n");
        }
        out
    }

    /// A few lines for the on-screen notice.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut out = String::new();
        let mine = self.of_kind(Kind::Missing);
        let official = self.of_kind(Kind::WillDownload);
        if !mine.is_empty() {
            out.push_str("Missing from your folder:\n");
            for line in mine.iter().take(4) {
                let _ = writeln!(out, "- {line}");
            }
        }
        if !official.is_empty() {
            out.push_str("Will be downloaded:\n");
            for line in official.iter().take(4) {
                let _ = writeln!(out, "- {line}");
            }
        }
        out.push_str("The full list is in config\\preflight-report.txt.");
        out
    }
}

fn section<'a>(out: &mut String, title: &str, lines: impl Iterator<Item = &'a str>) {
    let lines: Vec<&str> = lines.collect();
    if lines.is_empty() {
        return;
    }
    let _ = write!(out, "{title}:\r\n");
    for line in lines {
        let _ = write!(out, "  - {line}\r\n");
    }
    out.push_str("\r\n");
}

/// What to check. Every path is derived from `data_dir`, the folder holding `metadata/`
/// and `clusters/`, never from anywhere else on the computer.
pub struct Target<'a> {
    pub data_dir: &'a Path,
    pub cluster_dir: &'a Path,
    pub mc_version: &'a str,
    pub loader_version: Option<&'a str>,
}

#[must_use]
pub fn check(target: &Target<'_>) -> Report {
    let mut report = Report::default();
    let metadata = target.data_dir.join("metadata");

    check_instance(target, &mut report);

    let Some((id, profile_path)) =
        find_profile(&metadata.join("versions"), target.mc_version, target.loader_version)
    else {
        let wanted = match target.loader_version {
            Some(loader) => format!("{}-{loader}", target.mc_version),
            None => format!("{}-<loader version>", target.mc_version),
        };
        report.lacks(
            Kind::WillDownload,
            format!(
                "Minecraft {} with its loader profile (metadata\\versions\\{wanted})",
                target.mc_version
            ),
        );
        check_java(&metadata, None, &mut report);
        return report;
    };

    report.found(format!("Minecraft {} loader profile {id}", target.mc_version));

    let profile = match read_json(&profile_path) {
        Ok(profile) => profile,
        Err(err) => {
            report.lacks(Kind::WillDownload, format!("a readable profile: {err}"));
            check_java(&metadata, None, &mut report);
            return report;
        }
    };

    check_client_jar(&metadata, &id, &profile, &mut report);
    check_assets(&metadata, &profile, &mut report);
    check_libraries(&metadata, &id, &profile, &mut report);
    check_java(&metadata, major_of(&profile), &mut report);
    report
}

fn read_json(path: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
    serde_json::from_slice(&bytes)
        .map_err(|err| format!("{} is not readable JSON: {err}", path.display()))
}

/// `versions/<mc>-<loader version>/<same>.<loader>.json`. Without a recorded loader version
/// the newest profile for that Minecraft version stands in.
fn find_profile(
    versions: &Path,
    mc_version: &str,
    loader_version: Option<&str>,
) -> Option<(String, PathBuf)> {
    let exact = loader_version.map(|loader| format!("{mc_version}-{loader}"));
    let prefix = format!("{mc_version}-");

    let mut ids: Vec<String> = std::fs::read_dir(versions)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| match &exact {
            Some(exact) => name == exact,
            None => name.starts_with(&prefix),
        })
        .collect();
    ids.sort();
    let id = ids.pop()?;

    let json = std::fs::read_dir(versions.join(&id))
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "json")
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(&id))
        })
        .min()?;

    Some((id, json))
}

fn check_instance(target: &Target<'_>, report: &mut Report) {
    let dir = target.cluster_dir;
    if !dir.is_dir() {
        report.lacks(
            Kind::Missing,
            format!("the instance folder {}", dir.display()),
        );
        return;
    }
    report.found("the instance folder");

    if !dir.join(".instance.json").is_file() {
        report.lacks(
            Kind::Missing,
            ".instance.json (the instance's name and version); they would be guessed from the folder name",
        );
    }

    let game_dir = game_dir(target.data_dir, dir);
    for file in [".oneclient-materialized.json", ".oneclient-mods.json"] {
        let path = dir.join(file);
        if !path.is_file() {
            continue;
        }
        match read_json(&path) {
            Ok(list) => check_listed_files(&game_dir, file, &list, report),
            Err(err) => report.lacks(Kind::Missing, format!("a readable {file}: {err}")),
        }
    }

    let mods = count_files(&game_dir.join("mods"), |name| {
        name.ends_with(".jar") || name.ends_with(".jar.disabled")
    });
    if mods > 0 {
        report.found(format!("{mods} mod file(s) in {}", game_dir.join("mods").display()));
    }
}

/// Where the game's own files (mods, resource packs, worlds) live, mirroring how the
/// launcher picks it: the instance folder when it is marked as its own, else a shared folder.
fn game_dir(data_dir: &Path, cluster_dir: &Path) -> PathBuf {
    if cluster_dir.join(".dedicated_directory").exists() {
        return cluster_dir.to_path_buf();
    }
    if let Ok(group) = std::fs::read_to_string(cluster_dir.join(".shared_group")) {
        let group = group.trim();
        if !group.is_empty() && group != "." && group != ".." && !group.contains(['/', '\\']) {
            return data_dir.join("shared").join(group);
        }
    }
    data_dir.join(".minecraft")
}

fn check_listed_files(game_dir: &Path, list_name: &str, list: &Value, report: &mut Report) {
    let Some(entries) = list.get("entries").and_then(Value::as_array) else {
        return;
    };

    let mut missing = Vec::new();
    let mut present = 0usize;
    for entry in entries {
        let Some(rel) = entry.get("path").and_then(Value::as_str) else {
            continue;
        };
        // `exists` follows links, so a link into another computer's folders counts as missing
        if game_dir.join(rel).exists() {
            present += 1;
        } else {
            missing.push(rel.to_string());
        }
    }

    if present > 0 {
        report.found(format!("{present} file(s) listed in {list_name}"));
    }
    if !missing.is_empty() {
        report.lacks(
            Kind::Missing,
            format!(
                "{} file(s) listed in {list_name} are not in the folder: {}",
                missing.len(),
                names(&missing)
            ),
        );
    }
}

fn check_client_jar(metadata: &Path, id: &str, profile: &Value, report: &mut Report) {
    let jar = metadata.join("versions").join(id).join(format!("{id}.jar"));
    let expected = profile
        .get("downloads")
        .and_then(|d| d.get("client"))
        .and_then(|c| c.get("size"))
        .and_then(Value::as_u64)
        .unwrap_or(0);

    if has_size(&jar, expected) {
        report.found(format!("the Minecraft client {id}.jar"));
    } else {
        report.lacks(
            Kind::WillDownload,
            format!("the Minecraft client jar (metadata\\versions\\{id}\\{id}.jar)"),
        );
    }
}

fn check_assets(metadata: &Path, profile: &Value, report: &mut Report) {
    let Some(index_id) = profile
        .get("assetIndex")
        .and_then(|a| a.get("id"))
        .and_then(Value::as_str)
    else {
        return;
    };

    let assets = metadata.join("assets");
    let index_path = assets.join("indexes").join(format!("{index_id}.json"));
    if !index_path.is_file() {
        report.lacks(
            Kind::WillDownload,
            format!("the asset index (metadata\\assets\\indexes\\{index_id}.json)"),
        );
        return;
    }

    let legacy = matches!(
        profile.get("assets").and_then(Value::as_str),
        Some("legacy" | "pre-1.6")
    );
    let Ok(index) = read_json(&index_path) else {
        report.lacks(
            Kind::WillDownload,
            format!("a readable asset index {index_id}.json"),
        );
        return;
    };
    if legacy {
        report.found(format!("the asset index {index_id}.json"));
        return;
    }

    let Some(objects) = index.get("objects").and_then(Value::as_object) else {
        return;
    };
    let root = assets.join("objects");
    let mut missing = 0usize;
    for entry in objects.values() {
        let Some(hash) = entry.get("hash").and_then(Value::as_str) else {
            continue;
        };
        let size = entry.get("size").and_then(Value::as_u64).unwrap_or(0);
        let Some(prefix) = hash.get(..2) else {
            continue;
        };
        if !has_size(&root.join(prefix).join(hash), size) {
            missing += 1;
        }
    }

    if missing == 0 {
        report.found(format!("all {} asset files of index {index_id}", objects.len()));
    } else {
        report.lacks(
            Kind::WillDownload,
            format!(
                "{missing} of {} asset files (metadata\\assets\\objects); the rest are reused",
                objects.len()
            ),
        );
    }
}

fn check_libraries(metadata: &Path, id: &str, profile: &Value, report: &mut Report) {
    let Some(libraries) = profile.get("libraries").and_then(Value::as_array) else {
        return;
    };
    let root = metadata.join("libraries");

    let mut total = 0usize;
    let mut missing = Vec::new();
    let mut needs_natives = false;

    for lib in libraries {
        if !allowed_on_windows(lib.get("rules")) {
            continue;
        }
        if lib.get("downloadable").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        if lib
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.contains(":natives-"))
        {
            needs_natives = true;
        }
        let Some((rel, size)) = library_file(lib) else {
            continue;
        };
        total += 1;
        if !has_size(&root.join(&rel), size) {
            missing.push(rel);
        }
    }

    if missing.is_empty() {
        report.found(format!("all {total} libraries for Windows"));
    } else {
        report.lacks(
            Kind::WillDownload,
            format!(
                "{} of {total} libraries (metadata\\libraries): {}",
                missing.len(),
                names(&missing)
            ),
        );
    }

    if needs_natives {
        let natives = metadata.join("natives").join(id);
        if count_files(&natives, |_| true) > 0 || has_subdirs(&natives) {
            report.found("the unpacked native libraries");
        } else {
            report.lacks(
                Kind::WillDownload,
                format!("the unpacked native libraries (metadata\\natives\\{id}); they are rebuilt from the libraries"),
            );
        }
    }
}

/// Mojang's rules are "last matching rule wins". Only the OS name matters for libraries.
fn allowed_on_windows(rules: Option<&Value>) -> bool {
    let Some(rules) = rules
        .and_then(Value::as_array)
        .filter(|rules| !rules.is_empty())
    else {
        return true;
    };

    let mut allowed = false;
    for rule in rules {
        let applies = rule
            .get("os")
            .and_then(|os| os.get("name"))
            .and_then(Value::as_str)
            .is_none_or(|name| name == "windows");
        if applies {
            allowed = rule.get("action").and_then(Value::as_str) == Some("allow");
        }
    }
    allowed
}

/// The relative path and expected size of a library's jar, if it has one to fetch.
fn library_file(lib: &Value) -> Option<(String, u64)> {
    match lib.get("downloads") {
        Some(downloads) if downloads.is_object() => {
            let artifact = downloads.get("artifact")?;
            let path = artifact.get("path").and_then(Value::as_str)?;
            let size = artifact.get("size").and_then(Value::as_u64).unwrap_or(0);
            Some((path.to_string(), size))
        }
        // loader libraries are plain maven coordinates with no download block
        _ => {
            let name = lib.get("name").and_then(Value::as_str)?;
            Some((maven_path(name)?, 0))
        }
    }
}

fn maven_path(name: &str) -> Option<String> {
    let (coordinates, extension) = name.split_once('@').unwrap_or((name, "jar"));
    let mut parts = coordinates.split(':');
    let group = parts.next()?;
    let artifact = parts.next()?;
    let version = parts.next()?;
    let file = match parts.next() {
        Some(classifier) => format!("{artifact}-{version}-{classifier}.{extension}"),
        None => format!("{artifact}-{version}.{extension}"),
    };
    Some(format!("{}/{artifact}/{version}/{file}", group.replace('.', "/")))
}

fn major_of(profile: &Value) -> Option<u32> {
    profile
        .get("javaVersion")
        .and_then(|java| java.get("majorVersion"))
        .and_then(Value::as_u64)
        .and_then(|major| u32::try_from(major).ok())
}

fn check_java(metadata: &Path, needed: Option<u32>, report: &mut Report) {
    let runtimes = java_runtimes(&metadata.join("java"));
    let Some(needed) = needed else {
        return;
    };

    if let Some((folder, _)) = runtimes.iter().find(|(_, major)| *major == Some(needed)) {
        report.found(format!("Java {needed} runtime ({folder})"));
        return;
    }

    let have: Vec<String> = runtimes
        .iter()
        .filter_map(|(_, major)| major.map(|m| m.to_string()))
        .collect();
    let have = if have.is_empty() {
        "no Java runtime is in metadata\\java".to_string()
    } else {
        format!("metadata\\java only has Java {}", have.join(", "))
    };
    report.lacks(
        Kind::WillDownload,
        format!(
            "a Java {needed} runtime ({have}; a different version is not substituted, so one is downloaded unless Java {needed} is installed on this computer)"
        ),
    );
}

/// Folder name and major version of each runtime that actually contains a `java.exe`.
fn java_runtimes(java_dir: &Path) -> Vec<(String, Option<u32>)> {
    let Ok(entries) = std::fs::read_dir(java_dir) else {
        return Vec::new();
    };

    let mut found = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        if !path.is_dir() || !has_java_exe(&path) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let major = major_from_name(&name);
        found.push((name, major));
    }
    found.sort();
    found
}

fn has_java_exe(dir: &Path) -> bool {
    let direct = |d: &Path| d.join("bin").join("java.exe").is_file();
    if direct(dir) {
        return true;
    }
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .any(|entry| entry.path().is_dir() && direct(&entry.path()))
        })
        .unwrap_or(false)
}

/// `microsoft-jdk-17.0.21.1-windows-x64` is Java 17; `jdk-1.8.0` is Java 8.
fn major_from_name(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    for marker in ["jdk-", "jre-", "java-", "zulu-", "temurin-", "corretto-"] {
        let Some(at) = lower.find(marker) else {
            continue;
        };
        let rest = &lower[at + marker.len()..];
        let first = leading_number(rest)?;
        if first == 1
            && let Some(after_dot) = rest.strip_prefix("1.")
        {
            return leading_number(after_dot);
        }
        return Some(first);
    }
    None
}

fn leading_number(text: &str) -> Option<u32> {
    let digits: String = text.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn has_size(path: &Path, expected: u64) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && (expected == 0 || meta.len() == expected),
        Err(_) => false,
    }
}

fn count_files(dir: &Path, wanted: impl Fn(&str) -> bool) -> usize {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| wanted(&name.to_ascii_lowercase()))
                })
                .count()
        })
        .unwrap_or(0)
}

fn has_subdirs(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| entries.filter_map(Result::ok).any(|e| e.path().is_dir()))
        .unwrap_or(false)
}

fn names(items: &[String]) -> String {
    let mut shown: Vec<&str> = items.iter().take(LISTED).map(String::as_str).collect();
    let more;
    if items.len() > LISTED {
        more = format!("and {} more", items.len() - LISTED);
        shown.push(&more);
    }
    shown.join(", ")
}

/// Runs the check for one instance just before it launches and tells the player what is
/// missing. Failures to check are logged and never stop the launch.
pub async fn report_before_launch(state: &LauncherState, cluster_id: i64) {
    let Ok(cluster) = state.clusters.get(cluster_id).await else {
        return;
    };
    let (Ok(data_dir), Ok(config_dir), Ok(cluster_dir)) = (
        oneclient_common::paths::data_dir(),
        oneclient_common::paths::config_dir(),
        oneclient_common::paths::cluster_dir(&cluster.folder_name),
    ) else {
        return;
    };
    let data_dir = data_dir.to_path_buf();
    let config_dir = config_dir.to_path_buf();
    let mc_version = cluster.mc_version.clone();
    let loader_version = cluster.mc_loader_version.clone();

    let Ok(report) = tokio::task::spawn_blocking(move || {
        check(&Target {
            data_dir: &data_dir,
            cluster_dir: &cluster_dir,
            mc_version: &mc_version,
            loader_version: loader_version.as_deref(),
        })
    })
    .await
    else {
        return;
    };

    let text = report.render(&cluster.name);
    if let Err(err) = std::fs::write(config_dir.join("preflight-report.txt"), &text) {
        tracing::warn!("could not write the pre-launch report: {err}");
    }

    for finding in &report.findings {
        tracing::warn!(kind = ?finding.kind, "pre-launch check: {}", finding.message);
    }
    if report.is_clean() {
        tracing::info!(instance = %cluster.name, "pre-launch check: nothing is missing");
        return;
    }

    let notice = state.services.events.notify("Some files are missing");
    let notice = if report.has_missing() {
        notice.error()
    } else {
        notice
    };
    notice.body(report.summary()).send();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Tree(PathBuf);

    impl Tree {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "oneclient-preflight-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn file(&self, rel: &str, bytes: &[u8]) {
            let path = self.0.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const PROFILE: &str = r#"{
        "id": "1.21.11-0.20.1",
        "assets": "29",
        "assetIndex": { "id": "29" },
        "javaVersion": { "majorVersion": 21 },
        "downloads": { "client": { "size": 4 } },
        "libraries": [
            { "name": "a:b:1", "downloads": { "artifact": { "path": "a/b/1/b-1.jar", "size": 3 } } },
            { "name": "x:y:2", "downloads": { "artifact": { "path": "x/y/2/y-2.jar", "size": 3 } },
              "rules": [ { "action": "allow", "os": { "name": "linux" } } ] },
            { "name": "net.fabricmc:fabric-loader:0.20.1", "downloads": null }
        ]
    }"#;

    const INDEX: &str = r#"{ "objects": { "one": { "hash": "abcdef", "size": 2 } } }"#;

    fn complete_tree(tag: &str) -> Tree {
        let tree = Tree::new(tag);
        tree.file("metadata/versions/1.21.11-0.20.1/1.21.11-0.20.1.fabric.json", PROFILE.as_bytes());
        tree.file("metadata/versions/1.21.11-0.20.1/1.21.11-0.20.1.jar", b"jar!");
        tree.file("metadata/assets/indexes/29.json", INDEX.as_bytes());
        tree.file("metadata/assets/objects/ab/abcdef", b"ok");
        tree.file("metadata/libraries/a/b/1/b-1.jar", b"abc");
        tree.file("metadata/libraries/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar", b"x");
        tree.file("metadata/java/microsoft-jdk-21.0.8.9-windows-x64/bin/java.exe", b"");
        tree.file("clusters/Pack/.instance.json", b"{}");
        tree.file("clusters/Pack/.dedicated_directory", b"");
        tree.file("clusters/Pack/mods/a.jar", b"m");
        tree.file(
            "clusters/Pack/.oneclient-mods.json",
            br#"{ "entries": [ { "path": "mods/a.jar", "hash": "h" } ] }"#,
        );
        tree
    }

    fn run(tree: &Tree, loader: Option<&str>) -> Report {
        let cluster = tree.0.join("clusters").join("Pack");
        check(&Target {
            data_dir: &tree.0,
            cluster_dir: &cluster,
            mc_version: "1.21.11",
            loader_version: loader,
        })
    }

    #[test]
    fn a_complete_transferred_folder_reports_nothing_missing() {
        let tree = complete_tree("complete");
        let report = run(&tree, Some("0.20.1"));
        assert!(report.is_clean(), "{}", report.render("Pack"));
        assert!(report.found.iter().any(|f| f.contains("Java 21")));
    }

    #[test]
    fn libraries_for_other_systems_are_not_asked_for() {
        let tree = complete_tree("rules");
        // the linux-only library x:y:2 is absent from disk and must not be reported
        let report = run(&tree, Some("0.20.1"));
        assert!(!report.render("Pack").contains("y-2.jar"));
    }

    #[test]
    fn a_missing_library_is_named() {
        let tree = complete_tree("lib");
        fs::remove_file(tree.0.join("metadata/libraries/a/b/1/b-1.jar")).unwrap();
        let report = run(&tree, Some("0.20.1"));
        assert!(report.render("Pack").contains("a/b/1/b-1.jar"));
        assert!(!report.has_missing(), "official files are downloadable");
    }

    #[test]
    fn a_truncated_library_counts_as_missing() {
        let tree = complete_tree("trunc");
        tree.file("metadata/libraries/a/b/1/b-1.jar", b"a");
        assert!(!run(&tree, Some("0.20.1")).is_clean());
    }

    #[test]
    fn a_loader_library_without_a_download_block_is_checked_by_coordinate() {
        let tree = complete_tree("maven");
        fs::remove_file(
            tree.0
                .join("metadata/libraries/net/fabricmc/fabric-loader/0.20.1/fabric-loader-0.20.1.jar"),
        )
        .unwrap();
        assert!(run(&tree, Some("0.20.1"))
            .render("Pack")
            .contains("fabric-loader-0.20.1.jar"));
    }

    #[test]
    fn a_missing_asset_file_is_counted_and_the_rest_reused() {
        let tree = complete_tree("asset");
        fs::remove_file(tree.0.join("metadata/assets/objects/ab/abcdef")).unwrap();
        let text = run(&tree, Some("0.20.1")).render("Pack");
        assert!(text.contains("1 of 1 asset files"), "{text}");
    }

    #[test]
    fn the_wrong_java_is_explained_not_silently_swapped() {
        let tree = complete_tree("java");
        fs::remove_dir_all(tree.0.join("metadata/java")).unwrap();
        tree.file("metadata/java/microsoft-jdk-17.0.21.1-windows-x64/bin/java.exe", b"");
        tree.file("metadata/java/microsoft-jdk-25.0.5.1-windows-x64/bin/java.exe", b"");
        let text = run(&tree, Some("0.20.1")).render("Pack");
        assert!(text.contains("Java 21"), "{text}");
        assert!(text.contains("Java 17, 25"), "{text}");
    }

    #[test]
    fn a_java_folder_without_java_exe_is_not_a_runtime() {
        let tree = complete_tree("emptyjava");
        fs::remove_dir_all(tree.0.join("metadata/java")).unwrap();
        tree.file("metadata/java/microsoft-jdk-21.0.8.9-windows-x64/readme.txt", b"x");
        assert!(!run(&tree, Some("0.20.1")).is_clean());
    }

    #[test]
    fn mods_the_player_lists_but_lost_are_reported_as_theirs() {
        let tree = complete_tree("mods");
        fs::remove_file(tree.0.join("clusters/Pack/mods/a.jar")).unwrap();
        let report = run(&tree, Some("0.20.1"));
        assert!(report.has_missing());
        assert!(report.render("Pack").contains("mods/a.jar"));
    }

    #[test]
    fn a_missing_loader_profile_is_reported() {
        let tree = complete_tree("noprofile");
        let report = run(&tree, Some("0.19.5"));
        assert!(report.render("Pack").contains("1.21.11-0.19.5"));
    }

    #[test]
    fn without_a_recorded_loader_version_the_newest_profile_is_used() {
        let tree = complete_tree("newest");
        assert!(run(&tree, None).is_clean());
    }

    #[test]
    fn an_absent_instance_folder_is_reported_first() {
        let tree = Tree::new("noinstance");
        let report = run(&tree, None);
        assert!(report.has_missing());
    }

    #[test]
    fn java_majors_come_from_the_folder_name() {
        assert_eq!(major_from_name("microsoft-jdk-17.0.21.1-windows-x64"), Some(17));
        assert_eq!(major_from_name("microsoft-jdk-25.0.5.1-windows-x64"), Some(25));
        assert_eq!(major_from_name("jdk-1.8.0_402"), Some(8));
        assert_eq!(major_from_name("mystery"), None);
    }

    #[test]
    fn maven_coordinates_become_repository_paths() {
        assert_eq!(
            maven_path("net.fabricmc:sponge-mixin:0.17.5+mixin.0.8.7").as_deref(),
            Some("net/fabricmc/sponge-mixin/0.17.5+mixin.0.8.7/sponge-mixin-0.17.5+mixin.0.8.7.jar")
        );
        assert_eq!(
            maven_path("com.mojang:jtracy:1.0.37:natives-windows").as_deref(),
            Some("com/mojang/jtracy/1.0.37/jtracy-1.0.37-natives-windows.jar")
        );
    }

    #[test]
    fn the_checks_never_write_to_the_game_folders() {
        let tree = complete_tree("readonly");
        let before = snapshot(&tree.0);
        let _ = run(&tree, Some("0.20.1"));
        assert_eq!(snapshot(&tree.0), before);
    }

    fn snapshot(dir: &Path) -> Vec<(String, u64)> {
        let mut all = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(next) = stack.pop() {
            for entry in fs::read_dir(next).unwrap().filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    all.push((
                        path.strip_prefix(dir).unwrap().to_string_lossy().into_owned(),
                        entry.metadata().unwrap().len(),
                    ));
                }
            }
        }
        all.sort();
        all
    }
}
