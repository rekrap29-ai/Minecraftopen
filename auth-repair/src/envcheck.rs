//! Looks for local settings that can redirect or block the sign-in servers
//!
//! Everything here only reads. Nothing is changed, and nothing is sent anywhere

/// Domains whose entries in a hosts file would stop sign-in from reaching Microsoft
pub const WATCHED_DOMAINS: &[&str] = &[
    "xboxlive.com",
    "microsoftonline.com",
    "live.com",
    "minecraftservices.com",
    "minecraft.net",
    "mojang.com",
];

/// Active (not commented out) hosts-file lines that mention a watched domain
#[must_use]
pub fn hosts_entries(hosts_file: &str) -> Vec<String> {
    hosts_file
        .lines()
        .map(|line| line.split('#').next().unwrap_or("").trim())
        .filter(|line| !line.is_empty())
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            WATCHED_DOMAINS.iter().any(|d| lower.contains(d))
        })
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

/// `http://user:secret@proxy:8080` -> `http://proxy:8080`
#[must_use]
pub fn redact_proxy(value: &str) -> String {
    let Some((scheme, rest)) = value.split_once("://") else {
        return value.rsplit('@').next().unwrap_or(value).to_string();
    };
    let (authority, tail) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{scheme}://{host}{tail}")
}

/// Proxy settings given through environment variables, passwords removed
#[must_use]
pub fn proxy_lines(vars: &[(String, String)]) -> Vec<String> {
    const NAMES: [&str; 4] = ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY", "NO_PROXY"];
    let mut out: Vec<String> = vars
        .iter()
        .filter(|(name, value)| {
            !value.is_empty() && NAMES.iter().any(|n| n.eq_ignore_ascii_case(name))
        })
        .map(|(name, value)| format!("{name} = {}", redact_proxy(value)))
        .collect();
    out.sort();
    out
}

/// Where Windows keeps the hosts file
#[must_use]
pub fn hosts_path() -> Option<std::path::PathBuf> {
    let root = std::env::var_os("SystemRoot")?;
    Some(std::path::PathBuf::from(root).join(r"System32\drivers\etc\hosts"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_active_matching_hosts_lines_are_reported() {
        let hosts = "# Copyright\n127.0.0.1 localhost\n0.0.0.0   user.auth.xboxlive.com   # blocked\n#127.0.0.1 login.live.com\n\n::1  api.minecraftservices.com\n10.0.0.5 printer.example\n";
        assert_eq!(
            hosts_entries(hosts),
            ["0.0.0.0 user.auth.xboxlive.com", "::1 api.minecraftservices.com"]
        );
    }

    #[test]
    fn proxy_passwords_never_reach_the_report() {
        assert_eq!(redact_proxy("http://user:secret@proxy.example:8080"), "http://proxy.example:8080");
        assert_eq!(redact_proxy("http://proxy.example:8080/path"), "http://proxy.example:8080/path");
        assert_eq!(redact_proxy("user:secret@proxy.example:8080"), "proxy.example:8080");
        assert_eq!(redact_proxy("localhost,.corp"), "localhost,.corp");

        let vars = vec![
            ("https_proxy".to_string(), "http://u:p@px:3128".to_string()),
            ("PATH".to_string(), "/bin".to_string()),
            ("NO_PROXY".to_string(), String::new()),
        ];
        assert_eq!(proxy_lines(&vars), ["https_proxy = http://px:3128"]);
    }
}
