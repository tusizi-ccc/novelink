//! 主站标准握手失败时，按其 HTTPS DNS 记录协商 TLS 1.3 ECH。
//! 仅查询固定的公开域名，不向解析器发送请求路径、账号信息或自定义服务器地址。
use crate::{http, stream};
use base64::{engine::general_purpose::STANDARD, Engine};
use rustls::{client::EchConfig, crypto::aws_lc_rs, ClientConfig, RootCertStore};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Entry {
    expires: Instant,
    config: Option<Arc<ClientConfig>>,
}

static MAIN: Mutex<Option<Entry>> = Mutex::new(None);
static CDN: Mutex<Option<Entry>> = Mutex::new(None);

pub(crate) fn config(host: &str, after_failure: bool, deadline: Instant) -> Option<Arc<ClientConfig>> {
    let slot = match host {
        "n.novelia.cc" => &MAIN,
        "n-cdn.novelia.cc" => &CDN,
        _ => return None,
    };
    let mut cache = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = cache.as_ref().filter(|c| Instant::now() < c.expires) {
        return entry.config.clone();
    }
    if !after_failure { return None; }
    let timeout = deadline.saturating_duration_since(Instant::now()).min(Duration::from_secs(5));
    if timeout.is_zero() { return None; }
    // 此处不跟随重定向。解析器不在上述白名单内，不会递归触发 ECH 查询。
    let answer = http::request("https://dns.alidns.com",
        &format!("/resolve?name={host}&type=65"), "GET", &[("Accept", "application/json".into())],
        &[], timeout, stream::tls_config());
    let config = answer.ok().filter(|r| r.status == 200)
        .and_then(|r| parse(host, &r.body)).map(Arc::new);
    let lifetime = if config.is_some() { 300 } else { 15 };
    *cache = Some(Entry { expires: Instant::now() + Duration::from_secs(lifetime), config: config.clone() });
    config
}

fn parse(host: &str, body: &[u8]) -> Option<ClientConfig> {
    let json: serde_json::Value = serde_json::from_slice(body).ok()?;
    if json["Status"] != 0 { return None; }
    for record in json["Answer"].as_array()? {
        if record["type"] != 65 || record["name"].as_str()?.trim_end_matches('.') != host { continue; }
        let Some(value) = record["data"].as_str()?.split_ascii_whitespace()
            .find_map(|v| v.strip_prefix("ech=")) else { continue };
        let data = STANDARD.decode(value.trim_matches('"')).ok()?;
        let ech = EchConfig::new(data.into(), aws_lc_rs::hpke::ALL_SUPPORTED_SUITES).ok()?;
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        return Some(ClientConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
            .with_ech(ech.into()).ok()?.with_root_certificates(roots).with_no_client_auth());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restrict_config_to_the_requested_https_record() {
        let fixture = serde_json::json!({"Status":0,"Answer":[{
            "name":"n.novelia.cc.", "type":65,
            "data":"1 . ech=\"AEX+DQBBSQAgACA/vqnXmaMd9P6EUgzUHkO5IJM4A1mZw1XE2zko2MfrKQAEAAEAAQASY2xvdWRmbGFyZS1lY2guY29tAAA=\""
        }]});
        let body = fixture.to_string();
        assert!(parse("n.novelia.cc", body.as_bytes()).is_some());
        assert!(parse("n-cdn.novelia.cc", body.as_bytes()).is_none());
        assert!(parse("n.novelia.cc", b"{}").is_none());
        assert!(config("example.com", true, Instant::now()).is_none());
    }
}
