//! 更新检查：向 Novelink 的 GitHub Releases 查询最新版本。
//!
//! 数据源是 GitHub REST API（`GET /repos/{owner}/{repo}/releases`，只取公开数据，
//! 不带账号、Cookie、书名或阅读路径）。返回的 JSON 只解析版本与说明文字，
//! 不做任何自动下载或自动安装：用户点「下载」时才交给系统浏览器/下载器。
//!
//! 版本号比较按 SemVer 的核心部分（major.minor.patch）加预发布后缀做**保守**处理：
//! `beta0.0.1` 这种非标准写法先规范化成 `0.0.1` + 后缀 `beta`，再与 GitHub 上的
//! tag 比较。只有当远端严格大于本地时才提示，避免因为写法差异反复打扰。

use std::time::Duration;

/// Novelink 的更新来源（用户的 GitHub 仓库）。
pub const REPO_OWNER: &str = "tusizi-ccc";
pub const REPO_NAME: &str = "novelink";
/// 仓库主页（「关于」里显示）。
pub const PROJECT_URL: &str = "https://github.com/tusizi-ccc/novelink";

/// 对用户展示的应用版本号。
///
/// Cargo 的 `CARGO_PKG_VERSION` 必须是合法 SemVer（`0.0.1-beta`），而本项目对外
/// 使用 `beta0.0.1` 这种写法。这里统一成对外写法，所有界面与更新比较都用它。
pub const APP_VERSION: &str = "beta0.0.1";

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

/// 规范化后的版本：核心三段 + 小写预发布后缀。
pub type Key = (u64, u64, u64, String);

/// 把任意写法的版本标签规范成可比较的 (major, minor, patch, 后缀)。
///
/// 支持：`v1.2.3`、`1.2.3`、`beta0.0.1`、`beta 0.0.1`、`1.2.3-beta.1`、
/// `1.3.1-android.3`。解析不出数字时返回 `None`。
pub fn normalize(tag: &str) -> Option<Key> {
    let t = tag.trim();
    // 去掉前导 v/V（`beta` 这种字母前缀属于预发布标记，不能动）。
    let t = t.strip_prefix(['v', 'V']).unwrap_or(t);
    // 第一段数字之前的一切都当作预发布前缀（beta / alpha / rc）。
    let start = t.find(|c: char| c.is_ascii_digit())?;
    let (prefix, rest) = t.split_at(start);

    let mut numbers = [0u64; 3];
    let mut suffix_tail = String::new();
    for (i, part) in rest.split('.').enumerate() {
        if i >= 3 {
            // `1.2.3.4` 的第 4 段整体并入后缀，只用于展示比较。
            if !suffix_tail.is_empty() {
                suffix_tail.push('.');
            }
            suffix_tail.push_str(part);
            continue;
        }
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            break;
        }
        numbers[i] = digits.parse().ok()?;
        // 同一段里剩下的部分（`3-android` 的 `-android`）并入后缀。
        let remain = part[digits.len()..].trim_matches(['-', '+', '_', '.']);
        if !remain.is_empty() {
            if !suffix_tail.is_empty() {
                suffix_tail.push('.');
            }
            suffix_tail.push_str(remain);
        }
    }

    let mut suffix = String::new();
    let pre = prefix.trim().trim_matches(['-', '+', '_', '.']);
    if !pre.is_empty() {
        suffix.push_str(pre);
    }
    if !suffix_tail.is_empty() {
        if !suffix.is_empty() {
            suffix.push('.');
        }
        suffix.push_str(&suffix_tail);
    }
    Some((
        numbers[0],
        numbers[1],
        numbers[2],
        suffix.to_ascii_lowercase(),
    ))
}

/// 远端是否比本地新。
///
/// 核心版本更高即新；核心相同时，只有「本地带预发布后缀、远端不带」（即远端是同一
/// 版本的正式版）才算新。其余一律视为不比本地新，宁可少提醒。
pub fn is_newer(remote: &str, local: &str) -> bool {
    let (Some(r), Some(l)) = (normalize(remote), normalize(local)) else {
        return false;
    };
    let core_r = (r.0, r.1, r.2);
    let core_l = (l.0, l.1, l.2);
    if core_r != core_l {
        return core_r > core_l;
    }
    !l.3.is_empty() && r.3.is_empty()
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
        // 同核心版本里优先正式版（后缀为空），其次才是预发布。
        let better = match &best {
            None => true,
            Some((k, _)) => {
                let (a, b) = ((key.0, key.1, key.2), (k.0, k.1, k.2));
                a > b || (a == b && key.3.is_empty())
            }
        };
        if !better {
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
        assert_eq!(normalize("v1.2.3"), Some((1, 2, 3, String::new())));
        assert_eq!(normalize("1.2.3"), Some((1, 2, 3, String::new())));
        assert_eq!(normalize("V1.2"), Some((1, 2, 0, String::new())));
        assert_eq!(normalize("beta0.0.1"), Some((0, 0, 1, "beta".into())));
        assert_eq!(normalize("beta 0.0.1"), Some((0, 0, 1, "beta".into())));
        assert_eq!(normalize("1.2.3-beta.1"), Some((1, 2, 3, "beta.1".into())));
        assert_eq!(
            normalize("1.3.1-android.3"),
            Some((1, 3, 1, "android.3".into()))
        );
        assert_eq!(normalize("nonsense"), None);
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
