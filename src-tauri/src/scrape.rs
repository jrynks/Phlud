//! Live BitTorrent UDP tracker scrape checker (BEP 15).
//!
//! Indexers often serve stale or missing seeder/leecher counts. This module
//! batches up to 74 info hashes per UDP datagram against multiple public
//! trackers in parallel and caches results briefly in memory so the UI can
//! display real-time swarm health.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rand::Rng;
use serde::Serialize;
use tokio::net::UdpSocket;
use tokio::time::timeout;

/// BEP 15 magic connection ID for the initial connect request.
const PROTOCOL_ID: u64 = 0x417_2710_1980;
const ACTION_CONNECT: u32 = 0;
const ACTION_SCRAPE: u32 = 2;

/// BEP 15 limits a single UDP scrape datagram to 74 info hashes (16 + 74*20 = 1496B).
const MAX_HASHES_PER_BATCH: usize = 74;
/// Maximum unique hashes accepted in one command invocation.
const MAX_HASHES_PER_CALL: usize = 300;
const TRACKER_TIMEOUT: Duration = Duration::from_secs(2);
const CACHE_TTL: Duration = Duration::from_secs(300);

const TRACKERS: &[&str] = &[
    "tracker.opentrackr.org:1337",
    "open.stealth.si:80",
    "tracker.torrent.eu.org:451",
    "open.demonii.com:1337",
];

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
pub struct PeerStats {
    pub seeders: u32,
    pub leechers: u32,
    pub completed: u32,
    pub trackers_responded: u8,
}

struct CachedEntry {
    stats: PeerStats,
    fetched_at: Instant,
}

pub struct ScrapeCache {
    entries: Mutex<HashMap<String, CachedEntry>>,
}

impl ScrapeCache {
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub fn get_fresh(&self, hash: &str) -> Option<PeerStats> {
        let map = self.entries.lock().unwrap();
        map.get(hash).and_then(|e| {
            if e.fetched_at.elapsed() < CACHE_TTL {
                Some(e.stats)
            } else {
                None
            }
        })
    }

    pub fn insert_all(&self, updates: &HashMap<String, PeerStats>) {
        let mut map = self.entries.lock().unwrap();
        // Periodically prune expired entries so memory stays bounded.
        if map.len() > 2_000 {
            map.retain(|_, v| v.fetched_at.elapsed() < CACHE_TTL);
        }
        let now = Instant::now();
        for (k, v) in updates {
            map.insert(
                k.clone(),
                CachedEntry {
                    stats: *v,
                    fetched_at: now,
                },
            );
        }
    }
}

/// Decode a 40-char hexadecimal SHA-1 info hash into 20 raw bytes.
pub fn decode_info_hash(hex: &str) -> Option<[u8; 20]> {
    let s = hex.trim();
    if s.len() != 40 {
        return None;
    }
    let bytes = s.as_bytes();
    let mut out = [0u8; 20];
    for i in 0..20 {
        let hi = hex_nibble(bytes[i * 2])?;
        let lo = hex_nibble(bytes[i * 2 + 1])?;
        out[i] = (hi << 4) | lo;
    }
    if out.iter().all(|&b| b == 0) {
        return None;
    }
    Some(out)
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn build_connect_packet(tx_id: u32) -> [u8; 16] {
    let mut buf = [0u8; 16];
    buf[0..8].copy_from_slice(&PROTOCOL_ID.to_be_bytes());
    buf[8..12].copy_from_slice(&ACTION_CONNECT.to_be_bytes());
    buf[12..16].copy_from_slice(&tx_id.to_be_bytes());
    buf
}

fn parse_connect_response(buf: &[u8], expected_tx: u32) -> Option<u64> {
    if buf.len() < 16 {
        return None;
    }
    let action = u32::from_be_bytes(buf[0..4].try_into().ok()?);
    let tx = u32::from_be_bytes(buf[4..8].try_into().ok()?);
    if action != ACTION_CONNECT || tx != expected_tx {
        return None;
    }
    Some(u64::from_be_bytes(buf[8..16].try_into().ok()?))
}

fn build_scrape_packet(conn_id: u64, tx_id: u32, hashes: &[[u8; 20]]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(16 + hashes.len() * 20);
    buf.extend_from_slice(&conn_id.to_be_bytes());
    buf.extend_from_slice(&ACTION_SCRAPE.to_be_bytes());
    buf.extend_from_slice(&tx_id.to_be_bytes());
    for h in hashes {
        buf.extend_from_slice(h);
    }
    buf
}

fn parse_scrape_response(
    buf: &[u8],
    expected_tx: u32,
    count: usize,
) -> Option<Vec<(u32, u32, u32)>> {
    if buf.len() < 8 + count * 12 {
        return None;
    }
    let action = u32::from_be_bytes(buf[0..4].try_into().ok()?);
    let tx = u32::from_be_bytes(buf[4..8].try_into().ok()?);
    if action != ACTION_SCRAPE || tx != expected_tx {
        return None;
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let off = 8 + i * 12;
        let seeders = u32::from_be_bytes(buf[off..off + 4].try_into().ok()?);
        let completed = u32::from_be_bytes(buf[off + 4..off + 8].try_into().ok()?);
        let leechers = u32::from_be_bytes(buf[off + 8..off + 12].try_into().ok()?);
        out.push((seeders, completed, leechers));
    }
    Some(out)
}

async fn scrape_tracker_batch(tracker: &str, hashes: &[[u8; 20]]) -> Option<Vec<(u32, u32, u32)>> {
    let addr = timeout(TRACKER_TIMEOUT, tokio::net::lookup_host(tracker))
        .await
        .ok()?
        .ok()?
        .find(|a| a.is_ipv4())?;

    let sock = UdpSocket::bind("0.0.0.0:0").await.ok()?;
    sock.connect(addr).await.ok()?;

    let (conn_tx, scrape_tx): (u32, u32) = {
        let mut rng = rand::rng();
        (rng.random(), rng.random())
    };

    // 1. Connect handshake.
    let connect_pkt = build_connect_packet(conn_tx);
    sock.send(&connect_pkt).await.ok()?;
    let mut recv_buf = [0u8; 2048];
    let n = timeout(TRACKER_TIMEOUT, sock.recv(&mut recv_buf))
        .await
        .ok()?
        .ok()?;
    let conn_id = parse_connect_response(&recv_buf[..n], conn_tx)?;

    // 2. Scrape batch.
    let scrape_pkt = build_scrape_packet(conn_id, scrape_tx, hashes);
    sock.send(&scrape_pkt).await.ok()?;
    let n = timeout(TRACKER_TIMEOUT, sock.recv(&mut recv_buf))
        .await
        .ok()?
        .ok()?;
    parse_scrape_response(&recv_buf[..n], scrape_tx, hashes.len())
}

/// Scrape live seeder/leecher/completed counts across public UDP trackers.
/// Returns a map from uppercase 40-char info hash to aggregated live stats.
pub async fn check_peers(
    cache: &ScrapeCache,
    hashes: Vec<String>,
    force: bool,
) -> HashMap<String, PeerStats> {
    let mut out = HashMap::new();
    let mut to_query: Vec<(String, [u8; 20])> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for raw in hashes {
        if to_query.len() >= MAX_HASHES_PER_CALL {
            break;
        }
        let upper = raw.trim().to_ascii_uppercase();
        if !seen.insert(upper.clone()) {
            continue;
        }
        let Some(decoded) = decode_info_hash(&upper) else {
            continue;
        };
        if !force {
            if let Some(cached) = cache.get_fresh(&upper) {
                out.insert(upper, cached);
                continue;
            }
        }
        to_query.push((upper, decoded));
    }

    if to_query.is_empty() {
        return out;
    }

    let mut fresh: HashMap<String, PeerStats> = HashMap::new();
    for chunk in to_query.chunks(MAX_HASHES_PER_BATCH) {
        let raw_hashes: Vec<[u8; 20]> = chunk.iter().map(|(_, h)| *h).collect();
        let mut handles = Vec::with_capacity(TRACKERS.len());
        for &tracker in TRACKERS {
            let batch = raw_hashes.clone();
            handles.push(tokio::spawn(async move {
                scrape_tracker_batch(tracker, &batch).await
            }));
        }

        let mut aggregated: Vec<PeerStats> = vec![
            PeerStats {
                seeders: 0,
                leechers: 0,
                completed: 0,
                trackers_responded: 0,
            };
            chunk.len()
        ];

        for h in handles {
            if let Ok(Some(rows)) = h.await {
                for (i, (seeders, completed, leechers)) in rows.into_iter().enumerate() {
                    let entry = &mut aggregated[i];
                    entry.trackers_responded = entry.trackers_responded.saturating_add(1);
                    if seeders > entry.seeders {
                        entry.seeders = seeders;
                    }
                    if leechers > entry.leechers {
                        entry.leechers = leechers;
                    }
                    if completed > entry.completed {
                        entry.completed = completed;
                    }
                }
            }
        }

        for ((hex, _), stats) in chunk.iter().zip(aggregated.into_iter()) {
            if stats.trackers_responded > 0 {
                fresh.insert(hex.clone(), stats);
            }
        }
    }

    cache.insert_all(&fresh);
    out.extend(fresh);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_info_hash_validates_hex_and_rejects_zero() {
        let decoded = decode_info_hash("0123456789abcdef0123456789abcdef01234567").unwrap();
        assert_eq!(decoded[0], 0x01);
        assert_eq!(decoded[19], 0x67);
        assert!(decode_info_hash("0000000000000000000000000000000000000000").is_none());
        assert!(decode_info_hash("short").is_none());
        assert!(decode_info_hash("zzzz456789abcdef0123456789abcdef01234567").is_none());
    }

    #[test]
    fn bep15_packet_encoding_and_decoding_round_trip() {
        let pkt = build_connect_packet(0x1234_5678);
        assert_eq!(&pkt[0..8], &PROTOCOL_ID.to_be_bytes());
        assert_eq!(u32::from_be_bytes(pkt[8..12].try_into().unwrap()), ACTION_CONNECT);
        assert_eq!(u32::from_be_bytes(pkt[12..16].try_into().unwrap()), 0x1234_5678);

        let mut conn_resp = [0u8; 16];
        conn_resp[0..4].copy_from_slice(&ACTION_CONNECT.to_be_bytes());
        conn_resp[4..8].copy_from_slice(&0x1234_5678u32.to_be_bytes());
        conn_resp[8..16].copy_from_slice(&0xAABB_CCDD_EEFF_0011u64.to_be_bytes());
        assert_eq!(
            parse_connect_response(&conn_resp, 0x1234_5678),
            Some(0xAABB_CCDD_EEFF_0011)
        );
        assert_eq!(parse_connect_response(&conn_resp, 999), None);

        let hash = decode_info_hash("2c6b6858d61da9543d4231a71db4b1c9264b0685").unwrap();
        let scrape_pkt = build_scrape_packet(0xAABB_CCDD_EEFF_0011, 42, &[hash]);
        assert_eq!(scrape_pkt.len(), 36);

        let mut scrape_resp = Vec::new();
        scrape_resp.extend_from_slice(&ACTION_SCRAPE.to_be_bytes());
        scrape_resp.extend_from_slice(&42u32.to_be_bytes());
        scrape_resp.extend_from_slice(&123u32.to_be_bytes()); // seeders
        scrape_resp.extend_from_slice(&456u32.to_be_bytes()); // completed
        scrape_resp.extend_from_slice(&7u32.to_be_bytes()); // leechers
        assert_eq!(
            parse_scrape_response(&scrape_resp, 42, 1),
            Some(vec![(123, 456, 7)])
        );
    }
}
