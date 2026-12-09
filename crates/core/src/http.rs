use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE, USER_AGENT};
use reqwest::{redirect::Policy, Client, Proxy, Response};
use serde::de::DeserializeOwned;
use serde_json::Value;
use thiserror::Error;
use tokio::net::lookup_host;
use url::Url;

pub const DEFAULT_USER_AGENT: &str = "Faro/0.2 (+https://github.com/KKKKhazix/AIHOT-inspired)";
pub const DEFAULT_MAX_BYTES: usize = 10 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum HttpGuardError {
    #[error("blocked restricted IP {ip} for host {host}")]
    SsrfBlocked { host: String, ip: IpAddr },
    #[error("unsupported URL: {0}")]
    InvalidUrl(String),
    #[error("response exceeded {0} bytes")]
    ResponseTooLarge(usize),
}

pub fn is_restricted_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_restricted_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_restricted_v4(mapped);
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_unique_local_v6(v6)
                || is_unicast_link_local_v6(v6)
        }
    }
}

fn is_restricted_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || o[0] == 0
        || (o[0] == 100 && (64..=127).contains(&o[1])) // CGNAT 100.64.0.0/10
        || (o[0] == 192 && o[1] == 0 && (o[2] == 0 || o[2] == 2))
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
        || (o[0] == 198 && o[1] == 51 && o[2] == 100)
        || (o[0] == 203 && o[1] == 0 && o[2] == 113)
}

fn is_unique_local_v6(v6: Ipv6Addr) -> bool {
    (v6.segments()[0] & 0xfe00) == 0xfc00
}

fn is_unicast_link_local_v6(v6: Ipv6Addr) -> bool {
    (v6.segments()[0] & 0xffc0) == 0xfe80
}

pub fn assert_public_ip_literal(raw_url: &str, allow_private: bool) -> Result<Url> {
    let parsed = Url::parse(raw_url).map_err(|_| HttpGuardError::InvalidUrl(raw_url.to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(HttpGuardError::InvalidUrl(raw_url.to_string()).into());
    }
    if allow_private {
        return Ok(parsed);
    }
    let host = parsed.host_str().unwrap_or_default().trim_matches(|c| c == '[' || c == ']');
    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_restricted_ip(ip) {
            return Err(HttpGuardError::SsrfBlocked {
                host: host.to_string(),
                ip,
            }
            .into());
        }
    }
    Ok(parsed)
}

async fn assert_public_url(raw_url: &str, allow_private: bool) -> Result<Url> {
    let parsed = assert_public_ip_literal(raw_url, allow_private)?;
    if allow_private {
        return Ok(parsed);
    }
    let host = parsed.host_str().unwrap_or_default().trim_matches(|c| c == '[' || c == ']');
    if host.parse::<IpAddr>().is_ok() {
        return Ok(parsed);
    }
    let port = parsed.port_or_known_default().unwrap_or(443);
    let addrs = lookup_host((host, port))
        .await
        .with_context(|| format!("DNS lookup failed for {host}"))?;
    let mut found = false;
    for sock in addrs {
        found = true;
        if is_restricted_ip(sock.ip()) {
            return Err(HttpGuardError::SsrfBlocked {
                host: host.to_string(),
                ip: sock.ip(),
            }
            .into());
        }
    }
    if !found {
        return Err(anyhow!("no IP resolved for {host}"));
    }
    Ok(parsed)
}

#[derive(Clone)]
pub struct HttpClient {
    client: Client,
    timeout: Duration,
    max_bytes: usize,
    proxy_url: Option<String>,
    allow_private: bool,
}

impl HttpClient {
    pub fn new(timeout_secs: u64, proxy_url: Option<&str>, allow_private: bool) -> Result<Self> {
        let mut builder = Client::builder()
            .timeout(Duration::from_secs(timeout_secs.max(5)))
            .connect_timeout(Duration::from_secs(10))
            .redirect(Policy::none());

        let clean_proxy = proxy_url
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(p) = &clean_proxy {
            builder = builder.proxy(Proxy::all(p).with_context(|| format!("invalid proxy URL {p}"))?);
        }
        let client = builder.build().context("failed to build reqwest client")?;
        Ok(Self {
            client,
            timeout: Duration::from_secs(timeout_secs.max(5)),
            max_bytes: DEFAULT_MAX_BYTES,
            proxy_url: clean_proxy,
            allow_private,
        })
    }

    pub async fn get_text(&self, raw_url: &str, extra_headers: &[(&str, &str)]) -> Result<String> {
        let resp = self.get_response(raw_url, extra_headers, None).await?;
        let status = resp.status();
        if !status.is_success() {
            let url = resp.url().clone();
            let body = self.read_text(resp).await.unwrap_or_default();
            let preview: String = body.chars().take(240).collect();
            return Err(anyhow!("HTTP {} from {}: {}", status.as_u16(), url, preview));
        }
        self.read_text(resp).await
    }

    pub(crate) async fn get_response(
        &self,
        raw_url: &str,
        extra_headers: &[(&str, &str)],
        timeout_seconds: Option<u64>,
    ) -> Result<Response> {
        let mut current_url = raw_url.to_string();
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
        for (k, v) in extra_headers {
            let name = HeaderName::from_bytes(k.as_bytes())?;
            let val = HeaderValue::from_str(v)?;
            headers.insert(name, val);
        }

        for _hop in 0..=5 {
            if self.proxy_url.is_none() {
                assert_public_url(&current_url, self.allow_private).await?;
            } else {
                assert_public_ip_literal(&current_url, true)?;
            }

            let resp = self
                .client
                .get(&current_url)
                .headers(headers.clone())
                .timeout(timeout_seconds.map_or(self.timeout, |secs| Duration::from_secs(secs.max(1))))
                .send()
                .await
                .with_context(|| format!("request failed for {current_url}"))?;

            let status = resp.status();
            if status.is_redirection() {
                let loc = resp
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| anyhow!("redirect without location header"))?;
                let base = Url::parse(&current_url)?;
                current_url = base.join(loc)?.to_string();
                continue;
            }
            return Ok(resp);
        }
        Err(anyhow!("too many redirects for {raw_url}"))
    }

    pub(crate) async fn read_text(&self, mut resp: Response) -> Result<String> {
        let mut bytes = Vec::new();
        while let Some(chunk) = resp.chunk().await? {
            if chunk.len() > self.max_bytes - bytes.len() {
                return Err(HttpGuardError::ResponseTooLarge(self.max_bytes).into());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub async fn get_json<T: DeserializeOwned>(&self, raw_url: &str, extra_headers: &[(&str, &str)]) -> Result<T> {
        let mut headers = vec![("accept", "application/json")];
        headers.extend_from_slice(extra_headers);
        let text = self.get_text(raw_url, &headers).await?;
        serde_json::from_str::<T>(&text).with_context(|| format!("invalid JSON from {raw_url}"))
    }

    pub async fn get_json_with_fallbacks<T: DeserializeOwned>(
        &self,
        urls: &[String],
        extra_headers: &[(&str, &str)],
    ) -> Result<(String, T)> {
        let mut errs = Vec::new();
        for u in urls {
            match self.get_json::<T>(u, extra_headers).await {
                Ok(v) => return Ok((u.clone(), v)),
                Err(e) => errs.push(format!("{u}: {e}")),
            }
        }
        Err(anyhow!("all URLs failed: {}", errs.join(" | ")))
    }

    pub async fn post_json(&self, raw_url: &str, payload: &Value, extra_headers: &[(&str, &str)], timeout_override_secs: Option<u64>) -> Result<Value> {
        if self.proxy_url.is_none() {
            assert_public_url(raw_url, self.allow_private).await?;
        } else {
            assert_public_ip_literal(raw_url, true)?;
        }
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
        for (k, v) in extra_headers {
            let name = HeaderName::from_bytes(k.as_bytes())?;
            let val = HeaderValue::from_str(v)?;
            headers.insert(name, val);
        }
        let resp = self
            .client
            .post(raw_url)
            .headers(headers)
            .json(payload)
            .timeout(Duration::from_secs(timeout_override_secs.unwrap_or(self.timeout.as_secs())))
            .send()
            .await
            .with_context(|| format!("POST failed for {raw_url}"))?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let preview: String = text.chars().take(240).collect();
            return Err(anyhow!("HTTP {} from {}: {}", status.as_u16(), raw_url, preview));
        }
        serde_json::from_str(&text).with_context(|| format!("invalid JSON response from {raw_url}"))
    }
}
