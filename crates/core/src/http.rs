use std::collections::HashMap;
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use reqwest::dns::{Name, Resolve, Resolving};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, ACCEPT, CONTENT_TYPE, USER_AGENT};
use reqwest::{redirect::Policy, Client, Proxy, Response};
use serde::de::DeserializeOwned;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use thiserror::Error;
use tokio::net::lookup_host;
use url::Url;

pub const DEFAULT_USER_AGENT: &str =
    concat!("Faro/", env!("CARGO_PKG_VERSION"), " (+https://github.com/dustingo/Faro)");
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
            if let Some(mapped) = v6.to_ipv4_mapped().or_else(|| v6.to_ipv4()) {
                return is_restricted_v4(mapped);
            }
            let seg = v6.segments();
            // NAT64 64:ff9b::/96 -> embedded IPv4 in low 32 bits
            if seg[0] == 0x0064 && seg[1] == 0xff9b && seg[2..6] == [0, 0, 0, 0] {
                let embedded = Ipv4Addr::new(
                    (seg[6] >> 8) as u8,
                    (seg[6] & 0xff) as u8,
                    (seg[7] >> 8) as u8,
                    (seg[7] & 0xff) as u8,
                );
                return is_restricted_v4(embedded);
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_unique_local_v6(v6)
                || is_unicast_link_local_v6(v6)
                || seg[0] == 0x2002 // 6to4
                || (seg[0] == 0x2001 && (seg[1] == 0x0000 || seg[1] == 0x0db8)) // Teredo & Docs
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
        || o[0] >= 240 // Class E / reserved 240.0.0.0/4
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
            static DNS_CACHE: OnceLock<Mutex<HashMap<String, (std::time::Instant, Vec<std::net::SocketAddr>)>>> =
                OnceLock::new();
            const TTL: Duration = Duration::from_secs(30);
            let host = name.as_str().to_ascii_lowercase();
            let now = std::time::Instant::now();
            if let Ok(cache) = DNS_CACHE.get_or_init(Default::default).lock() {
                if let Some((ts, addrs)) = cache.get(&host) {
                    if now.duration_since(*ts) < TTL {
                        return Ok(Box::new(addrs.clone().into_iter()) as reqwest::dns::Addrs);
                    }
                }
            }
            let addrs = lookup_host((name.as_str(), 0)).await?.collect::<Vec<_>>();
            if let Some(addr) = addrs.iter().find(|addr| is_restricted_ip(addr.ip())) {
                return Err(HttpGuardError::SsrfBlocked {
                    host: name.as_str().to_owned(),
                    ip: addr.ip(),
                }
                .into());
            }
            if let Ok(mut cache) = DNS_CACHE.get_or_init(Default::default).lock() {
                if cache.len() > 128 {
                    cache.retain(|_, (ts, _)| now.duration_since(*ts) < TTL);
                }
                cache.insert(host, (now, addrs.clone()));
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
                timeout_override_secs
                    .unwrap_or(self.timeout.as_secs())
                    .max(1),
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
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        match serde_json::from_str(&text) {
            Ok(val) => Ok(val),
            Err(_) => Ok(Value::String(text)),
        }
    }

    /// Check GitHub Releases (including prereleases, excluding drafts).
    pub async fn check_github_release(
        &self,
        repo: &str,
        current_version: &str,
    ) -> Result<ReleaseCheckResult> {
        let url = format!("https://api.github.com/repos/{repo}/releases?per_page=15");
        let releases: Vec<GitHubRelease> = self
            .get_json(&url, &[("accept", "application/vnd.github+json")])
            .await?;
        Ok(evaluate_github_releases(repo, current_version, &releases))
    }

    /// Stream a GitHub Release asset to `dest_path`, restricting every redirect hop to
    /// GitHub release hosts over HTTPS while computing SHA-256 and reporting progress.
    pub async fn download_github_asset<F>(
        &self,
        raw_url: &str,
        dest_path: &Path,
        max_bytes: u64,
        cancel: Option<&Arc<AtomicBool>>,
        mut on_progress: F,
    ) -> Result<(u64, String)>
    where
        F: FnMut(u64, u64),
    {
        let mut current_url = self.checked_github_release_url(raw_url)?;
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(DEFAULT_USER_AGENT));
        headers.insert(ACCEPT, HeaderValue::from_static("application/octet-stream"));

        let mut resp = None;
        for _hop in 0..=6 {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(anyhow!("下载已取消"));
            }
            let r = self
                .client
                .get(current_url.clone())
                .headers(headers.clone())
                .timeout(self.timeout)
                .send()
                .await
                .with_context(|| format!("request failed for {current_url}"))?;
            let status = r.status();
            if status.is_redirection() {
                let loc = r
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| anyhow!("redirect without location header"))?;
                let next_raw = current_url.join(loc)?;
                let next = self.checked_github_release_url(next_raw.as_str())?;
                strip_redirect_credentials(&mut headers, &current_url, &next);
                current_url = next;
                continue;
            }
            resp = Some(r);
            break;
        }
        let mut resp = resp.ok_or_else(|| anyhow!("too many redirects for {raw_url}"))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(anyhow!("HTTP {} from {}", status.as_u16(), resp.url()));
        }
        let total_bytes = resp.content_length().unwrap_or(0);
        if total_bytes > max_bytes {
            return Err(anyhow!(
                "update asset size ({total_bytes} bytes) exceeds limit ({max_bytes} bytes)"
            ));
        }

        if let Some(parent) = dest_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::File::create(dest_path)
            .with_context(|| format!("failed to create {}", dest_path.display()))?;
        let mut hasher = Sha256::new();
        let mut received: u64 = 0;
        on_progress(0, total_bytes);

        while let Some(chunk) = resp.chunk().await? {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                drop(file);
                let _ = std::fs::remove_file(dest_path);
                return Err(anyhow!("下载已取消"));
            }
            let next_received = received.saturating_add(chunk.len() as u64);
            if next_received > max_bytes {
                drop(file);
                let _ = std::fs::remove_file(dest_path);
                return Err(anyhow!(
                    "update download exceeded limit ({max_bytes} bytes)"
                ));
            }
            file.write_all(&chunk)?;
            hasher.update(&chunk);
            received = next_received;
            on_progress(received, total_bytes);
        }
        file.flush()?;
        let digest = hex::encode(hasher.finalize());
        Ok((received, digest))
    }

    fn checked_github_release_url(&self, raw_url: &str) -> Result<Url> {
        let url = self.checked_url(raw_url)?;
        if !is_allowed_github_release_url(&url) {
            return Err(anyhow!(
                "blocked non-GitHub update URL: {}",
                url.host_str().unwrap_or("<unknown>")
            ));
        }
        Ok(url)
    }
}

pub fn is_allowed_github_release_url(url: &Url) -> bool {
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    h == "github.com"
        || h == "api.github.com"
        || h == "githubusercontent.com"
        || h.ends_with(".githubusercontent.com")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAsset {
    pub name: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    pub api_sha256: Option<String>,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseCheckResult {
    pub current: String,
    pub latest: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub asset: Option<UpdateAsset>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct GitHubRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GitHubReleaseAsset>,
}

#[derive(Debug, Clone, serde::Deserialize)]
struct GitHubReleaseAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedVersion {
    core: [u64; 3],
    pre: Vec<PrePart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PrePart {
    Num(u64),
    Text(String),
}

fn parse_semver(raw: &str) -> Option<ParsedVersion> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let without_build = trimmed.split('+').next().unwrap_or(trimmed);
    let (core_str, pre_str) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };
    let mut nums = core_str.split('.');
    let major: u64 = nums.next()?.parse().ok()?;
    let minor: u64 = nums.next().unwrap_or("0").parse().ok()?;
    let patch: u64 = nums.next().unwrap_or("0").parse().ok()?;
    if nums.next().is_some() {
        return None;
    }
    let pre = pre_str
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.split('.')
                .map(|part| match part.parse::<u64>() {
                    Ok(n) => PrePart::Num(n),
                    Err(_) => PrePart::Text(part.to_ascii_lowercase()),
                })
                .collect()
        })
        .unwrap_or_default();
    Some(ParsedVersion {
        core: [major, minor, patch],
        pre,
    })
}

/// Strict weak ordering over version strings (INV-HTTP-01):
/// valid SemVer always ranks above non-SemVer strings, ensuring transitivity.
pub fn compare_semver(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (pa, pb) = match (parse_semver(a), parse_semver(b)) {
        (Some(pa), Some(pb)) => (pa, pb),
        (Some(_), None) => return Ordering::Greater,
        (None, Some(_)) => return Ordering::Less,
        (None, None) => {
            return a.trim_start_matches(['v', 'V']).cmp(b.trim_start_matches(['v', 'V']));
        }
    };
    match pa.core.cmp(&pb.core) {
        Ordering::Equal => {}
        ord => return ord,
    }
    match (pa.pre.is_empty(), pb.pre.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            for (la, lb) in pa.pre.iter().zip(pb.pre.iter()) {
                let ord = match (la, lb) {
                    (PrePart::Num(x), PrePart::Num(y)) => x.cmp(y),
                    (PrePart::Num(_), PrePart::Text(_)) => Ordering::Less,
                    (PrePart::Text(_), PrePart::Num(_)) => Ordering::Greater,
                    (PrePart::Text(x), PrePart::Text(y)) => x.cmp(y),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            pa.pre.len().cmp(&pb.pre.len())
        }
    }
}

fn current_macos_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        other => other,
    }
}

fn normalize_api_sha256(digest: Option<&str>) -> Option<String> {
    let raw = digest?.trim();
    let hex_part = raw
        .strip_prefix("sha256:")
        .or_else(|| raw.strip_prefix("SHA256:"))
        .unwrap_or(raw)
        .trim();
    if hex_part.len() == 64 && hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex_part.to_ascii_lowercase())
    } else {
        None
    }
}

fn select_update_asset(assets: &[GitHubReleaseAsset], arch: &str) -> Option<UpdateAsset> {
    let preferred_suffix = format!("-{arch}.app.zip").to_ascii_lowercase();
    let universal_suffix = "-universal.app.zip";
    let picked = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(&preferred_suffix))
        .or_else(|| {
            assets
                .iter()
                .find(|a| a.name.to_ascii_lowercase().ends_with(universal_suffix))
        })?;
    if picked.browser_download_url.trim().is_empty() {
        return None;
    }
    let sha_name = format!("{}.sha256", picked.name);
    let sha256_url = assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(&sha_name) && !a.browser_download_url.trim().is_empty())
        .map(|a| a.browser_download_url.clone());
    Some(UpdateAsset {
        name: picked.name.clone(),
        download_url: picked.browser_download_url.clone(),
        sha256_url,
        api_sha256: normalize_api_sha256(picked.digest.as_deref()),
        size: picked.size,
    })
}

fn evaluate_github_releases(
    repo: &str,
    current_version: &str,
    releases: &[GitHubRelease],
) -> ReleaseCheckResult {
    evaluate_github_releases_for_arch(repo, current_version, releases, current_macos_arch())
}

fn evaluate_github_releases_for_arch(
    repo: &str,
    current_version: &str,
    releases: &[GitHubRelease],
    arch: &str,
) -> ReleaseCheckResult {
    let current = current_version.trim().trim_start_matches(['v', 'V']).to_string();
    let best = releases
        .iter()
        .filter(|r| !r.draft && !r.tag_name.trim().is_empty())
        .max_by(|a, b| compare_semver(&a.tag_name, &b.tag_name));
    match best {
        Some(rel) => {
            let latest = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
            let update_available =
                compare_semver(&latest, &current) == std::cmp::Ordering::Greater;
            let release_url = if rel.html_url.trim().is_empty() {
                format!("https://github.com/{repo}/releases")
            } else {
                rel.html_url.clone()
            };
            let asset = select_update_asset(&rel.assets, arch);
            let release_notes = rel.body.trim().chars().take(600).collect();
            ReleaseCheckResult {
                current,
                latest,
                update_available,
                release_url,
                release_notes,
                asset,
            }
        }
        None => ReleaseCheckResult {
            latest: current.clone(),
            current,
            update_available: false,
            release_url: format!("https://github.com/{repo}/releases"),
            release_notes: String::new(),
            asset: None,
        },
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

    #[test]
    fn semver_comparison_handles_prereleases_and_drafts() {
        use std::cmp::Ordering;
        assert_eq!(compare_semver("0.3.0-beta.1", "v0.3.0-beta.1"), Ordering::Equal);
        assert_eq!(compare_semver("0.3.0-beta.2", "0.3.0-beta.1"), Ordering::Greater);
        assert_eq!(compare_semver("0.3.0-beta.10", "0.3.0-beta.2"), Ordering::Greater);
        assert_eq!(compare_semver("0.3.0", "0.3.0-beta.9"), Ordering::Greater);
        assert_eq!(compare_semver("0.4.0-alpha.1", "0.3.9"), Ordering::Greater);

        let releases = vec![
            GitHubRelease {
                tag_name: "v0.4.0".into(),
                html_url: "https://github.com/dustingo/Faro/releases/tag/v0.4.0".into(),
                draft: true,
                body: String::new(),
                assets: vec![],
            },
            GitHubRelease {
                tag_name: "v0.3.0-beta.2".into(),
                html_url: "https://github.com/dustingo/Faro/releases/tag/v0.3.0-beta.2".into(),
                draft: false,
                body: "Bug fixes".into(),
                assets: vec![
                    GitHubReleaseAsset {
                        name: "Faro-0.3.0-beta.2-arm64.app.zip".into(),
                        browser_download_url:
                            "https://github.com/dustingo/Faro/releases/download/v0.3.0-beta.2/Faro-0.3.0-beta.2-arm64.app.zip"
                                .into(),
                        size: 12_345_678,
                        digest: Some(format!("sha256:{}", "a".repeat(64))),
                    },
                    GitHubReleaseAsset {
                        name: "Faro-0.3.0-beta.2-arm64.app.zip.sha256".into(),
                        browser_download_url:
                            "https://github.com/dustingo/Faro/releases/download/v0.3.0-beta.2/Faro-0.3.0-beta.2-arm64.app.zip.sha256"
                                .into(),
                        size: 98,
                        digest: None,
                    },
                ],
            },
            GitHubRelease {
                tag_name: "v0.3.0-beta.1".into(),
                html_url: "https://github.com/dustingo/Faro/releases/tag/v0.3.0-beta.1".into(),
                draft: false,
                body: String::new(),
                assets: vec![],
            },
        ];
        let res = evaluate_github_releases_for_arch("dustingo/Faro", "0.3.0-beta.1", &releases, "arm64");
        assert!(res.update_available);
        assert_eq!(res.latest, "0.3.0-beta.2");
        assert!(res.release_url.ends_with("v0.3.0-beta.2"));
        let asset = res.asset.expect("arm64 app.zip asset");
        assert_eq!(asset.name, "Faro-0.3.0-beta.2-arm64.app.zip");
        assert!(asset.sha256_url.as_deref().unwrap().ends_with(".app.zip.sha256"));
        assert_eq!(asset.api_sha256.as_deref(), Some("a".repeat(64).as_str()));

        let empty = evaluate_github_releases("dustingo/Faro", "0.3.0-beta.1", &[]);
        assert!(!empty.update_available);
        assert_eq!(empty.latest, "0.3.0-beta.1");
        assert!(empty.asset.is_none());

        assert!(is_allowed_github_release_url(
            &Url::parse("https://objects.githubusercontent.com/github-production-release-asset/1").unwrap()
        ));
        assert!(!is_allowed_github_release_url(
            &Url::parse("http://github.com/dustingo/Faro").unwrap()
        ));
        assert!(!is_allowed_github_release_url(
            &Url::parse("https://evil-github.com/a.zip").unwrap()
        ));
    }
}
