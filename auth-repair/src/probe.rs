//! The only part that touches the network
//!
//! It asks each sign-in server one question with a made-up credential and writes down
//! what comes back: the DNS answer, the TCP connection, the certificate and the HTTP
//! answer. It uses the same TLS stack and system resolver as the OneClient launcher,
//! so it sees what the launcher sees

use std::error::Error as _;
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::verdict::{
    FailureKind, HttpAnswer, HttpFailure, Observation, Target, classify_failure,
};

const TCP_TIMEOUT: Duration = Duration::from_secs(8);

/// Enough of a page to recognise it. A filter's page is never megabytes
const BODY_LIMIT: usize = 64 * 1024;

/// Headers Microsoft's front doors add to their answers
const MICROSOFT_HEADERS: [&str; 6] = [
    "x-msedge-ref",
    "x-azure-ref",
    "ms-cv",
    "x-ms-request-id",
    "x-xblcorrelationid",
    "x-ms-ests-server",
];

pub fn build_client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(25))
        .tls_backend_rustls()
        .tls_info(true)
        .user_agent(format!(
            "OneClientAuthRepair/{} (diagnostic; sends no credentials)",
            env!("CARGO_PKG_VERSION")
        ))
        .no_hickory_dns()
        .build()
}

#[must_use]
pub fn observe(
    runtime: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    target: &Target,
) -> Observation {
    let Ok(url) = reqwest::Url::parse(&target.url) else {
        return Observation {
            host: target.url.clone(),
            port: 0,
            dns: Err("not a valid address".to_string()),
            tcp: None,
            http: Some(Err(HttpFailure {
                kind: FailureKind::Other,
                text: format!("{} is not a valid address", target.url),
            })),
        };
    };
    let host = url.host_str().unwrap_or_default().to_string();
    let port = url.port_or_known_default().unwrap_or(443);

    let resolved: Result<Vec<SocketAddr>, String> = (host.as_str(), port)
        .to_socket_addrs()
        .map(Iterator::collect)
        .map_err(|err| err.to_string());
    let dns: Result<Vec<IpAddr>, String> = match &resolved {
        Ok(addrs) if addrs.is_empty() => Err("no addresses returned".to_string()),
        Ok(addrs) => {
            let mut ips: Vec<IpAddr> = addrs.iter().map(SocketAddr::ip).collect();
            ips.dedup();
            Ok(ips)
        }
        Err(err) => Err(err.clone()),
    };

    let tcp = resolved.ok().filter(|a| !a.is_empty()).map(|addrs| {
        let mut last = "no address".to_string();
        for addr in &addrs {
            let started = Instant::now();
            match TcpStream::connect_timeout(addr, TCP_TIMEOUT) {
                Ok(_) => return Ok(started.elapsed().as_millis()),
                Err(err) => last = format!("{addr}: {err}"),
            }
        }
        Err(last)
    });

    // Always tried: through a proxy it can work where the direct steps above fail
    let http = Some(runtime.block_on(fetch(client, target)));

    Observation {
        host,
        port,
        dns,
        tcp,
        http,
    }
}

async fn fetch(client: &reqwest::Client, target: &Target) -> Result<HttpAnswer, HttpFailure> {
    let mut request = match &target.post_json {
        Some(body) => client
            .post(&target.url)
            .header("Content-Type", "application/json")
            .header("x-xbl-contract-version", "1")
            .body(body.clone()),
        None => client.get(&target.url),
    };
    request = request.header("Accept", "application/json");

    let mut response = request.send().await.map_err(|err| failure(&err))?;

    let status = response.status().as_u16();
    let final_host = response
        .url()
        .host_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned)
    };
    let content_type = header("content-type");
    let date_header = header("date");
    let server_header = header("server");
    let via_header = header("via");
    let microsoft_headers: Vec<String> = MICROSOFT_HEADERS
        .iter()
        .filter(|name| response.headers().contains_key(**name))
        .map(|name| (*name).to_string())
        .collect();
    let (cert_issuer, cert_subject) = response
        .extensions()
        .get::<reqwest::tls::TlsInfo>()
        .and_then(|info| info.peer_certificate())
        .map_or((None, None), parse_certificate);

    let mut bytes: Vec<u8> = Vec::new();
    while bytes.len() < BODY_LIMIT {
        match response.chunk().await {
            Ok(Some(chunk)) => bytes.extend_from_slice(&chunk),
            Ok(None) | Err(_) => break,
        }
    }

    Ok(HttpAnswer {
        status,
        final_host,
        content_type,
        body: String::from_utf8_lossy(&bytes).into_owned(),
        date_header,
        cert_issuer,
        cert_subject,
        microsoft_headers,
        server_header,
        via_header,
    })
}

fn failure(err: &reqwest::Error) -> HttpFailure {
    // reqwest's own text names only the address. The cause is further down the chain
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(inner) = source {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        source = inner.source();
    }
    let kind = if err.is_timeout() {
        FailureKind::Timeout
    } else {
        classify_failure(&text)
    };
    HttpFailure { kind, text }
}

fn parse_certificate(der: &[u8]) -> (Option<String>, Option<String>) {
    use x509_parser::prelude::*;

    match parse_x509_certificate(der) {
        Ok((_, cert)) => (
            Some(cert.issuer().to_string()),
            Some(cert.subject().to_string()),
        ),
        Err(_) => (None, None),
    }
}
