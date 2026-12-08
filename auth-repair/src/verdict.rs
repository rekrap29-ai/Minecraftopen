//! Turns what the probes saw into a verdict: is Microsoft's service answering, or is
//! something on the network answering in its place?
//!
//! No input or output happens here, so every rule is covered by unit tests.

use std::net::IpAddr;

use crate::classify::{BodyKind, host_is_expected, inspect_body, shorten};

/// One sign-in server to look at
#[derive(Debug, Clone)]
pub struct Target {
    pub name: String,
    pub url: String,
    /// `Some` sends this as a JSON POST (always with a made-up credential), `None` is a GET
    pub post_json: Option<String>,
    /// Domains a genuine answer comes from
    pub expect_domains: Vec<String>,
    /// Whether the certificate should come from Microsoft's authorities
    pub check_issuer: bool,
    /// Sign-in cannot work without it
    pub required: bool,
}

/// What came back over HTTPS
#[derive(Debug, Clone, Default)]
pub struct HttpAnswer {
    pub status: u16,
    /// Host of the final URL, after redirects
    pub final_host: String,
    pub content_type: Option<String>,
    pub body: String,
    pub date_header: Option<String>,
    pub cert_issuer: Option<String>,
    pub cert_subject: Option<String>,
    /// Names of response headers Microsoft's front doors add
    pub microsoft_headers: Vec<String>,
    pub server_header: Option<String>,
    pub via_header: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    Timeout,
    Refused,
    Certificate,
    Handshake,
    Other,
}

#[derive(Debug, Clone)]
pub struct HttpFailure {
    pub kind: FailureKind,
    pub text: String,
}

/// Everything seen for one target
#[derive(Debug, Clone)]
pub struct Observation {
    pub host: String,
    pub port: u16,
    pub dns: Result<Vec<IpAddr>, String>,
    /// Milliseconds to open the TCP connection. `None` when DNS failed
    pub tcp: Option<Result<u128, String>>,
    /// `None` when DNS or the TCP connection failed first
    pub http: Option<Result<HttpAnswer, HttpFailure>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Ok,
    Warn,
    Problem,
}

/// What is behind a problem. Later variants are the more telling ones
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cause {
    None,
    /// Microsoft's own servers are failing
    ServiceSide,
    /// This computer's clock is off
    Clock,
    /// Nothing answers: a firewall, a dropped connection, no internet
    Unreachable,
    /// The name does not resolve, or resolves to a local address
    Dns,
    /// The secure connection could not be made or the certificate is not accepted
    Tls,
    /// Something answered in Microsoft's place
    Intercepted,
}

#[derive(Debug, Clone)]
pub struct Assessment {
    pub name: String,
    pub required: bool,
    pub level: Level,
    pub cause: Cause,
    pub headline: String,
    pub evidence: Vec<String>,
}

/// Skew beyond which Xbox sign-in is likely to refuse tokens
pub const CLOCK_SKEW_LIMIT_SECS: i64 = 300;

#[must_use]
pub fn classify_failure(text: &str) -> FailureKind {
    let t = text.to_ascii_lowercase();
    if ["certificate", "unknownissuer", "invalid peer", "notvalidforname", "certverify"]
        .iter()
        .any(|k| t.contains(k))
    {
        FailureKind::Certificate
    } else if ["handshake", "alert", "incompatible", "protocolversion"]
        .iter()
        .any(|k| t.contains(k))
    {
        FailureKind::Handshake
    } else if t.contains("timed out") || t.contains("timeout") || t.contains("deadline") {
        FailureKind::Timeout
    } else if ["refused", "reset", "unreachable", "forcibly closed", "aborted"]
        .iter()
        .any(|k| t.contains(k))
    {
        FailureKind::Refused
    } else {
        FailureKind::Other
    }
}

/// Microsoft's certificate authorities. Anything else, a school or company filter's
/// own certificate for example, means the connection is being re-encrypted on the way
#[must_use]
pub fn issuer_is_expected(issuer: &str) -> bool {
    let issuer = issuer.to_ascii_lowercase();
    ["microsoft", "digicert", "baltimore", "globalsign"]
        .iter()
        .any(|name| issuer.contains(name))
}

/// A public Microsoft name should never resolve to one of these. DNS-level blocking
/// and some proxies answer this way
#[must_use]
pub fn is_local_address(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_private()
                || v4.is_link_local()
                // carrier-grade NAT range 100.64.0.0/10
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xC0) == 64)
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                // unique local fc00::/7 and link local fe80::/10
                || (v6.segments()[0] & 0xFE00) == 0xFC00
                || (v6.segments()[0] & 0xFFC0) == 0xFE80
        }
    }
}

fn mk(
    target: &Target,
    level: Level,
    cause: Cause,
    headline: impl Into<String>,
    evidence: Vec<String>,
) -> Assessment {
    Assessment {
        name: target.name.clone(),
        required: target.required,
        level,
        cause,
        headline: headline.into(),
        evidence,
    }
}

#[must_use]
pub fn assess(target: &Target, obs: &Observation) -> Assessment {
    let mut ev = Vec::new();

    match &obs.dns {
        Ok(ips) => ev.push(format!(
            "DNS: {} -> {}",
            obs.host,
            ips.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
        )),
        Err(err) => ev.push(format!("DNS: {} did not resolve ({err})", obs.host)),
    }
    match &obs.tcp {
        Some(Ok(ms)) => ev.push(format!("TCP: connected to port {} in {ms} ms", obs.port)),
        Some(Err(err)) => ev.push(format!("TCP: could not connect to port {} ({err})", obs.port)),
        None => {}
    }
    let local_dns = obs
        .dns
        .as_ref()
        .is_ok_and(|ips| ips.iter().any(is_local_address));

    let Some(http) = &obs.http else {
        return if obs.dns.is_err() {
            mk(
                target,
                Level::Problem,
                Cause::Dns,
                format!("The name {} does not resolve", obs.host),
                ev,
            )
        } else {
            mk(
                target,
                Level::Problem,
                Cause::Unreachable,
                format!("Nothing answers on port {} of {}", obs.port, obs.host),
                ev,
            )
        };
    };

    let answer = match http {
        Err(failure) => {
            ev.push(format!("HTTPS: {}", shorten(&failure.text, 300)));
            // The request is always attempted: a proxy can answer where a direct lookup
            // or connection fails. So a failed lookup only explains a failed request
            if obs.dns.is_err()
                && matches!(
                    failure.kind,
                    FailureKind::Timeout | FailureKind::Refused | FailureKind::Other
                )
            {
                return mk(
                    target,
                    Level::Problem,
                    Cause::Dns,
                    format!("The name {} does not resolve", obs.host),
                    ev,
                );
            }
            return match failure.kind {
                FailureKind::Certificate => mk(
                    target,
                    Level::Problem,
                    Cause::Tls,
                    "The server's certificate was not accepted",
                    ev,
                ),
                FailureKind::Handshake => mk(
                    target,
                    Level::Problem,
                    Cause::Tls,
                    "The secure connection could not be set up",
                    ev,
                ),
                FailureKind::Timeout | FailureKind::Refused | FailureKind::Other => mk(
                    target,
                    Level::Problem,
                    Cause::Unreachable,
                    "The connection was dropped, refused or timed out",
                    ev,
                ),
            };
        }
        Ok(answer) => answer,
    };

    let facts = inspect_body(&answer.body, answer.content_type.as_deref());
    let off_site = !host_is_expected(&answer.final_host, &expected(target));
    let success = (200..300).contains(&answer.status);

    ev.push(format!(
        "HTTPS: HTTP {} from {}{}",
        answer.status,
        answer.final_host,
        answer
            .content_type
            .as_ref()
            .map_or(String::new(), |ct| format!(", content type {}", shorten(ct, 60)))
    ));
    if let Some(issuer) = &answer.cert_issuer {
        ev.push(format!("Certificate issued by: {issuer}"));
    }
    if let Some(subject) = &answer.cert_subject {
        ev.push(format!("Certificate subject: {subject}"));
    }
    if let Some(title) = &facts.page_title {
        ev.push(format!("Page title: \"{title}\""));
    }
    if facts.kind == BodyKind::Html && facts.mentions_blocking {
        ev.push("The page talks about blocking or filtering".to_string());
    }
    if let Some(server) = &answer.server_header {
        ev.push(format!("Server header: {}", shorten(server, 80)));
    }
    if let Some(via) = &answer.via_header {
        ev.push(format!("Via header (a proxy on the way): {}", shorten(via, 80)));
    }
    ev.push(if answer.microsoft_headers.is_empty() {
        "Microsoft front-door headers: none present".to_string()
    } else {
        format!(
            "Microsoft front-door headers present: {}",
            answer.microsoft_headers.join(", ")
        )
    });
    if local_dns {
        ev.push("DNS answered with a local or private address, which is unusual for a public Microsoft name".to_string());
    }

    // 1. A page where data belongs, or any non-data answer from another site
    if facts.kind == BodyKind::Html && (success || off_site) {
        return mk(
            target,
            Level::Problem,
            Cause::Intercepted,
            format!(
                "Answered with a web page instead of data (HTTP {}): something on the network replied in place of {}",
                answer.status, obs.host
            ),
            ev,
        );
    }
    if off_site && facts.kind != BodyKind::Json {
        return mk(
            target,
            Level::Problem,
            Cause::Intercepted,
            format!("The answer came from {}, not from Microsoft", answer.final_host),
            ev,
        );
    }

    // 2. Re-encrypted with someone else's certificate
    let foreign_issuer = target.check_issuer
        && answer
            .cert_issuer
            .as_deref()
            .is_some_and(|issuer| !issuer_is_expected(issuer));
    if foreign_issuer {
        return mk(
            target,
            Level::Warn,
            Cause::Tls,
            "The connection is being re-encrypted: the certificate is not from Microsoft's authorities",
            ev,
        );
    }

    // 3. An HTML error page with an error status from the right host is ambiguous
    if facts.kind == BodyKind::Html {
        return mk(
            target,
            Level::Warn,
            Cause::Intercepted,
            format!(
                "Answered HTTP {} with a web page. Microsoft's front door does this when busy, and so do some filters. Run the check again later",
                answer.status
            ),
            ev,
        );
    }

    if off_site {
        return mk(
            target,
            Level::Warn,
            Cause::Intercepted,
            format!("Answered from {}, which is not a Microsoft domain", answer.final_host),
            ev,
        );
    }
    if answer.status == 429 {
        return mk(
            target,
            Level::Warn,
            Cause::ServiceSide,
            "Microsoft is rate limiting this connection (HTTP 429). Wait and try again",
            ev,
        );
    }
    if answer.status >= 500 {
        return mk(
            target,
            Level::Warn,
            Cause::ServiceSide,
            format!("Microsoft's server reported an error (HTTP {})", answer.status),
            ev,
        );
    }

    mk(
        target,
        Level::Ok,
        Cause::None,
        format!("Answered as the real service does (HTTP {}, {})", answer.status, kind_word(facts.kind)),
        ev,
    )
}

fn expected(target: &Target) -> Vec<&str> {
    target.expect_domains.iter().map(String::as_str).collect()
}

fn kind_word(kind: BodyKind) -> &'static str {
    match kind {
        BodyKind::Json => "JSON",
        BodyKind::Empty => "empty body",
        BodyKind::Text => "text",
        BodyKind::Html => "web page",
    }
}

#[derive(Debug, Clone)]
pub struct Overall {
    pub cause: Cause,
    pub headline: String,
    pub meaning: String,
    pub steps: Vec<String>,
    /// 0 nothing found, 1 warnings only, 2 a problem
    pub exit_code: u8,
}

/// `clock_skew` is this computer's clock minus Microsoft's, in seconds
#[must_use]
pub fn summarize(assessments: &[Assessment], clock_skew: Option<i64>) -> Overall {
    let worst = assessments
        .iter()
        .filter(|a| a.required && a.level != Level::Ok)
        .max_by_key(|a| (a.level, a.cause));
    let skewed = clock_skew.is_some_and(|s| s.abs() > CLOCK_SKEW_LIMIT_SECS);

    let (cause, level) = match worst {
        Some(a) => (a.cause, a.level),
        None if skewed => (Cause::Clock, Level::Warn),
        None => (Cause::None, Level::Ok),
    };
    // a clock far off explains certificate and token failures better than the failure itself
    let (cause, level) = if skewed && matches!(cause, Cause::Tls | Cause::ServiceSide) {
        (Cause::Clock, level)
    } else {
        (cause, level)
    };

    let steps = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
    let (headline, meaning, steps) = match cause {
        Cause::None => (
            "No interference found",
            "Every sign-in server answered the way Microsoft's servers do, and nothing on this network replaced an answer. If sign-in still fails, the cause is on the account side (for example no Xbox profile, a child account, or Minecraft not owned), and OneClient shows the exact Xbox error code for that.",
            steps(&[
                "Try signing in again",
                "If OneClient shows an Xbox error code, follow the instructions shown with it",
                "Sign in at minecraft.net with the same account to confirm it owns Minecraft: Java Edition",
            ]),
        ),
        Cause::Intercepted => (
            "Something on the network answers in Microsoft's place",
            "A web page, or an answer from another site, arrived where Microsoft's servers send data. That is how a web filter, proxy, captive portal or security product behaves. It is not a Microsoft outage, not a problem with your account, and not a bug in OneClient, so changing OneClient cannot fix it. This tool does not try to get around it.",
            steps(&[
                "School or workplace network: the filter is run by the network's administrator. Ask whether Minecraft sign-in is permitted, and give them this report. The servers that must be reachable are listed in it",
                "A network that wants you to log in or accept terms first (hotel, library, public Wi-Fi): do that in a browser, then run this check again",
                "Your own computer: look at antivirus 'web shield' or HTTPS scanning, parental-control or content-filter software, a VPN or proxy, and the hosts file entries listed below",
                "Offline play does not need these servers. It needs one earlier Microsoft sign-in on the launcher, which proves the game is owned",
            ]),
        ),
        Cause::Tls => (
            "The secure connection to Microsoft is being altered",
            "The certificate or secure handshake does not look like Microsoft's. Software or a device on the path is decrypting and re-encrypting the traffic, which is what a school or company filter, antivirus 'HTTPS scanning' or a proxy does. Sign-in can still work when this computer trusts that device's certificate, and fails when it does not.",
            steps(&[
                "School or workplace network: ask the administrator whether Microsoft and Minecraft sign-in is permitted through the filter",
                "Your own computer: turn off HTTPS/SSL scanning in your antivirus, and check any VPN or proxy",
                "Check that the date, time and time zone are right (see the clock line)",
            ]),
        ),
        Cause::Dns => (
            "The names of Microsoft's servers do not resolve normally",
            "A name that must resolve to a public Microsoft address either does not resolve or resolves to a local or private address. That points at DNS: this computer's DNS settings, a hosts file entry, or DNS-level blocking by the network.",
            steps(&[
                "Your own computer: check the hosts file entries listed below and your DNS settings",
                "School or workplace network: DNS is managed by the administrator. Ask whether Microsoft and Minecraft sign-in names are blocked",
            ]),
        ),
        Cause::Unreachable => (
            "Microsoft's servers cannot be reached from here",
            "The connection is refused, dropped or times out before any answer arrives. A firewall, a network that blocks gaming and Microsoft sign-in addresses, or no working internet connection would all look like this.",
            steps(&[
                "Check that other websites open",
                "Allow OneClientAuthRepair.exe and the launcher through your firewall if you run one yourself",
                "School or workplace network: ask the administrator whether Microsoft, Xbox and Minecraft servers are allowed",
            ]),
        ),
        Cause::Clock => (
            "This computer's clock is out of step with Microsoft's",
            "Xbox sign-in tokens and secure connections depend on the time. A clock that is several minutes wrong makes them fail in confusing ways.",
            steps(&[
                "Open the date and time settings, turn on 'Set time automatically' and 'Set time zone automatically', and press 'Sync now'",
                "Run this check again",
            ]),
        ),
        Cause::ServiceSide => (
            "Microsoft's service reported a problem",
            "The servers answered, but with a server error or a rate limit. This is on Microsoft's side or the result of too many recent attempts, not a network filter.",
            steps(&[
                "Wait a few minutes (an hour if rate limited) and try again",
                "Check Xbox service status at support.xbox.com/xbox-live-status",
            ]),
        ),
    };

    Overall {
        cause,
        headline: headline.to_string(),
        meaning: meaning.to_string(),
        steps,
        exit_code: match level {
            Level::Ok => 0,
            Level::Warn => 1,
            Level::Problem => 2,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(check_issuer: bool) -> Target {
        Target {
            name: "Xbox Live".into(),
            url: "https://user.auth.xboxlive.com/user/authenticate".into(),
            post_json: Some("{}".into()),
            expect_domains: vec!["xboxlive.com".into()],
            check_issuer,
            required: true,
        }
    }

    fn answer(status: u16, host: &str, content_type: &str, body: &str) -> HttpAnswer {
        HttpAnswer {
            status,
            final_host: host.into(),
            content_type: Some(content_type.into()),
            body: body.into(),
            cert_issuer: Some("C=US, O=Microsoft Corporation, CN=Microsoft Azure RSA TLS Issuing CA 04".into()),
            ..HttpAnswer::default()
        }
    }

    fn observe(http: Option<Result<HttpAnswer, HttpFailure>>) -> Observation {
        Observation {
            host: "user.auth.xboxlive.com".into(),
            port: 443,
            dns: Ok(vec!["20.190.0.1".parse().unwrap()]),
            tcp: Some(Ok(12)),
            http,
        }
    }

    const BLOCK_PAGE: &str =
        "<!doctype html><html><head><title>Site Blocked</title></head><body>Blocked by filter</body></html>";

    #[test]
    fn the_bug_report_scenario_is_interception() {
        let a = assess(
            &target(true),
            &observe(Some(Ok(answer(200, "user.auth.xboxlive.com", "text/html", BLOCK_PAGE)))),
        );
        assert_eq!(a.level, Level::Problem);
        assert_eq!(a.cause, Cause::Intercepted);
        assert!(a.headline.contains("web page"), "{}", a.headline);
        assert!(a.evidence.iter().any(|e| e.contains("Site Blocked")));
        assert!(a.evidence.iter().any(|e| e.contains("blocking")));
    }

    #[test]
    fn a_json_error_from_xbox_is_a_healthy_answer() {
        for status in [400, 401, 403] {
            let a = assess(
                &target(true),
                &observe(Some(Ok(answer(
                    status,
                    "user.auth.xboxlive.com",
                    "application/json",
                    r#"{"Identity":"0","XErr":2148916238}"#,
                )))),
            );
            assert_eq!((a.level, a.cause), (Level::Ok, Cause::None), "status {status}");
        }
        // an empty body with an error status is how the service rejects a bad ticket, too
        let a = assess(
            &target(true),
            &observe(Some(Ok(answer(400, "user.auth.xboxlive.com", "application/json", "")))),
        );
        assert_eq!(a.level, Level::Ok);
    }

    #[test]
    fn a_page_from_another_site_is_interception_whatever_the_status() {
        let a = assess(
            &target(true),
            &observe(Some(Ok(answer(403, "blocked.school.example", "text/html", BLOCK_PAGE)))),
        );
        assert_eq!((a.level, a.cause), (Level::Problem, Cause::Intercepted));

        let a = assess(
            &target(true),
            &observe(Some(Ok(answer(200, "10.1.1.1", "text/plain", "login required")))),
        );
        assert_eq!((a.level, a.cause), (Level::Problem, Cause::Intercepted));
    }

    #[test]
    fn an_html_error_from_the_right_host_is_only_a_warning() {
        let a = assess(
            &target(true),
            &observe(Some(Ok(answer(
                503,
                "user.auth.xboxlive.com",
                "text/html",
                "<html><head><title>Service Unavailable</title></head></html>",
            )))),
        );
        assert_eq!(a.level, Level::Warn);
    }

    #[test]
    fn a_foreign_certificate_is_a_tls_warning_even_with_a_genuine_looking_answer() {
        let mut ans = answer(401, "user.auth.xboxlive.com", "application/json", "{}");
        ans.cert_issuer = Some("CN=FortiGate CA, O=Fortinet".into());
        let a = assess(&target(true), &observe(Some(Ok(ans.clone()))));
        assert_eq!((a.level, a.cause), (Level::Warn, Cause::Tls));
        assert!(a.evidence.iter().any(|e| e.contains("FortiGate")));

        // not asked to check (the Mojang download servers use other authorities)
        let a = assess(&target(false), &observe(Some(Ok(ans))));
        assert_eq!(a.level, Level::Ok);
    }

    #[test]
    fn server_errors_and_rate_limits_are_the_services_side() {
        for (status, word) in [(500, "error"), (503, "error"), (429, "rate limiting")] {
            let a = assess(
                &target(true),
                &observe(Some(Ok(answer(status, "user.auth.xboxlive.com", "application/json", "{}")))),
            );
            assert_eq!((a.level, a.cause), (Level::Warn, Cause::ServiceSide), "{status}");
            assert!(a.headline.contains(word), "{}", a.headline);
        }
    }

    #[test]
    fn failures_are_told_apart() {
        let dns = Observation {
            host: "user.auth.xboxlive.com".into(),
            port: 443,
            dns: Err("no such host".into()),
            tcp: None,
            http: None,
        };
        assert_eq!(assess(&target(true), &dns).cause, Cause::Dns);

        // the request was tried anyway and failed too
        let dns_then_http = Observation {
            http: Some(Err(HttpFailure {
                kind: FailureKind::Other,
                text: "dns error: no such host".into(),
            })),
            ..dns.clone()
        };
        assert_eq!(assess(&target(true), &dns_then_http).cause, Cause::Dns);

        // a proxy answered although the direct lookup and connection failed: that is fine
        let proxied = Observation {
            http: Some(Ok(answer(401, "user.auth.xboxlive.com", "application/json", "{}"))),
            tcp: Some(Err("timed out".into())),
            ..dns.clone()
        };
        assert_eq!(assess(&target(true), &proxied).level, Level::Ok);

        let tcp = Observation {
            tcp: Some(Err("timed out".into())),
            dns: Ok(vec!["20.190.0.1".parse().unwrap()]),
            ..dns.clone()
        };
        assert_eq!(assess(&target(true), &tcp).cause, Cause::Unreachable);

        let cert = observe(Some(Err(HttpFailure {
            kind: classify_failure("invalid peer certificate: UnknownIssuer"),
            text: "invalid peer certificate: UnknownIssuer".into(),
        })));
        assert_eq!(assess(&target(true), &cert).cause, Cause::Tls);

        assert_eq!(classify_failure("received fatal alert: HandshakeFailure"), FailureKind::Handshake);
        assert_eq!(classify_failure("operation timed out"), FailureKind::Timeout);
        assert_eq!(classify_failure("Connection refused (os error 10061)"), FailureKind::Refused);
        assert_eq!(classify_failure("something odd"), FailureKind::Other);
    }

    #[test]
    fn local_addresses_are_recognised() {
        for ip in ["127.0.0.1", "0.0.0.0", "10.1.2.3", "192.168.1.1", "172.16.0.9", "169.254.1.1", "100.64.0.1", "::1", "fd00::1", "fe80::1"] {
            assert!(is_local_address(&ip.parse().unwrap()), "{ip}");
        }
        for ip in ["20.190.159.0", "52.96.0.1", "100.63.0.1", "8.8.8.8", "2603:1026::1"] {
            assert!(!is_local_address(&ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn issuers_are_judged_by_name() {
        assert!(issuer_is_expected("O=Microsoft Corporation, CN=Microsoft Azure TLS Issuing CA 01"));
        assert!(issuer_is_expected("C=US, O=DigiCert Inc, CN=DigiCert Global Root G2"));
        assert!(!issuer_is_expected("CN=Zscaler Root CA"));
        assert!(!issuer_is_expected("O=Lightspeed Systems"));
    }

    fn ok_assessment(required: bool) -> Assessment {
        Assessment {
            name: "x".into(),
            required,
            level: Level::Ok,
            cause: Cause::None,
            headline: String::new(),
            evidence: vec![],
        }
    }

    #[test]
    fn the_worst_required_result_decides_and_exit_codes_follow() {
        let intercepted = assess(
            &target(true),
            &observe(Some(Ok(answer(200, "user.auth.xboxlive.com", "text/html", BLOCK_PAGE)))),
        );
        let overall = summarize(&[ok_assessment(true), intercepted.clone()], None);
        assert_eq!(overall.cause, Cause::Intercepted);
        assert_eq!(overall.exit_code, 2);
        let text = format!("{} {} {}", overall.headline, overall.meaning, overall.steps.join(" "));
        assert!(text.contains("administrator"));
        assert!(text.contains("does not try to get around"));
        assert!(!text.to_lowercase().contains("hotspot"));
        assert!(!text.to_lowercase().contains("vpn to bypass"));

        // a problem on a target that sign-in does not need does not decide
        let mut optional = intercepted;
        optional.required = false;
        let overall = summarize(&[ok_assessment(true), optional], None);
        assert_eq!((overall.cause, overall.exit_code), (Cause::None, 0));
    }

    #[test]
    fn interception_outranks_the_other_causes() {
        let mk_a = |level, cause| Assessment { level, cause, ..ok_assessment(true) };
        let overall = summarize(
            &[mk_a(Level::Problem, Cause::Unreachable), mk_a(Level::Problem, Cause::Intercepted), mk_a(Level::Problem, Cause::Dns)],
            None,
        );
        assert_eq!(overall.cause, Cause::Intercepted);
    }

    #[test]
    fn a_wrong_clock_is_reported_when_nothing_else_is() {
        let overall = summarize(&[ok_assessment(true)], Some(1_200));
        assert_eq!((overall.cause, overall.exit_code), (Cause::Clock, 1));
        let overall = summarize(&[ok_assessment(true)], Some(-299));
        assert_eq!(overall.cause, Cause::None);
    }
}
