//! OneClient Auth Repair
//!
//! Checks the Microsoft, Xbox and Minecraft sign-in servers from this computer and says
//! what answers: Microsoft's service, or something on the network in its place. It only
//! reads, and sends no account details. A separate project from the portable launcher

mod classify;
mod envcheck;
mod probe;
mod report;
mod timeutil;
mod verdict;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use verdict::{Cause, Level, Target};

const VERSION: &str = env!("CARGO_PKG_VERSION");

const REPORT_NAME: &str = "OneClientAuthRepair-report.txt";

const USAGE: &str = "OneClientAuthRepair - checks the Microsoft, Xbox and Minecraft sign-in servers

USAGE
  OneClientAuthRepair.exe [options]

With no options it checks every server, prints the result and saves
OneClientAuthRepair-report.txt next to the program.

OPTIONS
  --out <folder>      save the report in this folder
  --no-pause          do not wait for Enter before closing
  --probe <url>       check one address instead of the sign-in servers
  --expect <domain>   domain a genuine answer to --probe comes from (repeatable,
                      default xboxlive.com)
  --version, --help

EXIT CODE
  0  nothing found    1  warnings only    2  a problem was found    3  could not run
";

#[derive(Default)]
struct Options {
    out_dir: Option<PathBuf>,
    no_pause: bool,
    probe_url: Option<String>,
    expect: Vec<String>,
    help: bool,
    version: bool,
}

fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| {
            iter.next()
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--out" => options.out_dir = Some(PathBuf::from(value("--out")?)),
            "--probe" => options.probe_url = Some(value("--probe")?),
            "--expect" => options.expect.push(value("--expect")?.to_ascii_lowercase()),
            "--no-pause" => options.no_pause = true,
            "--help" | "-h" | "/?" => options.help = true,
            "--version" => options.version = true,
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}

fn target(name: &str, url: &str, post: Option<&str>, domains: &[&str], issuer: bool, required: bool) -> Target {
    Target {
        name: name.to_string(),
        url: url.to_string(),
        post_json: post.map(str::to_string),
        expect_domains: domains.iter().map(|d| (*d).to_string()).collect(),
        check_issuer: issuer,
        required,
    }
}

/// The servers OneClient talks to while signing in, in the order it talks to them
fn default_targets() -> Vec<Target> {
    vec![
        target(
            "Microsoft sign-in (login.microsoftonline.com)",
            "https://login.microsoftonline.com/consumers/v2.0/.well-known/openid-configuration",
            None,
            &["microsoftonline.com", "microsoft.com", "live.com"],
            true,
            true,
        ),
        // The two Xbox servers get a made-up ticket. A real server refuses it with data
        target(
            "Xbox Live user token (user.auth.xboxlive.com)",
            "https://user.auth.xboxlive.com/user/authenticate",
            Some(r#"{"Properties":{"AuthMethod":"RPS","SiteName":"user.auth.xboxlive.com","RpsTicket":"d=not-a-real-ticket"},"RelyingParty":"http://auth.xboxlive.com","TokenType":"JWT"}"#),
            &["xboxlive.com"],
            true,
            true,
        ),
        target(
            "Xbox Live XSTS (xsts.auth.xboxlive.com)",
            "https://xsts.auth.xboxlive.com/xsts/authorize",
            Some(r#"{"Properties":{"SandboxId":"RETAIL","UserTokens":["not-a-real-token"]},"RelyingParty":"rp://api.minecraftservices.com/","TokenType":"JWT"}"#),
            &["xboxlive.com"],
            true,
            true,
        ),
        target(
            "Minecraft services (api.minecraftservices.com)",
            "https://api.minecraftservices.com/minecraft/profile",
            None,
            &["minecraftservices.com", "minecraft.net"],
            true,
            true,
        ),
        target(
            "Minecraft game files (piston-meta.mojang.com)",
            "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json",
            None,
            &["mojang.com", "minecraft.net"],
            false,
            false,
        ),
    ]
}

fn custom_target(url: &str, expect: &[String]) -> Target {
    Target {
        name: format!("Custom address ({url})"),
        url: url.to_string(),
        post_json: None,
        expect_domains: if expect.is_empty() {
            vec!["xboxlive.com".to_string()]
        } else {
            expect.to_vec()
        },
        check_issuer: url.starts_with("https://"),
        required: true,
    }
}

fn tag(level: Level) -> &'static str {
    match level {
        Level::Ok => "OK",
        Level::Warn => "WARNING",
        Level::Problem => "PROBLEM",
    }
}

fn write_report(text: &str, dir: Option<&Path>) -> Option<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    match dir {
        Some(dir) => {
            let _ = std::fs::create_dir_all(dir);
            folders.push(dir.to_path_buf());
        }
        None => {
            if let Ok(exe) = std::env::current_exe()
                && let Some(parent) = exe.parent()
            {
                folders.push(parent.to_path_buf());
            }
        }
    }
    folders.push(std::env::temp_dir());

    folders.into_iter().find_map(|folder| {
        let path = folder.join(REPORT_NAME);
        std::fs::write(&path, text).ok().map(|()| path)
    })
}

fn run(options: &Options) -> u8 {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("Could not start: {err}");
            return 3;
        }
    };
    let client = match probe::build_client() {
        Ok(client) => client,
        Err(err) => {
            eprintln!("Could not set up the secure connection: {err}");
            return 3;
        }
    };

    let targets = match &options.probe_url {
        Some(url) => vec![custom_target(url, &options.expect)],
        None => default_targets(),
    };

    println!(
        "OneClient Auth Repair {VERSION}: checking {} server(s). Read-only; no account details are sent.\n",
        targets.len()
    );

    let mut assessments = Vec::new();
    let mut clock_skew: Option<i64> = None;
    for target in &targets {
        print!("  checking {} ... ", target.name);
        let _ = std::io::stdout().flush();

        let observation = probe::observe(&runtime, &client, target);
        let assessment = verdict::assess(target, &observation);
        println!("{}", tag(assessment.level));

        if clock_skew.is_none()
            && assessment.cause != Cause::Intercepted
            && let Some(Ok(answer)) = &observation.http
            && let Some(server_time) = answer.date_header.as_deref().and_then(timeutil::parse_http_date)
        {
            clock_skew = Some(timeutil::now_unix() - server_time);
        }
        assessments.push(assessment);
    }
    println!();

    let overall = verdict::summarize(&assessments, clock_skew);

    let env_vars: Vec<(String, String)> = std::env::vars().collect();
    let proxy_lines = envcheck::proxy_lines(&env_vars);
    let hosts_text = envcheck::hosts_path().and_then(|path| std::fs::read_to_string(path).ok());
    let hosts_lines = hosts_text
        .as_deref()
        .map(envcheck::hosts_entries)
        .unwrap_or_default();
    let os = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);

    let text = report::render(&report::ReportInput {
        version: VERSION,
        now_unix: timeutil::now_unix(),
        os: &os,
        assessments: &assessments,
        overall: &overall,
        clock_skew,
        proxy_lines: &proxy_lines,
        hosts_lines: &hosts_lines,
        hosts_read: hosts_text.is_some(),
    });
    print!("{text}");

    match write_report(&text, options.out_dir.as_deref()) {
        Some(path) => println!("\nReport saved to {}", path.display()),
        None => println!("\nThe report could not be saved. The text above is all of it."),
    }

    overall.exit_code
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Started by a double click: the window would close before the result can be read
    let double_clicked = args.is_empty() && std::io::stdin().is_terminal();

    let options = match parse_args(&args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}\n\n{USAGE}");
            return ExitCode::from(3);
        }
    };
    if options.help {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if options.version {
        println!("OneClientAuthRepair {VERSION}");
        return ExitCode::SUCCESS;
    }

    let code = run(&options);

    if double_clicked && !options.no_pause {
        println!("\nPress Enter to close this window.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
    ExitCode::from(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn options_are_read() {
        let o = parse_args(&args(&["--out", "r", "--no-pause", "--probe", "http://x/", "--expect", "A.com", "--expect", "b.com"])).unwrap();
        assert_eq!(o.out_dir, Some(PathBuf::from("r")));
        assert!(o.no_pause);
        assert_eq!(o.probe_url.as_deref(), Some("http://x/"));
        assert_eq!(o.expect, ["a.com", "b.com"]);
        assert!(parse_args(&args(&["--out"])).is_err());
        assert!(parse_args(&args(&["--bogus"])).is_err());
    }

    #[test]
    fn every_default_target_is_a_real_address_for_its_expected_domain() {
        let targets = default_targets();
        assert!(targets.len() >= 4);
        for t in &targets {
            let url = reqwest::Url::parse(&t.url).unwrap();
            let host = url.host_str().unwrap();
            assert!(classify::host_is_expected(host, &t.expect_domains.iter().map(String::as_str).collect::<Vec<_>>()), "{}", t.name);
            assert_eq!(url.scheme(), "https", "{}", t.name);
            if let Some(body) = &t.post_json {
                assert!(body.starts_with('{') && body.ends_with('}'), "{}", t.name);
                assert!(body.contains("not-a-real"), "a real credential must never be sent: {}", t.name);
            }
        }
        // sign-in needs the first four, the game-file server is only reported
        assert_eq!(targets.iter().filter(|t| t.required).count(), 4);
    }
}
