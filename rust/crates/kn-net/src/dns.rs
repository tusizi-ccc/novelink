//! Resolve host names with the system resolver and reuse recent successful addresses.
use std::io;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a successful lookup is reused without asking again.
const CACHE_FRESH: Duration = Duration::from_secs(600);
/// (host, looked up at, addresses); a handful of hosts at most.
static CACHE: Mutex<Vec<(String, Instant, Vec<IpAddr>)>> = Mutex::new(Vec::new());

pub fn resolve(host: &str, port: u16) -> io::Result<Vec<SocketAddr>> {
    if let Ok(ip) = host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let with_port = |ips: &[IpAddr]| ips.iter().map(|&ip| SocketAddr::new(ip, port)).collect::<Vec<_>>();
    let cached = cache().iter().find(|(h, _, _)| h == host).map(|(_, at, ips)| (*at, ips.clone()));
    if let Some((at, ips)) = &cached {
        if at.elapsed() < CACHE_FRESH {
            return Ok(with_port(ips));
        }
    }
    match (host, port).to_socket_addrs() {
        Ok(iter) => {
            let addrs: Vec<_> = iter.collect();
            let ips: Vec<IpAddr> = addrs.iter().map(|a| a.ip()).collect();
            let mut cache = cache();
            cache.retain(|(h, _, _)| h != host);
            cache.push((host.to_string(), Instant::now(), ips));
            Ok(addrs)
        }
        // Stale beats nothing: the CDN's addresses rarely change.
        Err(e) => cached.map(|(_, ips)| with_port(&ips)).ok_or(e),
    }
}

/// Drop the cached answer for `host` (none of its addresses accepted a connection).
pub fn forget(host: &str) {
    cache().retain(|(h, _, _)| h != host);
}

/// Keep all DNS answers, but try a failed edge last on the next connection.
pub(crate) fn failed(host: &str, ip: IpAddr) {
    if let Some((_, _, ips)) = cache().iter_mut().find(|(h, _, _)| h == host) {
        if let Some(i) = ips.iter().position(|a| *a == ip) {
            let ip = ips.remove(i);
            ips.push(ip);
        }
    }
}

pub(crate) fn succeeded(host: &str, ip: IpAddr) {
    if let Some((_, _, ips)) = cache().iter_mut().find(|(h, _, _)| h == host) {
        if let Some(i) = ips.iter().position(|a| *a == ip) {
            let ip = ips.remove(i);
            ips.insert(0, ip);
        }
    }
}

fn cache() -> std::sync::MutexGuard<'static, Vec<(String, Instant, Vec<IpAddr>)>> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_answer_is_reused_and_survives_a_failed_lookup() {
        // ".invalid" never resolves (RFC 2606), so any answer comes from the cache.
        let host = "kn-cache-test.invalid";
        let ip: IpAddr = "10.1.2.3".parse().unwrap();
        cache().push((host.to_string(), Instant::now(), vec![ip]));
        assert_eq!(resolve(host, 443).unwrap(), vec![SocketAddr::new(ip, 443)]);
        // Expired: the lookup fails, the stale answer is still used.
        if let Some(stale) = Instant::now().checked_sub(CACHE_FRESH * 2) {
            cache().iter_mut().find(|(h, _, _)| h == host).unwrap().1 = stale;
            assert_eq!(resolve(host, 80).unwrap(), vec![SocketAddr::new(ip, 80)]);
        }
        forget(host);
        assert!(cache().iter().all(|(h, _, _)| h != host));
    }

    #[test]
    fn ip_literals_skip_dns() {
        assert_eq!(resolve("127.0.0.1", 80).unwrap(), vec!["127.0.0.1:80".parse().unwrap()]);
        assert_eq!(resolve("[::1]", 80).unwrap(), vec!["[::1]:80".parse().unwrap()]);
    }
}
