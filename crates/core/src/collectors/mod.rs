pub mod cisa_kev;
pub mod external;
pub mod ghsa;
pub mod nvd;
pub mod redhat;
pub mod rss;

use std::path::Path;

use anyhow::{anyhow, Result};
use chrono::{DateTime, FixedOffset};

use crate::config::AppSettings;
use crate::http::HttpClient;
use crate::models::{RawVulnItem, SourceConfig};

pub async fn collect_source(
    source: &SourceConfig,
    settings: &AppSettings,
    http: &HttpClient,
    data_dir: &Path,
    now: DateTime<FixedOffset>,
    lookback_days: i64,
    cursor: Option<String>,
) -> Result<(Vec<RawVulnItem>, Option<String>)> {
    match source.kind.as_str() {
        "cisa_kev" => cisa_kev::collect(source, http, cursor).await,
        "ghsa" => ghsa::collect(source, settings, http, cursor).await,
        "redhat_cve" => redhat::collect(source, http, now, lookback_days, cursor).await,
        "nvd_cve" => nvd::collect(source, settings, http, now, lookback_days, cursor).await,
        "rss" => rss::collect(source, http, cursor).await,
        "external" => external::collect(source, http, data_dir, cursor).await,
        other => Err(anyhow!("unsupported collector kind: {other}")),
    }
}
