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
pub const KNABEN_URL: &str = "https://api.knaben.org/v1";
pub const KNABEN_PAGE_SIZE: u32 = 50;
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

/// Direct apibay.org (The Pirate Bay) JSON search URL, used alongside snowfl.com
/// because snowfl frequently returns empty arrays for valid queries.
pub fn apibay_search_url(query: &str) -> String {
    format!("https://apibay.org/q.php?q={}&cat=0", enc(query))
}

/// JSON request payload for the Knaben multi-indexer search API (`api.knaben.org/v1`).
pub fn knaben_search_payload(query: &str, page: u32, include_adult: bool) -> serde_json::Value {
    serde_json::json!({
        "query": query,
        "order_by": "seeders",
        "order_direction": "desc",
        "from": page.saturating_mul(KNABEN_PAGE_SIZE),
        "size": KNABEN_PAGE_SIZE,
        "hide_unsafe": false,
        "hide_xxx": !include_adult,
    })
}

fn build_magnet(info_hash: &str, name: &str) -> String {
    const TRACKERS: &[&str] = &[
        "udp://tracker.opentrackr.org:1337/announce",
        "udp://open.stealth.si:80/announce",
        "udp://tracker.torrent.eu.org:451/announce",
        "udp://exodus.desync.com:6969/announce",
        "udp://tracker.openbittorrent.com:6969/announce",
    ];
    let mut magnet = format!("magnet:?xt=urn:btih:{info_hash}&dn={}", enc(name));
    for t in TRACKERS {
        magnet.push_str("&tr=");
        magnet.push_str(&enc(t));
    }
    magnet
}

fn is_valid_btih(s: &str) -> bool {
    s.len() == 40
        && s.bytes().all(|b| b.is_ascii_hexdigit())
        && !s.bytes().all(|b| b == b'0')
}

/// Convert a civil UTC date (Howard Hinnant's algorithm) to days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m as i64;
    let doy = (153 * (mp + if mp > 2 { -3 } else { 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Parse an ISO-8601 UTC timestamp prefix (`YYYY-MM-DDTHH:MM:SS...`) to minutes ago.
fn parse_iso_age_minutes(iso: &str, now_secs: i64) -> i64 {
    if iso.len() < 19 {
        return -1;
    }
    let b = iso.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') || b[13] != b':' || b[16] != b':' {
        return -1;
    }
    let Ok(y) = iso[0..4].parse::<i64>() else { return -1; };
    let Ok(m) = iso[5..7].parse::<u32>() else { return -1; };
    let Ok(d) = iso[8..10].parse::<u32>() else { return -1; };
    let Ok(hh) = iso[11..13].parse::<i64>() else { return -1; };
    let Ok(mm) = iso[14..16].parse::<i64>() else { return -1; };
    let Ok(ss) = iso[17..19].parse::<i64>() else { return -1; };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
        return -1;
    }
    let ts = days_from_civil(y, m, d) * 86_400 + hh * 3_600 + mm * 60 + ss;
    if ts > now_secs {
        0
    } else {
        (now_secs - ts) / 60
    }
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

/// Parse a search JSON response from `apibay.org` into Tortuga `Torrent` items.
/// Handles both string-encoded (`q.php`) and numeric (`precompiled/`) fields.
pub fn parse_apibay_results(body: &str, include_adult: bool) -> Result<Vec<Torrent>, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid apibay JSON: {e}"))?;
    let arr = value.as_array().ok_or("apibay response is not a JSON array")?;
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let parse_i64 = |item: &serde_json::Value, key: &str| -> Option<i64> {
        item.get(key).and_then(|v| {
            v.as_i64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
        })
    };

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let tid = item
            .get("id")
            .and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_i64().map(|n| n.to_string())))
            .unwrap_or_default();
        if tid.is_empty() || tid == "0" {
            continue;
        }
        let info_hash = item
            .get("info_hash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if !is_valid_btih(&info_hash) {
            continue;
        }
        let name = simplified(item.get("name").and_then(|v| v.as_str()).unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        let category = parse_i64(item, "category").unwrap_or(0);
        let adult = (500..=599).contains(&category);
        if adult && !include_adult {
            continue;
        }
        let kind = match category {
            100..=199 => "Audio",
            200..=299 => "Video",
            300..=399 => "Applications",
            400..=499 => "Games",
            500..=599 => "XXX",
            600..=699 => "Other",
            _ => "",
        };
        let size = parse_i64(item, "size").filter(|&s| s >= 0).unwrap_or(-1);
        let seeders = parse_i64(item, "seeders")
            .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(-1);
        let leechers = parse_i64(item, "leechers")
            .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(-1);
        let age = parse_i64(item, "added")
            .filter(|&ts| ts > 0 && now_secs >= ts)
            .map(|ts| (now_secs - ts) / 60)
            .unwrap_or(-1);
        let status = item
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let verified = matches!(status.as_str(), "vip" | "trusted");
        let magnet = build_magnet(&info_hash, &name);
        let page = format!("https://thepiratebay.org/description.php?id={}", enc(&tid));

        out.push(Torrent {
            name,
            size,
            seeders,
            leechers,
            age,
            site: "thepiratebay".to_string(),
            kind: kind.to_string(),
            page,
            magnet,
            verified,
            adult,
            id: info_hash,
        });
    }
    Ok(out)
}

/// Parse a search JSON response from `api.knaben.org/v1`.
/// Returns `(torrents, has_more)`.
pub fn parse_knaben_results(body: &str, include_adult: bool) -> Result<(Vec<Torrent>, bool), String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid knaben JSON: {e}"))?;
    let hits = value
        .get("hits")
        .and_then(|v| v.as_array())
        .ok_or("knaben response is missing hits array")?;
    let has_more = hits.len() >= KNABEN_PAGE_SIZE as usize;
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut out = Vec::with_capacity(hits.len());
    for item in hits {
        let name = simplified(item.get("title").and_then(|v| v.as_str()).unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        let hash = item
            .get("hash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        let mut magnet = item
            .get("magnetUrl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if !magnet.starts_with("magnet:?") {
            magnet = if is_valid_btih(&hash) {
                build_magnet(&hash, &name)
            } else {
                String::new()
            };
        }
        let page = item
            .get("details")
            .and_then(|v| v.as_str())
            .filter(|p| p.starts_with("http://") || p.starts_with("https://"))
            .unwrap_or("");
        if magnet.is_empty() && page.is_empty() {
            continue;
        }

        let category = item
            .get("category")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let cat_is_adult = item
            .get("categoryId")
            .and_then(|v| v.as_array())
            .map(|ids| {
                ids.iter()
                    .filter_map(|v| v.as_i64())
                    .any(|id| (5_000_000..=5_999_999).contains(&id))
            })
            .unwrap_or(false)
            || {
                let lc = category.to_ascii_lowercase();
                lc.contains("xxx") || lc.contains("porn") || lc.contains("adult")
            };
        if cat_is_adult && !include_adult {
            continue;
        }

        let size = item
            .get("bytes")
            .and_then(|v| v.as_i64())
            .filter(|&s| s >= 0)
            .unwrap_or(-1);
        let seeders = item
            .get("seeders")
            .and_then(|v| v.as_i64())
            .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(-1);
        let leechers = item
            .get("peers")
            .and_then(|v| v.as_i64())
            .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(-1);
        let age = item
            .get("date")
            .and_then(|v| v.as_str())
            .map(|d| parse_iso_age_minutes(d, now_secs))
            .unwrap_or(-1);
        let site = item
            .get("trackerId")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .or_else(|| item.get("tracker").and_then(|v| v.as_str()))
            .unwrap_or("knaben")
            .to_ascii_lowercase();
        let id = if is_valid_btih(&hash) {
            hash
        } else {
            torrent_id(&magnet, page)
        };

        out.push(Torrent {
            name,
            size,
            seeders,
            leechers,
            age,
            site,
            kind: category.to_string(),
            page: page.to_string(),
            magnet,
            verified: false,
            adult: cat_is_adult,
            id,
        });
    }

    Ok((out, has_more))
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

    #[test]
    fn parse_apibay_results_skips_sentinel_and_filters_adult() {
        let json = r#"[
            {"id":"0","name":"No results returned","info_hash":"0000000000000000000000000000000000000000","category":"0","size":"0","seeders":"0","leechers":"0","added":"0","status":"member"},
            {"id":"123","name":"Sample ISO","info_hash":"0123456789abcdef0123456789abcdef01234567","category":"303","size":"1048576","seeders":"50","leechers":"10","added":"1700000000","status":"vip"},
            {"id":"456","name":"Adult Entry","info_hash":"abcdef0123456789abcdef0123456789abcdef01","category":"501","size":2097152,"seeders":12,"leechers":3,"added":1700000000,"status":"trusted"}
        ]"#;
        let safe = parse_apibay_results(json, false).unwrap();
        assert_eq!(safe.len(), 1);
        assert_eq!(safe[0].id, "0123456789ABCDEF0123456789ABCDEF01234567");
        assert_eq!(safe[0].kind, "Applications");
        assert!(safe[0].verified);
        assert!(!safe[0].adult);
        assert!(safe[0].magnet.starts_with("magnet:?xt=urn:btih:0123456789ABCDEF"));

        let all = parse_apibay_results(json, true).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].kind, "XXX");
        assert!(all[1].adult);
    }

    #[test]
    fn parse_knaben_results_builds_fallback_magnet_and_filters_adult() {
        let json = r#"{"hits":[
            {"title":"Linux ISO","hash":"0123456789abcdef0123456789abcdef01234567","magnetUrl":null,"bytes":1000,"seeders":99,"peers":12,"date":"2026-01-01T00:00:00+00:00","trackerId":"1337x","category":"PC","categoryId":[4000000],"details":"https://1337x.to/torrent/1/linux/"},
            {"title":"Adult Clip","hash":"abcdef0123456789abcdef0123456789abcdef01","magnetUrl":"magnet:?xt=urn:btih:ABCDEF0123456789ABCDEF0123456789ABCDEF01&dn=Adult","bytes":2000,"seeders":50,"peers":5,"date":"2026-01-01T00:00:00+00:00","trackerId":"1337x","category":"XXX","categoryId":[5001000,5000000],"details":"https://1337x.to/torrent/2/adult/"}
        ]}"#;
        let (safe, more_safe) = parse_knaben_results(json, false).unwrap();
        assert!(!more_safe);
        assert_eq!(safe.len(), 1);
        assert_eq!(safe[0].site, "1337x");
        assert!(safe[0].magnet.starts_with("magnet:?xt=urn:btih:0123456789ABCDEF"));
        assert!(!safe[0].adult);

        let (all, _) = parse_knaben_results(json, true).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[1].adult);
        assert_eq!(all[1].kind, "XXX");
    }

    #[test]
    fn parse_iso_age_minutes_computes_delta_and_rejects_bad_dates() {
        let base = days_from_civil(2026, 12, 19) * 86_400 + 3600;
        assert_eq!(parse_iso_age_minutes("2026-12-19T00:00:00+00:00", base), 60);
        assert_eq!(parse_iso_age_minutes("2026-12-18T01:00:00+00:00", base), 1440);
        assert_eq!(parse_iso_age_minutes("not-a-date", base), -1);
    }
}