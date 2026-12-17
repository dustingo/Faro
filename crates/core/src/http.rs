use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use reqwest::dns::{Name, Resolve, Resolving};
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
    let parsed =
        Url::parse(raw_url).map_err(|_| HttpGuardError::InvalidUrl(raw_url.to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(HttpGuardError::InvalidUrl(raw_url.to_string()).into());
    }
    if allow_private {
        return Ok(parsed);
    }
    let host = parsed
        .host_str()
        .unwrap_or_default()
        .trim_matches(|c| c == '[' || c == ']');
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

struct PublicDns;

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addrs = lookup_host((name.as_str(), 0)).await?.collect::<Vec<_>>();
            if let Some(addr) = addrs.iter().find(|addr| is_restricted_ip(addr.ip())) {
                return Err(HttpGuardError::SsrfBlocked {
                    host: name.as_str().to_owned(),
                    ip: addr.ip(),
                }
                .into());
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

fn strip_redirect_credentials(headers: &mut HeaderMap, from: &Url, to: &Url) {
    if from.origin() != to.origin() {
        let accept = headers.get(ACCEPT).cloned();
        headers.clear();
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
        if let Some(accept) = accept {
            headers.insert(ACCEPT, accept);
        }
    }
}

type ClientPoolKey = (u64, Option<String>, bool);

fn cached_reqwest_client(
    timeout_secs: u64,
    clean_proxy: Option<&str>,
    allow_private: bool,
) -> Result<Client> {
    static POOL: OnceLock<Mutex<HashMap<ClientPoolKey, Client>>> = OnceLock::new();
    let timeout_clamped = timeout_secs.max(5);
    let key: ClientPoolKey = (timeout_clamped, clean_proxy.map(str::to_string), allow_private);
    if let Ok(guard) = POOL.get_or_init(Default::default).lock() {
        if let Some(client) = guard.get(&key) {
            return Ok(client.clone());
        }
    }

    let mut builder = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(timeout_clamped))
        .connect_timeout(Duration::from_secs(10))
        .redirect(Policy::none());

    if let Some(p) = clean_proxy {
        builder = builder.proxy(Proxy::all(p).context("invalid egress proxy URL")?);
    } else if !allow_private {
        builder = builder.dns_resolver(Arc::new(PublicDns));
    }
    let client = builder.build().context("failed to build reqwest client")?;

    if let Ok(mut guard) = POOL.get_or_init(Default::default).lock() {
        if guard.len() >= 8 {
            guard.clear();
        }
        guard.insert(key, client.clone());
    }
    Ok(client)
}

#[derive(Clone)]
pub struct HttpClient {
    client: Client,
    timeout: Duration,
    max_bytes: usize,
    uses_proxy: bool,
    proxy_filters_destinations: bool,
    allow_private: bool,
}

impl HttpClient {
    pub fn new(timeout_secs: u64, proxy_url: Option<&str>, allow_private: bool) -> Result<Self> {
        Self::with_proxy_policy(timeout_secs, proxy_url, allow_private, false)
    }

    pub fn with_proxy_policy(
        timeout_secs: u64,
        proxy_url: Option<&str>,
        allow_private: bool,
        proxy_filters_destinations: bool,
    ) -> Result<Self> {
        let clean_proxy = proxy_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let client = cached_reqwest_client(timeout_secs, clean_proxy.as_deref(), allow_private)?;
        Ok(Self {
            client,
            timeout: Duration::from_secs(timeout_secs.max(5)),
            max_bytes: DEFAULT_MAX_BYTES,
            uses_proxy: clean_proxy.is_some(),
            proxy_filters_destinations,
            allow_private,
        })
    }

    fn checked_url(&self, raw_url: &str) -> Result<Url> {
        let url = assert_public_ip_literal(raw_url, self.allow_private)?;
        if !url.username().is_empty() || url.password().is_some() {
            return Err(anyhow!("credentials in HTTP URLs are unsupported"));
        }
        if self.uses_proxy
            && !self.allow_private
            && !self.proxy_filters_destinations
            && matches!(url.host(), Some(url::Host::Domain(_)))
        {
            return Err(anyhow!(
                "出口代理负责域名解析。请先在代理端阻止私网目标，再启用「代理限制私网目标」"
            ));
        }
        Ok(url)
    }

    pub async fn get_text(&self, raw_url: &str, extra_headers: &[(&str, &str)]) -> Result<String> {
        let resp = self.get_response(raw_url, extra_headers, None).await?;
        let status = resp.status();
        if !status.is_success() {
            let url = resp.url().clone();
            let body = self.read_text(resp).await.unwrap_or_default();
            let preview: String = body.chars().take(240).collect();
            return Err(anyhow!(
                "HTTP {} from {}: {}",
                status.as_u16(),
                url,
                preview
            ));
        }
        self.read_text(resp).await
    }

    pub(crate) async fn get_response(
        &self,
        raw_url: &str,
        extra_headers: &[(&str, &str)],
        timeout_seconds: Option<u64>,
    ) -> Result<Response> {
        let mut current_url = self.checked_url(raw_url)?;
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
        for (k, v) in extra_headers {
            let name = HeaderName::from_bytes(k.as_bytes())?;
            let val = HeaderValue::from_str(v)?;
            headers.insert(name, val);
        }

        for _hop in 0..=5 {
            let resp = self
                .client
                .get(current_url.clone())
                .headers(headers.clone())
                .timeout(
                    timeout_seconds.map_or(self.timeout, |secs| Duration::from_secs(secs.max(1))),
                )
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
                let next = self.checked_url(current_url.join(loc)?.as_str())?;
                strip_redirect_credentials(&mut headers, &current_url, &next);
                current_url = next;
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

    pub async fn get_json<T: DeserializeOwned>(
        &self,
        raw_url: &str,
        extra_headers: &[(&str, &str)],
    ) -> Result<T> {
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

    pub async fn post_json(
        &self,
        raw_url: &str,
        payload: &Value,
        extra_headers: &[(&str, &str)],
        timeout_override_secs: Option<u64>,
    ) -> Result<Value> {
        let url = self.checked_url(raw_url)?;
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
        for (k, v) in extra_headers {
            let name = HeaderName::from_bytes(k.as_bytes())?;
            let val = HeaderValue::from_str(v)?;
            headers.insert(name, val);
        }
        let resp = self
            .client
            .post(url)
            .headers(headers)
            .json(payload)
            .timeout(Duration::from_secs(
                timeout_override_secs.unwrap_or(self.timeout.as_secs()),
            ))
            .send()
            .await
            .with_context(|| format!("POST failed for {raw_url}"))?;
        let status = resp.status();
        let text = self.read_text(resp).await?;
        if !status.is_success() {
            let preview: String = text.chars().take(240).collect();
            return Err(anyhow!(
                "HTTP {} from {}: {}",
                status.as_u16(),
                raw_url,
                preview
            ));
        }
        serde_json::from_str(&text).with_context(|| format!("invalid JSON response from {raw_url}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirect_headers_keep_credentials_on_the_same_origin_only() {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert("authorization", HeaderValue::from_static("fixture"));
        headers.insert("x-api-key", HeaderValue::from_static("fixture"));
        let source = Url::parse("https://example.test/a").unwrap();
        for target in [
            "https://other.test/a",
            "http://example.test/a",
            "https://example.test:8080/a",
        ] {
            let mut redirected = headers.clone();
            strip_redirect_credentials(&mut redirected, &source, &Url::parse(target).unwrap());
            assert_eq!(redirected.get(ACCEPT), headers.get(ACCEPT));
            assert!(!redirected.contains_key("authorization"));
            assert!(!redirected.contains_key("x-api-key"));
        }
        strip_redirect_credentials(&mut headers, &source, &source.join("/b").unwrap());
        assert!(headers.contains_key("x-api-key"));
    }

    #[test]
    fn proxy_policy_keeps_private_literals_blocked_and_requires_dns_enforcement() {
        let proxy = Some("http://127.0.0.1:8080");
        let ordinary = HttpClient::new(5, proxy, false).unwrap();
        let filtered = HttpClient::with_proxy_policy(5, proxy, false, true).unwrap();
        for client in [&ordinary, &filtered] {
            assert!(client.checked_url("http://127.0.0.1/").is_err());
        }
        assert!(ordinary.checked_url("https://example.test/").is_err());
        assert!(filtered.checked_url("https://example.test/").is_ok());
    }

    #[test]
    fn http_client_reuses_pooled_configuration() {
        let a = HttpClient::new(15, None, false).unwrap();
        let b = HttpClient::new(15, None, false).unwrap();
        assert_eq!(a.timeout, b.timeout);
        assert_eq!(a.allow_private, b.allow_private);
    }
}
