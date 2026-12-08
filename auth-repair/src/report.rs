//! The text report: what was checked, what answered, what it means, what to do

use crate::timeutil::format_utc;
use crate::verdict::{Assessment, Level, Overall};

pub struct ReportInput<'a> {
    pub version: &'a str,
    pub now_unix: i64,
    pub os: &'a str,
    pub assessments: &'a [Assessment],
    pub overall: &'a Overall,
    /// This computer's clock minus Microsoft's, when a `Date` header was seen
    pub clock_skew: Option<i64>,
    pub proxy_lines: &'a [String],
    pub hosts_lines: &'a [String],
    /// `None` when the hosts file could not be read
    pub hosts_read: bool,
}

fn level_tag(level: Level) -> &'static str {
    match level {
        Level::Ok => "OK     ",
        Level::Warn => "WARNING",
        Level::Problem => "PROBLEM",
    }
}

#[must_use]
pub fn render(input: &ReportInput<'_>) -> String {
    let mut out = String::new();
    let mut line = |text: &str| {
        out.push_str(text);
        out.push('\n');
    };

    line("OneClient Auth Repair - sign-in server check");
    line(&format!("Version {}   {}   {}", input.version, format_utc(input.now_unix), input.os));
    line("");
    line("RESULT");
    line(&format!("  {}", input.overall.headline));
    line("");
    for wrapped in wrap(&input.overall.meaning, 92) {
        line(&format!("  {wrapped}"));
    }
    line("");
    line("WHAT TO DO");
    for step in &input.overall.steps {
        let mut first = true;
        for wrapped in wrap(step, 88) {
            line(&format!("  {} {wrapped}", if first { "-" } else { " " }));
            first = false;
        }
    }

    line("");
    line("SERVERS CHECKED");
    for a in input.assessments {
        line(&format!(
            "  [{}] {}{}",
            level_tag(a.level),
            a.name,
            if a.required { "" } else { "  (not needed for sign-in)" }
        ));
        for wrapped in wrap(&a.headline, 90) {
            line(&format!("      {wrapped}"));
        }
        for evidence in &a.evidence {
            line(&format!("        . {evidence}"));
        }
    }

    line("");
    line("THIS COMPUTER");
    match input.clock_skew {
        Some(skew) => line(&format!(
            "  Clock: {} Microsoft's clock by {} s",
            if skew >= 0 { "ahead of" } else { "behind" },
            skew.abs()
        )),
        None => line("  Clock: could not be compared (no Date header was received)"),
    }
    if input.proxy_lines.is_empty() {
        line("  Proxy environment variables: none set (Windows proxy settings are used as they are)");
    } else {
        line("  Proxy environment variables:");
        for p in input.proxy_lines {
            line(&format!("    {p}"));
        }
    }
    if !input.hosts_read {
        line("  Hosts file: not read (not Windows, or not readable)");
    } else if input.hosts_lines.is_empty() {
        line("  Hosts file: no entries for Microsoft, Xbox or Minecraft names");
    } else {
        line("  Hosts file entries for Microsoft, Xbox or Minecraft names:");
        for h in input.hosts_lines {
            line(&format!("    {h}"));
        }
    }

    line("");
    line("ABOUT THIS CHECK");
    for text in [
        "It only reads. It changes no settings, needs no administrator rights and writes only this report.",
        "It sends no account details: the Xbox servers are asked about a made-up ticket, which they always refuse. A real server refuses it with data; a filter shows a page.",
        "Nothing is uploaded. Give this file to whoever manages your network if you need to ask for access.",
        "It does not bypass filters, proxies or network rules, and will not.",
    ] {
        for wrapped in wrap(text, 92) {
            line(&format!("  {wrapped}"));
        }
    }
    out
}

/// Breaks text at spaces to at most `width` characters per line
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verdict::{Cause, summarize};

    fn assessment(level: Level, cause: Cause) -> Assessment {
        Assessment {
            name: "Xbox Live".into(),
            required: true,
            level,
            cause,
            headline: "Answered with a web page instead of data (HTTP 200)".into(),
            evidence: vec!["Page title: \"Site Blocked\"".into()],
        }
    }

    #[test]
    fn the_report_names_the_cause_the_evidence_and_the_limits() {
        let assessments = vec![assessment(Level::Problem, Cause::Intercepted)];
        let overall = summarize(&assessments, Some(-4));
        let text = render(&ReportInput {
            version: "1.0.0",
            now_unix: 784_111_777,
            os: "windows x86_64",
            assessments: &assessments,
            overall: &overall,
            clock_skew: Some(-4),
            proxy_lines: &["HTTPS_PROXY = http://px:3128".to_string()],
            hosts_lines: &["0.0.0.0 user.auth.xboxlive.com".to_string()],
            hosts_read: true,
        });

        for needle in [
            "1994-11-06 08:49:37 UTC",
            "Something on the network answers in Microsoft's place",
            "[PROBLEM] Xbox Live",
            "Page title: \"Site Blocked\"",
            "behind Microsoft's clock by 4 s",
            "HTTPS_PROXY = http://px:3128",
            "0.0.0.0 user.auth.xboxlive.com",
            "does not bypass filters",
            "administrator",
        ] {
            assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
        }
        assert!(text.lines().all(|l| l.chars().count() < 110), "a line is too long");
    }

    #[test]
    fn wrapping_keeps_words_whole() {
        assert_eq!(wrap("aaa bbb ccc", 7), ["aaa bbb", "ccc"]);
        assert_eq!(wrap("", 10), [""]);
        assert_eq!(wrap("longerthanwidth x", 5), ["longerthanwidth", "x"]);
    }
}
