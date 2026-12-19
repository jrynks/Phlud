//! Additional public torrent search sources queried concurrently alongside
//! `snowfl.com`, `apibay.org`, and `api.knaben.org/v1`.
//!
//! Each source uses a plain HTTPS JSON or RSS endpoint with a short per-source
//! timeout so one slow or unavailable indexer never stalls the rest of search.

use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use regex::Regex;

use crate::client::HttpClient;
use crate::models::Torrent;
use crate::protocol;

pub const SOURCE_TIMEOUT: Duration = Duration::from_secs(6);

const SOLIDTORRENTS_PAGE_SIZE: u32 = 30;
const YTS_PAGE_SIZE: u32 = 20;

pub struct SourceBatch {
    pub results: Vec<Vec<Torrent>>,
    pub has_more: bool,
    pub any_ok: bool,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn build_magnet(info_hash: &str, name: &str) -> String {
    const TRACKERS: &[&str] = &[
        "udp://tracker.opentrackr.org:1337/announce",
        "udp://open.stealth.si:80/announce",
        "udp://tracker.torrent.eu.org:451/announce",
        "udp://exodus.desync.com:6969/announce",
        "udp://tracker.openbittorrent.com:6969/announce",
    ];
    let mut magnet = format!("magnet:?xt=urn:btih:{info_hash}&dn={}", protocol::enc(name));
    for t in TRACKERS {
        magnet.push_str("&tr=");
        magnet.push_str(&protocol::enc(t));
    }
    magnet
}

fn is_valid_btih(s: &str) -> bool {
    s.len() == 40
        && s.bytes().all(|b| b.is_ascii_hexdigit())
        && !s.bytes().all(|b| b == b'0')
}

fn is_adult_label(s: &str) -> bool {
    let lc = s.to_ascii_lowercase();
    lc.contains("xxx") || lc.contains("porn") || lc.contains("adult") || lc.contains("hentai")
}

fn age_from_unix(ts: i64, now: i64) -> i64 {
    if ts <= 0 {
        -1
    } else if ts > now {
        0
    } else {
        (now - ts) / 60
    }
}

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
pub fn parse_iso_age_minutes(iso: &str, now: i64) -> i64 {
    if iso.len() < 19 {
        return -1;
    }
    let b = iso.as_bytes();
    if b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return -1;
    }
    let Ok(y) = iso[0..4].parse::<i64>() else {
        return -1;
    };
    let Ok(m) = iso[5..7].parse::<u32>() else {
        return -1;
    };
    let Ok(d) = iso[8..10].parse::<u32>() else {
        return -1;
    };
    let Ok(hh) = iso[11..13].parse::<i64>() else {
        return -1;
    };
    let Ok(mm) = iso[14..16].parse::<i64>() else {
        return -1;
    };
    let Ok(ss) = iso[17..19].parse::<i64>() else {
        return -1;
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
        return -1;
    }
    let ts = days_from_civil(y, m, d) * 86_400 + hh * 3_600 + mm * 60 + ss;
    age_from_unix(ts, now)
}

/// Parse an RFC-2822 RSS `<pubDate>` (e.g. `Tue, 03 Nov 2009 07:03:00 -0000`
/// or `31 Mar 2011 20:51:29 +0200`) to minutes ago.
pub fn parse_rfc2822_age_minutes(raw: &str, now: i64) -> i64 {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(\d{1,2})\s+(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[a-z]*\s+(\d{4})\s+(\d{1,2}):(\d{2}):(\d{2})(?:\s+([+-]\d{4}))?",
        )
        .expect("valid regex")
    });
    let Some(c) = re.captures(raw) else {
        return -1;
    };
    let Ok(d) = c[1].parse::<u32>() else {
        return -1;
    };
    let m = match &c[2].to_ascii_lowercase()[..3] {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "aug" => 8,
        "sep" => 9,
        "oct" => 10,
        "nov" => 11,
        "dec" => 12,
        _ => return -1,
    };
    let Ok(y) = c[3].parse::<i64>() else {
        return -1;
    };
    let Ok(hh) = c[4].parse::<i64>() else {
        return -1;
    };
    let Ok(mm) = c[5].parse::<i64>() else {
        return -1;
    };
    let Ok(ss) = c[6].parse::<i64>() else {
        return -1;
    };
    if !(1..=31).contains(&d) || hh > 23 || mm > 59 || ss > 59 {
        return -1;
    }
    let mut ts = days_from_civil(y, m, d) * 86_400 + hh * 3_600 + mm * 60 + ss;
    if let Some(tz) = c.get(7).map(|m| m.as_str()) {
        if tz.len() == 5 {
            let sign = if tz.starts_with('-') { -1 } else { 1 };
            if let (Ok(th), Ok(tm)) = (tz[1..3].parse::<i64>(), tz[3..5].parse::<i64>()) {
                ts -= sign * (th * 3_600 + tm * 60);
            }
        }
    }
    age_from_unix(ts, now)
}

// ---------------------------------------------------------------------------
// Minimal RSS/XML helpers (no extra crate required)
// ---------------------------------------------------------------------------

fn unescape_xml(s: &str) -> String {
    let mut s = s.trim();
    if let Some(inner) = s.strip_prefix("<![CDATA[").and_then(|x| x.strip_suffix("]]>")) {
        s = inner;
    }
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&#039;", "'")
}

fn xml_tag(block: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let mut search_from = 0;
    while let Some(rel) = block[search_from..].find(&open) {
        let start = search_from + rel;
        let after = start + open.len();
        let next_ch = block.as_bytes().get(after).copied();
        if !matches!(next_ch, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\n') | Some(b'\r')) {
            search_from = after;
            continue;
        }
        let gt = block[after..].find('>')?;
        let content_start = after + gt + 1;
        let close = format!("</{tag}>");
        let end = block[content_start..].find(&close)?;
        return Some(unescape_xml(&block[content_start..content_start + end]));
    }
    None
}

fn rss_items(xml: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<item") {
        let after_item = &rest[start..];
        let Some(gt) = after_item.find('>') else {
            break;
        };
        let body = &after_item[gt + 1..];
        let Some(end) = body.find("</item>") else {
            break;
        };
        out.push(&body[..end]);
        rest = &body[end + 7..];
    }
    out
}

fn regex_capture<'a>(re: &Regex, text: &'a str, group: usize) -> Option<&'a str> {
    re.captures(text).and_then(|c| c.get(group)).map(|m| m.as_str())
}

// ---------------------------------------------------------------------------
// 1. SolidTorrents (`solidtorrents.to/api/v1/search`) — JSON, paginated
// ---------------------------------------------------------------------------

pub fn solidtorrents_url(query: &str, page: u32) -> String {
    format!(
        "https://solidtorrents.to/api/v1/search?q={}&sort=seeders&limit={SOLIDTORRENTS_PAGE_SIZE}&page={}",
        protocol::enc(query),
        page + 1
    )
}

pub fn parse_solidtorrents(body: &str, include_adult: bool) -> Result<(Vec<Torrent>, bool), String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid solidtorrents JSON: {e}"))?;
    let arr = value
        .get("results")
        .and_then(|v| v.as_array())
        .ok_or("solidtorrents missing results array")?;
    let has_more = value
        .get("pagination")
        .and_then(|p| p.get("hasNext"))
        .and_then(|v| v.as_bool())
        .unwrap_or(arr.len() >= SOLIDTORRENTS_PAGE_SIZE as usize);
    let now = now_secs();

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let name = protocol::simplified(item.get("title").and_then(|v| v.as_str()).unwrap_or(""));
        let hash = item
            .get("infohash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if name.is_empty() || !is_valid_btih(&hash) {
            continue;
        }
        let category = item.get("category").and_then(|v| v.as_i64()).unwrap_or(0);
        let adult = category == 10;
        if adult && !include_adult {
            continue;
        }
        let kind = match category {
            1 => "Video",
            2 => "Audio",
            3 => "E-books",
            4 => "Pictures",
            5 => "Applications",
            6 => "Games",
            7 => "Archive",
            10 => "XXX",
            _ => "",
        };
        let size = item
            .get("size")
            .and_then(|v| v.as_i64())
            .filter(|&s| s >= 0)
            .unwrap_or(-1);
        let seeders = item
            .get("seeders")
            .and_then(|v| v.as_i64())
            .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(-1);
        let leechers = item
            .get("leechers")
            .and_then(|v| v.as_i64())
            .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(-1);
        let age = item
            .get("createdAt")
            .or_else(|| item.get("updatedAt"))
            .and_then(|v| v.as_str())
            .map(|s| parse_iso_age_minutes(s, now))
            .unwrap_or(-1);
        let verified = item.get("verified").and_then(|v| v.as_bool()).unwrap_or(false);
        let id_str = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let page = if id_str.is_empty() {
            String::new()
        } else {
            format!("https://solidtorrents.to/torrents/{}", protocol::enc(id_str))
        };

        out.push(Torrent {
            magnet: build_magnet(&hash, &name),
            name,
            size,
            seeders,
            leechers,
            age,
            site: "solidtorrents".to_string(),
            kind: kind.to_string(),
            page,
            verified,
            adult,
            id: hash,
        });
    }
    Ok((out, has_more))
}

// ---------------------------------------------------------------------------
// 2. Torrents-CSV (`torrents-csv.com/service/search`) — JSON, page 0
// ---------------------------------------------------------------------------

pub fn torrentscsv_url(query: &str) -> String {
    format!(
        "https://torrents-csv.com/service/search?q={}&size=50",
        protocol::enc(query)
    )
}

pub fn parse_torrentscsv(body: &str) -> Result<Vec<Torrent>, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid torrents-csv JSON: {e}"))?;
    let arr = value
        .get("torrents")
        .and_then(|v| v.as_array())
        .ok_or("torrents-csv missing torrents array")?;
    let now = now_secs();

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let name = protocol::simplified(item.get("name").and_then(|v| v.as_str()).unwrap_or(""));
        let hash = item
            .get("infohash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if name.is_empty() || !is_valid_btih(&hash) {
            continue;
        }
        let size = item
            .get("size_bytes")
            .and_then(|v| v.as_i64())
            .filter(|&s| s >= 0)
            .unwrap_or(-1);
        let seeders = item
            .get("seeders")
            .and_then(|v| v.as_i64())
            .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(-1);
        let leechers = item
            .get("leechers")
            .and_then(|v| v.as_i64())
            .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
            .unwrap_or(-1);
        let age = item
            .get("created_unix")
            .and_then(|v| v.as_i64())
            .map(|ts| age_from_unix(ts, now))
            .unwrap_or(-1);

        out.push(Torrent {
            magnet: build_magnet(&hash, &name),
            name,
            size,
            seeders,
            leechers,
            age,
            site: "torrentscsv".to_string(),
            kind: String::new(),
            page: String::new(),
            verified: false,
            adult: false,
            id: hash,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 3. YTS (`movies-api.accel.li/api/v2/list_movies.json`) — JSON, paginated
// ---------------------------------------------------------------------------

pub fn yts_url(query: &str, page: u32) -> String {
    format!(
        "https://movies-api.accel.li/api/v2/list_movies.json?query_term={}&limit={YTS_PAGE_SIZE}&page={}&sort_by=seeds",
        protocol::enc(query),
        page + 1
    )
}

pub fn parse_yts(body: &str) -> Result<(Vec<Torrent>, bool), String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid YTS JSON: {e}"))?;
    let data = value.get("data").ok_or("YTS missing data object")?;
    let movie_count = data.get("movie_count").and_then(|v| v.as_u64()).unwrap_or(0);
    let page_num = data.get("page_number").and_then(|v| v.as_u64()).unwrap_or(1);
    let has_more = page_num * YTS_PAGE_SIZE as u64 <= movie_count && movie_count > YTS_PAGE_SIZE as u64;

    let Some(movies) = data.get("movies").and_then(|v| v.as_array()) else {
        return Ok((Vec::new(), false));
    };
    let now = now_secs();
    let mut out = Vec::new();
    for m in movies {
        let title = protocol::simplified(
            m.get("title_long")
                .or_else(|| m.get("title"))
                .and_then(|v| v.as_str())
                .unwrap_or(""),
        );
        let page = m
            .get("url")
            .and_then(|v| v.as_str())
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            .unwrap_or("");
        let Some(torrents) = m.get("torrents").and_then(|v| v.as_array()) else {
            continue;
        };
        for tr in torrents {
            let hash = tr
                .get("hash")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_ascii_uppercase();
            if title.is_empty() || !is_valid_btih(&hash) {
                continue;
            }
            let quality = tr.get("quality").and_then(|v| v.as_str()).unwrap_or("");
            let kind_tag = tr.get("type").and_then(|v| v.as_str()).unwrap_or("");
            let codec = tr.get("video_codec").and_then(|v| v.as_str()).unwrap_or("");
            let suffix: Vec<&str> = [quality, kind_tag, codec]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect();
            let name = if suffix.is_empty() {
                title.clone()
            } else {
                format!("{title} [{}]", suffix.join(" "))
            };
            let size = tr
                .get("size_bytes")
                .and_then(|v| v.as_i64())
                .filter(|&s| s >= 0)
                .unwrap_or(-1);
            let seeders = tr
                .get("seeds")
                .and_then(|v| v.as_i64())
                .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
                .unwrap_or(-1);
            let leechers = tr
                .get("peers")
                .and_then(|v| v.as_i64())
                .map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32)
                .unwrap_or(-1);
            let age = tr
                .get("date_uploaded_unix")
                .and_then(|v| v.as_i64())
                .map(|ts| age_from_unix(ts, now))
                .unwrap_or(-1);

            out.push(Torrent {
                magnet: build_magnet(&hash, &name),
                name,
                size,
                seeders,
                leechers,
                age,
                site: "yts".to_string(),
                kind: "Movies".to_string(),
                page: page.to_string(),
                verified: true,
                adult: false,
                id: hash,
            });
        }
    }
    Ok((out, has_more))
}

// ---------------------------------------------------------------------------
// 4 & 5. Nyaa.si & Sukebei Nyaa — RSS XML, page 0
// ---------------------------------------------------------------------------

pub fn nyaa_url(query: &str, adult_site: bool) -> String {
    let host = if adult_site { "sukebei.nyaa.si" } else { "nyaa.si" };
    format!("https://{host}/?page=rss&q={}", protocol::enc(query))
}

pub fn parse_nyaa_rss(xml: &str, adult_site: bool) -> Result<Vec<Torrent>, String> {
    if !xml.contains("<rss") && !xml.contains("<item") {
        return Err("invalid nyaa RSS response".to_string());
    }
    let now = now_secs();
    let site = if adult_site { "sukebei" } else { "nyaasi" };
    let mut out = Vec::new();
    for item in rss_items(xml) {
        let name = protocol::simplified(&xml_tag(item, "title").unwrap_or_default());
        let hash = xml_tag(item, "nyaa:infoHash")
            .unwrap_or_default()
            .trim()
            .to_ascii_uppercase();
        if name.is_empty() || !is_valid_btih(&hash) {
            continue;
        }
        let seeders = xml_tag(item, "nyaa:seeders")
            .and_then(|s| s.trim().parse::<i32>().ok())
            .unwrap_or(-1);
        let leechers = xml_tag(item, "nyaa:leechers")
            .and_then(|s| s.trim().parse::<i32>().ok())
            .unwrap_or(-1);
        let size = xml_tag(item, "nyaa:size")
            .map(|s| protocol::parse_size(&s))
            .unwrap_or(-1);
        let kind = xml_tag(item, "nyaa:category").unwrap_or_default();
        let verified = xml_tag(item, "nyaa:trusted")
            .map(|s| s.eq_ignore_ascii_case("yes"))
            .unwrap_or(false);
        let page = xml_tag(item, "guid")
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            .unwrap_or_default();
        let age = xml_tag(item, "pubDate")
            .map(|d| parse_rfc2822_age_minutes(&d, now))
            .unwrap_or(-1);

        out.push(Torrent {
            magnet: build_magnet(&hash, &name),
            name,
            size,
            seeders,
            leechers,
            age,
            site: site.to_string(),
            kind,
            page,
            verified,
            adult: adult_site,
            id: hash,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 6. BT4G (`bt4gprx.com/search?...&orderby=seeders&page=rss`) — RSS XML
// ---------------------------------------------------------------------------

pub fn bt4g_url(query: &str) -> String {
    format!(
        "https://bt4gprx.com/search?q={}&orderby=seeders&page=rss",
        protocol::enc(query)
    )
}

pub fn parse_bt4g_rss(xml: &str, include_adult: bool) -> Result<Vec<Torrent>, String> {
    if !xml.contains("<rss") && !xml.contains("<item") {
        return Err("invalid bt4g RSS response".to_string());
    }
    let now = now_secs();
    let mut out = Vec::new();
    for item in rss_items(xml) {
        let name = protocol::simplified(&xml_tag(item, "title").unwrap_or_default());
        let link = xml_tag(item, "link").unwrap_or_default();
        if name.is_empty() || !link.starts_with("magnet:?") {
            continue;
        }
        let desc = xml_tag(item, "description").unwrap_or_default();
        let parts: Vec<&str> = desc.split("<br>").map(str::trim).collect();
        let size = parts
            .get(1)
            .map(|s| protocol::parse_size(s))
            .unwrap_or(-1);
        let kind = parts.get(2).copied().unwrap_or("").to_string();
        let adult = is_adult_label(&kind);
        if adult && !include_adult {
            continue;
        }
        let page = xml_tag(item, "guid")
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            .unwrap_or_default();
        let age = xml_tag(item, "pubDate")
            .map(|d| parse_rfc2822_age_minutes(&d, now))
            .unwrap_or(-1);
        let id = protocol::torrent_id(&link, &page);

        out.push(Torrent {
            name,
            size,
            seeders: -1,
            leechers: -1,
            age,
            site: "bt4g".to_string(),
            kind,
            page,
            magnet: link,
            verified: false,
            adult,
            id,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 7. TorrentDownload (`www.torrentdownload.info/feed?q=...`) — RSS XML
// ---------------------------------------------------------------------------

pub fn torrentdownload_url(query: &str) -> String {
    format!(
        "https://www.torrentdownload.info/feed?q={}",
        protocol::enc(query)
    )
}

pub fn parse_torrentdownload_rss(xml: &str, include_adult: bool) -> Result<Vec<Torrent>, String> {
    static SIZE_RE: OnceLock<Regex> = OnceLock::new();
    static SEEDS_RE: OnceLock<Regex> = OnceLock::new();
    static PEERS_RE: OnceLock<Regex> = OnceLock::new();
    static HASH_RE: OnceLock<Regex> = OnceLock::new();

    if !xml.contains("<rss") && !xml.contains("<item") {
        return Err("invalid torrentdownload RSS response".to_string());
    }
    let size_re =
        SIZE_RE.get_or_init(|| Regex::new(r"(?i)Size:\s*([0-9.,]+\s*[KMGTP]?i?B)").expect("regex"));
    let seeds_re = SEEDS_RE.get_or_init(|| Regex::new(r"(?i)Seeds:\s*(\d+)").expect("regex"));
    let peers_re = PEERS_RE.get_or_init(|| Regex::new(r"(?i)Peers:\s*(\d+)").expect("regex"));
    let hash_re =
        HASH_RE.get_or_init(|| Regex::new(r"(?i)Hash:\s*([A-Fa-f0-9]{40})").expect("regex"));

    let now = now_secs();
    let mut out = Vec::new();
    for item in rss_items(xml) {
        let name = protocol::simplified(&xml_tag(item, "title").unwrap_or_default());
        let desc = xml_tag(item, "description").unwrap_or_default();
        let hash = regex_capture(hash_re, &desc, 1)
            .unwrap_or("")
            .to_ascii_uppercase();
        if name.is_empty() || !is_valid_btih(&hash) {
            continue;
        }
        let kind = xml_tag(item, "category").unwrap_or_default();
        let adult = is_adult_label(&kind);
        if adult && !include_adult {
            continue;
        }
        let size = regex_capture(size_re, &desc, 1)
            .map(protocol::parse_size)
            .unwrap_or(-1);
        let seeders = regex_capture(seeds_re, &desc, 1)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(-1);
        let leechers = regex_capture(peers_re, &desc, 1)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(-1);
        let page = xml_tag(item, "link")
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            .unwrap_or_default();
        let age = xml_tag(item, "pubDate")
            .map(|d| parse_rfc2822_age_minutes(&d, now))
            .unwrap_or(-1);

        out.push(Torrent {
            magnet: build_magnet(&hash, &name),
            name,
            size,
            seeders,
            leechers,
            age,
            site: "torrentdownload".to_string(),
            kind,
            page,
            verified: false,
            adult,
            id: hash,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 8. Tokyo Toshokan (`www.tokyotosho.info/rss.php?terms=...`) — RSS XML
// ---------------------------------------------------------------------------

pub fn tokyotosho_url(query: &str) -> String {
    format!(
        "https://www.tokyotosho.info/rss.php?terms={}",
        protocol::enc(query)
    )
}

pub fn parse_tokyotosho_rss(xml: &str, include_adult: bool) -> Result<Vec<Torrent>, String> {
    static SIZE_RE: OnceLock<Regex> = OnceLock::new();
    static PAGE_RE: OnceLock<Regex> = OnceLock::new();

    if !xml.contains("<rss") && !xml.contains("<item") {
        return Err("invalid tokyotosho RSS response".to_string());
    }
    let size_re =
        SIZE_RE.get_or_init(|| Regex::new(r"(?i)Size:\s*([0-9.,]+\s*[KMGTP]?i?B)").expect("regex"));
    let page_re = PAGE_RE.get_or_init(|| {
        Regex::new(r#"https://www\.tokyotosho\.info/details\.php\?id=\d+"#).expect("regex")
    });
    let now = now_secs();
    let mut out = Vec::new();
    for item in rss_items(xml) {
        let name = protocol::simplified(&xml_tag(item, "title").unwrap_or_default());
        let desc = xml_tag(item, "description").unwrap_or_default();
        let Some(magnet) = protocol::extract_magnet(&desc) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let kind = xml_tag(item, "category").unwrap_or_default();
        let adult = is_adult_label(&kind);
        if adult && !include_adult {
            continue;
        }
        let size = regex_capture(size_re, &desc, 1)
            .map(protocol::parse_size)
            .unwrap_or(-1);
        let page = regex_capture(page_re, &desc, 0)
            .unwrap_or("")
            .to_string();
        let age = xml_tag(item, "pubDate")
            .map(|d| parse_rfc2822_age_minutes(&d, now))
            .unwrap_or(-1);
        let id = protocol::torrent_id(&magnet, &page);

        out.push(Torrent {
            name,
            size,
            seeders: -1,
            leechers: -1,
            age,
            site: "tokyotosho".to_string(),
            kind,
            page,
            magnet,
            verified: false,
            adult,
            id,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// 9. SubsPlease (`subsplease.org/api/?f=search&tz=UTC&s=...`) — JSON, page 0
// ---------------------------------------------------------------------------

pub fn subsplease_url(query: &str) -> String {
    format!(
        "https://subsplease.org/api/?f=search&tz=UTC&s={}",
        protocol::enc(query)
    )
}

pub fn parse_subsplease(body: &str) -> Result<Vec<Torrent>, String> {
    let value: serde_json::Value =
        serde_json::from_str(body).map_err(|e| format!("invalid subsplease JSON: {e}"))?;
    let Some(map) = value.as_object() else {
        return Ok(Vec::new());
    };
    let now = now_secs();
    let mut out = Vec::new();
    for (release_key, entry) in map {
        let base_name = protocol::simplified(release_key);
        let age = entry
            .get("release_date")
            .and_then(|v| v.as_str())
            .map(|d| parse_rfc2822_age_minutes(d, now))
            .unwrap_or(-1);
        let Some(downloads) = entry.get("downloads").and_then(|v| v.as_array()) else {
            continue;
        };
        for dl in downloads {
            let magnet = dl
                .get("magnet")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            if !magnet.starts_with("magnet:?") {
                continue;
            }
            let res = dl.get("res").and_then(|v| v.as_str()).unwrap_or("");
            let name = if res.is_empty() {
                format!("[SubsPlease] {base_name}")
            } else {
                format!("[SubsPlease] {base_name} ({res}p)")
            };
            let id = protocol::torrent_id(&magnet, &name);
            out.push(Torrent {
                name,
                size: -1,
                seeders: -1,
                leechers: -1,
                age,
                site: "subsplease".to_string(),
                kind: "Anime".to_string(),
                page: "https://subsplease.org/".to_string(),
                magnet,
                verified: true,
                adult: false,
                id,
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Concurrent fan-out helper
// ---------------------------------------------------------------------------

pub async fn search_extra_sources(
    http: &HttpClient,
    query: &str,
    page: u32,
    include_adult: bool,
    disabled_sites: &HashSet<String>,
) -> SourceBatch {
    let enabled = |site: &str| !disabled_sites.contains(site);

    let solid_url = solidtorrents_url(query, page);
    let yts_u = yts_url(query, page);
    let tcsv_url = torrentscsv_url(query);
    let nyaa_u = nyaa_url(query, false);
    let sukebei_u = nyaa_url(query, true);
    let bt4g_u = bt4g_url(query);
    let td_u = torrentdownload_url(query);
    let tt_u = tokyotosho_url(query);
    let sp_u = subsplease_url(query);

    let solid_fut = async {
        if !enabled("solidtorrents") {
            return None;
        }
        let body = http.fast_get(&solid_url, SOURCE_TIMEOUT).await.ok()?;
        parse_solidtorrents(&body, include_adult).ok()
    };

    let yts_fut = async {
        if !enabled("yts") {
            return None;
        }
        let body = http.fast_get(&yts_u, SOURCE_TIMEOUT).await.ok()?;
        parse_yts(&body).ok()
    };

    let tcsv_fut = async {
        if page > 0 || !enabled("torrentscsv") {
            return None;
        }
        let body = http.fast_get(&tcsv_url, SOURCE_TIMEOUT).await.ok()?;
        parse_torrentscsv(&body).ok()
    };

    let nyaa_fut = async {
        if page > 0 || !enabled("nyaasi") {
            return None;
        }
        let body = http.fast_get(&nyaa_u, SOURCE_TIMEOUT).await.ok()?;
        parse_nyaa_rss(&body, false).ok()
    };

    let sukebei_fut = async {
        if page > 0 || !include_adult || !enabled("sukebei") {
            return None;
        }
        let body = http.fast_get(&sukebei_u, SOURCE_TIMEOUT).await.ok()?;
        parse_nyaa_rss(&body, true).ok()
    };

    let bt4g_fut = async {
        if page > 0 || !enabled("bt4g") {
            return None;
        }
        let body = http.fast_get(&bt4g_u, SOURCE_TIMEOUT).await.ok()?;
        parse_bt4g_rss(&body, include_adult).ok()
    };

    let td_fut = async {
        if page > 0 || !enabled("torrentdownload") {
            return None;
        }
        let body = http.fast_get(&td_u, SOURCE_TIMEOUT).await.ok()?;
        parse_torrentdownload_rss(&body, include_adult).ok()
    };

    let tt_fut = async {
        if page > 0 || !enabled("tokyotosho") {
            return None;
        }
        let body = http.fast_get(&tt_u, SOURCE_TIMEOUT).await.ok()?;
        parse_tokyotosho_rss(&body, include_adult).ok()
    };

    let sp_fut = async {
        if page > 0 || !enabled("subsplease") {
            return None;
        }
        let body = http.fast_get(&sp_u, SOURCE_TIMEOUT).await.ok()?;
        parse_subsplease(&body).ok()
    };

    let (solid, yts, tcsv, nyaa, sukebei, bt4g, td, tt, sp) = tokio::join!(
        solid_fut, yts_fut, tcsv_fut, nyaa_fut, sukebei_fut, bt4g_fut, td_fut, tt_fut, sp_fut
    );

    let mut has_more = false;
    let mut results = Vec::new();
    let mut any_ok = false;

    if let Some((list, more)) = solid {
        any_ok = true;
        has_more |= more;
        results.push(list);
    }
    if let Some((list, more)) = yts {
        any_ok = true;
        has_more |= more;
        results.push(list);
    }
    for maybe in [tcsv, nyaa, sukebei, bt4g, td, tt, sp] {
        if let Some(list) = maybe {
            any_ok = true;
            results.push(list);
        }
    }

    SourceBatch {
        results,
        has_more,
        any_ok,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rfc2822_handles_weekday_and_bare_formats() {
        let base = days_from_civil(2026, 12, 19) * 86_400 + 3_600;
        assert_eq!(parse_rfc2822_age_minutes("Sat, 19 Dec 2026 00:00:00 -0000", base), 60);
        assert_eq!(parse_rfc2822_age_minutes("19 Dec 2026 02:00:00 +0200", base), 60);
        assert_eq!(parse_rfc2822_age_minutes("garbage", base), -1);
    }

    #[test]
    fn parse_solidtorrents_filters_adult_category() {
        let json = r#"{"pagination":{"hasNext":true},"results":[
            {"id":"a1","infohash":"0123456789abcdef0123456789abcdef01234567","title":"Ubuntu","size":1000,"category":5,"seeders":10,"leechers":2,"verified":true,"updatedAt":"2026-01-01T00:00:00Z"},
            {"id":"a2","infohash":"abcdef0123456789abcdef0123456789abcdef01","title":"Adult","size":2000,"category":10,"seeders":5,"leechers":1,"verified":false,"updatedAt":"2026-01-01T00:00:00Z"}
        ]}"#;
        let (safe, more) = parse_solidtorrents(json, false).unwrap();
        assert!(more);
        assert_eq!(safe.len(), 1);
        assert_eq!(safe[0].site, "solidtorrents");
        assert!(safe[0].verified);

        let (all, _) = parse_solidtorrents(json, true).unwrap();
        assert_eq!(all.len(), 2);
        assert!(all[1].adult);
    }

    #[test]
    fn parse_torrentscsv_extracts_entries() {
        let json = r#"{"torrents":[{"infohash":"29f629d0586efe2f2327ecd7dbc63797437aacde","name":"Course","size_bytes":1234,"created_unix":1700000000,"seeders":9,"leechers":1}]}"#;
        let list = parse_torrentscsv(json).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].site, "torrentscsv");
        assert_eq!(list[0].size, 1234);
        assert_eq!(list[0].seeders, 9);
    }

    #[test]
    fn parse_yts_extracts_movie_torrents() {
        let json = r#"{"data":{"movie_count":1,"page_number":1,"movies":[{"title_long":"Inception (2010)","url":"https://yts.lt/movies/inception","torrents":[{"hash":"CE9156EB497762F8B7577B71C0647A4B0C3423E1","quality":"1080p","type":"bluray","video_codec":"x264","seeds":50,"peers":5,"size_bytes":999,"date_uploaded_unix":1700000000}]}]}}"#;
        let (list, more) = parse_yts(json).unwrap();
        assert!(!more);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].site, "yts");
        assert!(list[0].name.contains("1080p"));
        assert!(list[0].verified);
    }

    #[test]
    fn parse_nyaa_and_sukebei_rss() {
        let xml = r#"<rss><channel><item>
            <title>Sample Release</title>
            <guid>https://nyaa.si/view/1</guid>
            <pubDate>Tue, 03 Nov 2009 07:03:00 -0000</pubDate>
            <nyaa:seeders>12</nyaa:seeders><nyaa:leechers>3</nyaa:leechers>
            <nyaa:infoHash>45008e48c8800b7d7643337b2e70a634e4c69f6a</nyaa:infoHash>
            <nyaa:category>Anime - English</nyaa:category>
            <nyaa:size>624.0 MiB</nyaa:size>
            <nyaa:trusted>Yes</nyaa:trusted>
        </item></channel></rss>"#;
        let safe = parse_nyaa_rss(xml, false).unwrap();
        assert_eq!(safe.len(), 1);
        assert_eq!(safe[0].site, "nyaasi");
        assert!(safe[0].verified);
        assert!(!safe[0].adult);

        let adult = parse_nyaa_rss(xml, true).unwrap();
        assert_eq!(adult[0].site, "sukebei");
        assert!(adult[0].adult);
    }

    #[test]
    fn parse_bt4g_torrentdownload_tokyotosho_and_subsplease() {
        let bt4g = r#"<rss><channel><item><title>Ubuntu ISO</title><link>magnet:?xt=urn:btih:B4B557E487291ECE39D2874F58E4B5FA9C8F06EC&amp;dn=u</link><guid>https://bt4gprx.com/magnet/x</guid><pubDate>Thu, 23 Apr 2026 20:58:41 -0000</pubDate><description><![CDATA[Ubuntu ISO<br>6.07GB<br>Archive file<br>b4b557e487291ece39d2874f58e4b5fa9c8f06ec]]></description></item></channel></rss>"#;
        assert_eq!(parse_bt4g_rss(bt4g, false).unwrap().len(), 1);

        let td = r#"<rss><channel><item><title>Ubuntu</title><link>https://www.torrentdownload.info/1</link><pubDate>31 Mar 2011 20:51:29 +0200</pubDate><category>Software</category><description>Size: 697.57 MB Seeds: 43 , Peers: 9 Hash: A1425E0D6630336CDD9FB320F3FFF1030098975A</description></item></channel></rss>"#;
        let td_res = parse_torrentdownload_rss(td, false).unwrap();
        assert_eq!(td_res[0].seeders, 43);
        assert_eq!(td_res[0].leechers, 9);

        let tt = r#"<rss><channel><item><category>Music</category><title>OST</title><pubDate>Thu, 23 Apr 2026 20:58:41 -0000</pubDate><description><![CDATA[<a href="magnet:?xt=urn:btih:AXXNJJELKLSA7VEKOKODPF6H2JNNL7SV">M</a> <a href="https://www.tokyotosho.info/details.php?id=1753250">T</a> Size: 1.24TB]]></description></item></channel></rss>"#;
        let tt_res = parse_tokyotosho_rss(tt, false).unwrap();
        assert_eq!(tt_res[0].site, "tokyotosho");
        assert!(tt_res[0].size > 0);

        let sp = r#"{"Show - 01":{"release_date":"Sun, 27 Sep 2026 19:50:17 +0300","downloads":[{"res":"1080","magnet":"magnet:?xt=urn:btih:7MQKREFLWT6YWI7ZNTB434YSGIXXTORD"}]}}"#;
        let sp_res = parse_subsplease(sp).unwrap();
        assert_eq!(sp_res[0].site, "subsplease");
        assert!(sp_res[0].name.contains("1080p"));
    }
}
