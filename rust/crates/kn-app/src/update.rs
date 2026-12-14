//! Check public GitHub Releases. Accept both beta-prefixed and SemVer tags.
use std::time::Duration;

/// Novelink 的更新来源（用户的 GitHub 仓库）。
pub const REPO_OWNER: &str = "tusizi-ccc";
pub const REPO_NAME: &str = "novelink";
/// 仓库主页（「关于」里显示）。
pub const PROJECT_URL: &str = "https://github.com/tusizi-ccc/novelink";

/// Keep the public beta tag in sync with the Rust workspace version.
pub const APP_VERSION: &str = concat!(
    env!("CARGO_PKG_VERSION_PRE"), env!("CARGO_PKG_VERSION_MAJOR"), ".",
    env!("CARGO_PKG_VERSION_MINOR"), ".", env!("CARGO_PKG_VERSION_PATCH")
);

/// 一次更新检查的结果。
#[derive(Clone, Debug, Default)]
pub struct Release {
    /// 原始标签（例如 `beta0.0.1`），用于展示。
    pub tag: String,
    /// Release 标题（可能为空）。
    pub title: String,
    /// Release 说明正文（已按字符截断）。
    pub notes: String,
    /// 发布页地址。
    pub page_url: String,
    /// 是否预发布。
    pub prerelease: bool,
}

impl Release {
    /// 展示用的版本文本（优先用原始 tag）。
    pub fn display_version(&self) -> &str {
        &self.tag
    }
}

/// 说明文字的字符上限：只用于显示，没必要把整篇 CHANGELOG 读进来。
const MAX_NOTES: usize = 4000;
/// 单次请求的响应体上限。
const MAX_BODY: usize = 512 * 1024;

type Key = semver::Version;

fn normalize(tag: &str) -> Option<Key> {
    let tag = tag.trim().to_ascii_lowercase();
    let tag = tag.strip_prefix('v').unwrap_or(&tag);
    let start = tag.find(|c: char| c.is_ascii_digit())?;
    let (prefix, digits) = tag.split_at(start);
    let prefix = prefix.trim().trim_end_matches('-');
    if !matches!(prefix, "" | "beta" | "alpha" | "rc") {
        return None;
    }
    let mut version = digits.to_string();
    if digits.split('.').count() == 2 && digits.chars().all(|c| c.is_ascii_digit() || c == '.') {
        version.push_str(".0");
    }
    if !prefix.is_empty() {
        version = format!("{version}-{prefix}");
    }
    let mut key = semver::Version::parse(&version).ok()?;
    key.build = semver::BuildMetadata::EMPTY;
    Some(key)
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    matches!((normalize(remote), normalize(local)), (Some(r), Some(l)) if r > l)
}

/// 向 GitHub 查询 releases，返回版本最高的一个。
///
/// 网络失败、限流、JSON 结构不符都返回 `Err`，由调用方决定怎么提示。
pub fn check(timeout: Duration) -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{REPO_OWNER}/{REPO_NAME}/releases?per_page=20");
    let body = kn_net::http::download_with_headers(
        &url,
        MAX_BODY,
        timeout,
        kn_net::stream::tls_config(),
        &[
            ("Accept", "application/vnd.github+json".into()),
            ("X-GitHub-Api-Version", "2022-11-28".into()),
        ],
        &mut |_, _| true,
    )
    .map_err(|e| format!("连接 GitHub 失败：{e}"))?;

    let list: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("GitHub 返回的 JSON 无效：{e}"))?;
    parse_releases(&list)
}

/// 从 GitHub 的 releases JSON 数组里挑出最高的版本（跳过草稿）。
pub fn parse_releases(list: &serde_json::Value) -> Result<Release, String> {
    let items = list
        .as_array()
        .ok_or_else(|| "GitHub 未返回 releases 列表".to_string())?;
    let mut best: Option<(Key, Release)> = None;
    for item in items {
        if item.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let tag = item
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim();
        if tag.is_empty() {
            continue;
        }
        let Some(key) = normalize(tag) else {
            continue;
        };
        if best.as_ref().is_some_and(|(current, _)| current >= &key) {
            continue;
        }
        let notes = item
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .trim();
        best = Some((
            key,
            Release {
                tag: tag.to_string(),
                title: item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
                notes: truncate_chars(notes, MAX_NOTES),
                page_url: item
                    .get("html_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or(PROJECT_URL)
                    .trim()
                    .to_string(),
                prerelease: item
                    .get("prerelease")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            },
        ));
    }
    best.map(|(_, r)| r)
        .ok_or_else(|| format!("{REPO_OWNER}/{REPO_NAME} 还没有发布版本"))
}

/// 按字符（不是字节）截断，避免切坏 UTF-8。
fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_tag_shapes() {
        assert_eq!(normalize("v1.2.3"), normalize("1.2.3"));
        assert_eq!(normalize("V1.2"), normalize("1.2.0"));
        assert_eq!(normalize("beta 0.0.1"), normalize("0.0.1-beta"));
        assert_eq!(normalize(APP_VERSION), normalize(env!("CARGO_PKG_VERSION")));
        assert!(normalize("nonsense").is_none());
        assert!(normalize("backup2026").is_none());
        assert!(normalize("1.x").is_none());
    }

    #[test]
    fn orders_prereleases_and_ignores_metadata() {
        assert!(is_newer("1.2.3-beta.10", "1.2.3-beta.2"));
        assert!(is_newer("1.2.3-rc.1", "beta1.2.3"));
        assert!(!is_newer("1.2.3+build", "1.2.3"));
        let list = serde_json::json!([{"tag_name":"1.2.3-beta.1"},{"tag_name":"1.2.3-beta.3"}]);
        assert_eq!(parse_releases(&list).unwrap().tag, "1.2.3-beta.3");
    }

    #[test]
    fn newer_detection_is_conservative() {
        assert!(is_newer("0.0.2", "beta0.0.1"));
        assert!(is_newer("v0.0.2", "0.0.1"));
        // 同一版本，本地是 beta 而远端是正式版 → 算新
        assert!(is_newer("0.0.1", "beta0.0.1"));
        // 完全一样 → 不新
        assert!(!is_newer("beta0.0.1", "beta0.0.1"));
        // 远端更旧 → 不新
        assert!(!is_newer("beta0.0.0", "beta0.0.1"));
        assert!(!is_newer("v0.0.0", "0.0.1"));
        // 无法解析 → 不新（宁可不提醒）
        assert!(!is_newer("garbage", "beta0.0.1"));
    }

    #[test]
    fn picks_highest_release_and_skips_drafts() {
        let json: serde_json::Value = serde_json::from_str(
            r#"[
                {"tag_name":"0.0.1","name":"one","body":"a","html_url":"u1","draft":false,"prerelease":false},
                {"tag_name":"0.0.3","name":"three","body":"c","html_url":"u3","draft":false,"prerelease":false},
                {"tag_name":"0.0.9","name":"draft","body":"d","html_url":"u9","draft":true,"prerelease":false},
                {"tag_name":"0.0.2","name":"two","body":"b","html_url":"u2","draft":false,"prerelease":true}
            ]"#,
        )
        .unwrap();
        let best = parse_releases(&json).unwrap();
        assert_eq!(best.tag, "0.0.3");
        assert_eq!(best.page_url, "u3");
    }

    #[test]
    fn empty_release_list_is_an_error() {
        let json: serde_json::Value = serde_json::from_str("[]").unwrap();
        assert!(parse_releases(&json).is_err());
    }
}
