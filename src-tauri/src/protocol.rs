//! Wire protocol for the snowfl.com torrent search service.
//!
//! Reverse-engineered from the original Qt/C++ app with REA/Ghidra.
//!
//! All service URLs share the shape:
//!   `https://snowfl.com/{token}/{...path...}?_={epoch_ms}`
//! The token is extracted from the `b.min.js` script referenced by the
//! home page and rotated when the server rejects a cached one.

use base64::Engine;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use rand::Rng;
use regex::Regex;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::models::Torrent;

pub const HOME_URL: &str = "https://snowfl.com/";
pub const USER_AGENT: &str = "Mozilla/5.0";

/// Percent-encode like `QUrl::toPercentEncoding`: everything except
/// unreserved characters (RFC 3986: A-Z a-z 0-9 - _ . ~).
pub fn enc(s: &str) -> String {
    utf8_percent_encode(s, NON_ALPHANUMERIC).to_string()
}

/// Current time in milliseconds since the Unix epoch (cache buster).
pub fn epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// `https://snowfl.com/{enc(token)}/{enc(query)}/{enc(session)}/{page}/SEED/NONE/{0|1}?_={epoch}`
pub fn search_url(token: &str, query: &str, session: &str, page: u32, adult: bool) -> String {
    format!(
        "https://snowfl.com/{}/{}/{}/{}/SEED/NONE/{}?_={}",
        enc(token),
        enc(query),
        enc(session),
        page,
        if adult { '1' } else { '0' },
        epoch_ms()
    )
}

/// Top-list ("browse") URL. TopList 0 = today, 1 = week, 2 = month.
/// `https://snowfl.com/{enc(token)}/Q/{enc(session)}/{page}/SEED/{seed}/{0|1}?_={epoch}`
pub fn top_url(token: &str, top_list: u8, session: &str, page: u32, adult: bool) -> String {
    let seed = match top_list {
        0 => "24",
        1 => "168",
        _ => "720",
    };
    format!(
        "https://snowfl.com/{}/Q/{}/{}/SEED/{}/{}?_={}",
        enc(token),
        enc(session),
        page,
        seed,
        if adult { '1' } else { '0' },
        epoch_ms()
    )
}

/// Magnet-resolver URL for a torrent page:
/// `https://snowfl.com/{enc(token)}/{base64(enc(pageUrl))}/{enc(site)}?_={epoch}`
pub fn magnet_url(token: &str, page: &str, site: &str) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(enc(page));
    format!(
        "https://snowfl.com/{}/{}/{}?_={}",
        enc(token),
        b64,
        enc(site),
        epoch_ms()
    )
}

/// 8 random characters from `abcdefghijklmnopqrstuvwxyzABCDEF` (per-search session id).
pub fn new_session() -> String {
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEF";
    let mut rng = rand::rng();
    (0..8)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}

/// Replace `[/\\']` with spaces, then collapse whitespace and trim.
pub fn clean_query(q: &str) -> String {
    let replaced: String = q
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | '\'') { ' ' } else { c })
        .collect();
    simplified(&replaced)
}

/// Collapse runs of whitespace and trim (QString::simplified).
pub fn simplified(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    for c in s.chars() {
        if c.is_whitespace() {
            in_ws = true;
        } else {
            if in_ws && !out.is_empty() {
                out.push(' ');
            }
            in_ws = false;
            out.push(c);
        }
    }
    if s.trim_start().is_empty() {
        return String::new();
    }
    out
}

fn script_url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"<script[^>]+src=["']([^"']*b\.min\.js[^"']*)["']"#).expect("valid regex")
    })
}

fn newsfeed_var_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"\"/\"\+([A-Za-z_$][\w$]*)\+\"/newsfeed\""#).expect("valid regex")
    })
}

fn token_fallback_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"var [A-Za-z_$][\w$]*="([A-Za-z]{30,60})";"#).expect("valid regex")
    })
}

fn size_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^\s*([0-9][0-9.,]*)\s*([kmtg]?)i?b(?:ytes)?\s*$").expect("valid regex")
    })
}

fn age_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^\s*(\d+|an?)\s+(second|minute|hour|day|week|month|year)s?")
            .expect("valid regex")
    })
}

fn btih_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)xt=urn:btih:([A-Za-z0-9]+)").expect("valid regex")
    })
}

fn magnet_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"(?i)magnet:\?[^\s"'<>]+"#).expect("valid regex"))
}

/// Resolve a possibly-relative script src against the home URL.
pub fn resolve_against_home(path: &str) -> Option<String> {
    if path.starts_with("http://") || path.starts_with("https://") {
        return Some(path.to_string());
    }
    let trimmed = path.trim_start_matches("./").trim_start_matches('/');
    Some(format!("https://snowfl.com/{}", trimmed))
}

/// Extract the `b.min.js` script URL from the home page HTML.
pub fn script_url(html: &str) -> Option<String> {
    script_url_re()
        .captures(html)
        .and_then(|c| c.get(1))
        .and_then(|m| resolve_against_home(m.as_str()))
}

/// Extract the service token from `b.min.js`.
pub fn token(js: &str) -> Option<String> {
    // Preferred: `"/" + varName + "/newsfeed"` tells us which variable holds it.
    if let Some(caps) = newsfeed_var_re().captures(js) {
        let var = caps.get(1)?.as_str();
        let pattern = format!(r#"{}="([A-Za-z0-9]+)""#, regex_escape(var));
        if let Ok(re) = Regex::new(&pattern) {
            if let Some(m) = re.captures(js).and_then(|c| c.get(1)) {
                return Some(m.as_str().to_string());
            }
        }
    }
    // Fallback: any 30-60 letter var assignment.
    token_fallback_re()
        .captures(js)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
}

fn regex_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if "\\^$.|?*+()[]{}".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Parse a human size string ("1.5 GiB", "700MB", "42 bytes") to bytes. -1 if unmatched.
pub fn parse_size(s: &str) -> i64 {
    let Some(caps) = size_re().captures(s) else {
        return -1;
    };
    let num: f64 = caps[1].replace(',', "").parse().unwrap_or(f64::NAN);
    if !num.is_finite() || num < 0.0 {
        return -1;
    }
    let unit = match caps[2].to_ascii_lowercase().as_str() {
        "k" => 1,
        "m" => 2,
        "g" => 3,
        "t" => 4,
        _ => 0,
    };
    let bytes = num * (1024f64.powi(unit));
    if !bytes.is_finite() || bytes < 0.0 || bytes > i64::MAX as f64 {
        -1
    } else {
        bytes as i64
    }
}

/// Parse a human age string ("3 hours ago", "a minute") to minutes. -1 if unmatched.
pub fn parse_age(s: &str) -> i64 {
    let Some(caps) = age_re().captures(s) else {
        return -1;
    };
    let count_text = &caps[1];
    let count: f64 = match count_text {
        "a" | "an" => 1.0,
        _ => count_text.parse().unwrap_or(-1.0),
    };
    if !count.is_finite() || count < 0.0 {
        return -1;
    }
    let minutes = match caps[2].to_ascii_lowercase().as_str() {
        "second" => 0,
        "minute" => 1,
        "hour" => 60,
        "day" => 1440,
        "week" => 10080,
        "month" => 43200,
        "year" => 525600,
        _ => return -1,
    };
    let total = count * minutes as f64;
    if !total.is_finite() || total < 0.0 || total > i64::MAX as f64 {
        -1
    } else {
        total as i64
    }
}

/// Stable dedupe id: uppercase BTIH from the magnet, else the page URL.
pub fn torrent_id(magnet: &str, page: &str) -> String {
    if let Some(m) = btih_re().captures(magnet) {
        return m[1].to_uppercase();
    }
    page.to_string()
}

/// Extract a magnet link from a magnet-resolver response.
///
/// Mirrors the original app's `protocol::parseMagnet`: the response is a JSON object
/// with a `"url"` key; the value is kept only when it starts with `magnet:?`
/// (the service answers `{"url": "null"}` when it cannot resolve). Plain-text
/// and HTML-embedded magnets are accepted as a fallback.
pub fn extract_magnet(body: &str) -> Option<String> {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(body) {
        if let Some(s) = value.get("url").and_then(|v| v.as_str()) {
            if s.starts_with("magnet:?") {
                return Some(s.to_string());
            }
            return None;
        }
    }
    let trimmed = body.trim();
    if trimmed.starts_with("magnet:?") {
        return Some(trimmed.to_string());
    }
    magnet_re()
        .find(trimmed)
        .map(|m| m.as_str().replace("&amp;", "&"))
}

/// Parse a search-results JSON response (array of objects) into kept torrents.
///
/// A torrent is kept only if its name is non-empty AND it has either a magnet
/// link or a valid http(s) page URL (the original app's keep rule).
pub fn parse_results(body: &str) -> Result<Vec<Torrent>, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid JSON response: {e}"))?;
    let arr = value.as_array().ok_or("response is not a JSON array")?;
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let name = simplified(item.get("name").and_then(|v| v.as_str()).unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        let mut magnet = item
            .get("magnet")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !magnet.starts_with("magnet:?") {
            magnet.clear();
        }
        let page = item.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let page_ok = page.starts_with("http://") || page.starts_with("https://");
        if magnet.is_empty() && !page_ok {
            continue;
        }
        let size = item
            .get("size")
            .and_then(|v| v.as_str())
            .map(parse_size)
            .unwrap_or(-1);
        let age = item
            .get("age")
            .and_then(|v| v.as_str())
            .map(parse_age)
            .unwrap_or(-1);
        let id = torrent_id(&magnet, page);
        let parse_count = |key: &str| -> i32 {
            item.get(key)
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
                })
                .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
                .unwrap_or(-1)
        };
        out.push(Torrent {
            name,
            size,
            seeders: parse_count("seeder"),
            leechers: parse_count("leecher"),
            age,
            site: item.get("site").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            kind: item.get("type").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            page: page.to_string(),
            magnet,
            verified: item.get("trusted").and_then(|v| v.as_bool()).unwrap_or(false),
            adult: item.get("nsfw").and_then(|v| v.as_bool()).unwrap_or(false),
            id,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_size_handles_valid_and_overflow_inputs() {
        assert_eq!(parse_size("1.5 GiB"), 1610612736);
        assert_eq!(parse_size("1,024 KB"), 1024 * 1024);
        assert_eq!(parse_size("999999999999999999 TiB"), -1);
        assert_eq!(parse_size("unknown"), -1);
    }

    #[test]
    fn extract_magnet_unescapes_html_entities() {
        let html = r#"<a href="magnet:?xt=urn:btih:ABCD&amp;dn=Test">Magnet</a>"#;
        assert_eq!(
            extract_magnet(html).as_deref(),
            Some("magnet:?xt=urn:btih:ABCD&dn=Test")
        );
        assert_eq!(extract_magnet(r#"{"url":"null"}"#), None);
    }

    #[test]
    fn parse_results_handles_string_and_clamped_counts() {
        let json = r#"[{"name":"ISO","url":"https://example.com/1","seeder":"42","leecher":999999999999}]"#;
        let parsed = parse_results(json).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].seeders, 42);
        assert_eq!(parsed[0].leechers, i32::MAX);
    }
}