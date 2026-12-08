//! Tells a genuine sign-in answer from a page that something else put in its place
//!
//! A deliberate copy of `packages/oneclient_auth/src/response_kind.rs` in the launcher
//! (same rules, so the launcher and this tool always agree). This project builds on its
//! own and shares no source with the launcher
//!
//! The Microsoft, Xbox and Minecraft sign-in endpoints answer in JSON, errors included
//! A web filter, captive portal or proxy answers in HTML, often with a plain `200 OK`
//! This module only inspects text: no network, no extra dependencies

/// What a response body looks like
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    Json,
    Html,
    Empty,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyFacts {
    pub kind: BodyKind,
    /// The `<title>` of an HTML page, whitespace collapsed and shortened
    pub page_title: Option<String>,
    /// The page talks about blocking or filtering a hint and never proof
    pub mentions_blocking: bool,
}

/// Enough to see the head of any real page without reading a whole download
const SCAN_LIMIT: usize = 64 * 1024;

const TITLE_LIMIT: usize = 120;

/// Words block pages use. Matched against the lower-cased page. Only ever a hint.
const BLOCK_WORDS: &[&str] = &[
    "blocked",
    "access denied",
    "web filter",
    "content filter",
    "not allowed",
    "firewall",
    "security policy",
    "acceptable use",
    "captive",
    "securly",
    "goguardian",
    "lightspeed",
    "fortiguard",
    "sophos",
    "zscaler",
    "netskope",
    "umbrella",
    "forcepoint",
    "websense",
    "smoothwall",
    "barracuda",
    "bluecoat",
    "contentkeeper",
    "linewize",
    "iboss",
];

const HTML_MARKERS: &[&str] = &[
    "<head", "<body", "<title", "<meta", "<script", "<form", "<div", "<style",
];

#[must_use]
pub fn inspect_body(body: &str, content_type: Option<&str>) -> BodyFacts {
    let trimmed = body.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let Some(&first) = trimmed.as_bytes().first() else {
        return BodyFacts {
            kind: BodyKind::Empty,
            page_title: None,
            mentions_blocking: false,
        };
    };

    if first == b'{' || first == b'[' {
        return BodyFacts {
            kind: BodyKind::Json,
            page_title: None,
            mentions_blocking: false,
        };
    }

    let head = head_of(trimmed, SCAN_LIMIT);
    // ASCII-only lower-casing keeps every byte offset, so offsets found in `lower`
    // are valid in `head`
    let lower = head.to_ascii_lowercase();

    let declared_html = content_type.is_some_and(|ct| ct.to_ascii_lowercase().contains("html"));
    let looks_html = lower.starts_with("<!doctype html")
        || lower.starts_with("<html")
        || (first == b'<' && HTML_MARKERS.iter().any(|tag| lower.contains(tag)));

    if !(looks_html || declared_html) {
        return BodyFacts {
            kind: BodyKind::Text,
            page_title: None,
            mentions_blocking: false,
        };
    }

    BodyFacts {
        kind: BodyKind::Html,
        page_title: page_title(head, &lower),
        mentions_blocking: BLOCK_WORDS.iter().any(|word| lower.contains(word)),
    }
}

/// `host` is `domain` or a subdomain of it
#[must_use]
pub fn host_is_expected(host: &str, domains: &[&str]) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    domains.iter().any(|domain| {
        host == *domain
            || host
                .strip_suffix(domain)
                .is_some_and(|rest| rest.ends_with('.'))
    })
}

/// Shortened to `limit` characters with an ellipsis, on a character boundary
#[must_use]
pub fn shorten(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push_str("...");
    out
}

fn head_of(text: &str, limit: usize) -> &str {
    if text.len() <= limit {
        return text;
    }
    let mut end = limit;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn page_title(original: &str, lower: &str) -> Option<String> {
    let start = lower.find("<title")?;
    let open_end = start + lower[start..].find('>')? + 1;
    let close = open_end + lower[open_end..].find("</title")?;
    let collapsed = original[open_end..close]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!collapsed.is_empty()).then(|| shorten(&collapsed, TITLE_LIMIT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_objects_and_arrays_are_json() {
        assert_eq!(inspect_body(r#"{"Token":"x"}"#, None).kind, BodyKind::Json);
        assert_eq!(inspect_body("  \n[1,2]", None).kind, BodyKind::Json);
        // a byte order mark in front of real JSON is still JSON
        assert_eq!(inspect_body("\u{feff}{\"a\":1}", None).kind, BodyKind::Json);
    }

    #[test]
    fn json_wins_over_a_wrong_content_type() {
        let facts = inspect_body(r#"{"error":"invalid_grant"}"#, Some("text/html"));
        assert_eq!(facts.kind, BodyKind::Json);
    }

    #[test]
    fn the_page_from_the_bug_report_is_html() {
        let body = "<!doctype html>\n<html><head><title>Site Blocked</title></head><body>Blocked</body></html>";
        let facts = inspect_body(body, Some("text/html; charset=utf-8"));
        assert_eq!(facts.kind, BodyKind::Html);
        assert_eq!(facts.page_title.as_deref(), Some("Site Blocked"));
        assert!(facts.mentions_blocking);
    }

    #[test]
    fn html_is_found_without_a_doctype_or_content_type() {
        assert_eq!(inspect_body("<HTML><BODY>hi</BODY></HTML>", None).kind, BodyKind::Html);
        assert_eq!(inspect_body("<div>hello</div>", None).kind, BodyKind::Html);
        assert_eq!(inspect_body("plain words", Some("text/html")).kind, BodyKind::Html);
    }

    #[test]
    fn xml_and_plain_text_are_not_html() {
        assert_eq!(inspect_body("<?xml version=\"1.0\"?><Error/>", None).kind, BodyKind::Text);
        assert_eq!(inspect_body("Bad Gateway", Some("text/plain")).kind, BodyKind::Text);
    }

    #[test]
    fn nothing_is_empty() {
        assert_eq!(inspect_body("", None).kind, BodyKind::Empty);
        assert_eq!(inspect_body(" \r\n\t ", None).kind, BodyKind::Empty);
    }

    #[test]
    fn a_page_that_does_not_mention_blocking_is_not_flagged() {
        let facts = inspect_body("<html><head><title>Welcome</title></head></html>", None);
        assert_eq!(facts.kind, BodyKind::Html);
        assert!(!facts.mentions_blocking);
    }

    #[test]
    fn titles_are_collapsed_trimmed_and_shortened() {
        let facts = inspect_body("<html><title>\n  Access   Denied \n</title></html>", None);
        assert_eq!(facts.page_title.as_deref(), Some("Access Denied"));

        let long = format!("<html><title>{}</title></html>", "x".repeat(500));
        let title = inspect_body(&long, None).page_title.unwrap();
        assert_eq!(title.chars().count(), TITLE_LIMIT + 3);
        assert!(title.ends_with("..."));

        assert_eq!(inspect_body("<html><title> </title></html>", None).page_title, None);
        assert_eq!(inspect_body("<html><title>unterminated", None).page_title, None);
    }

    #[test]
    fn multibyte_text_never_splits_a_character() {
        let body = format!("<html><title>Страница заблокирована</title>{}</html>", "é".repeat(SCAN_LIMIT));
        let facts = inspect_body(&body, None);
        assert_eq!(facts.page_title.as_deref(), Some("Страница заблокирована"));
        assert_eq!(shorten("héllo wörld", 5), "héllo...");
        assert_eq!(shorten("short", 50), "short");
    }

    #[test]
    fn hosts_are_matched_on_whole_labels() {
        let xbox = ["xboxlive.com"];
        assert!(host_is_expected("user.auth.xboxlive.com", &xbox));
        assert!(host_is_expected("XSTS.auth.xboxlive.com.", &xbox));
        assert!(host_is_expected("xboxlive.com", &xbox));
        assert!(!host_is_expected("notxboxlive.com", &xbox));
        assert!(!host_is_expected("xboxlive.com.evil.example", &xbox));
        assert!(!host_is_expected("blocked.school.example", &xbox));
    }
}
