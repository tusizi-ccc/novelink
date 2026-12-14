use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

use crate::error::NetError;

/// All requests share a single verified TLS configuration and session cache.
pub fn tls_config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG.get_or_init(|| {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        Arc::new(
            ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth(),
        )
    }).clone()
}

/// Either a plain TCP socket (`http://`/`ws://`, used for the fake test
/// server) or a TLS-wrapped one (`https://`/`wss://`, the real server). The
/// URL scheme alone decides which: see `connect()`.
pub enum NetStream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl NetStream {
    pub fn connect(
        host: &str,
        port: u16,
        secure: bool,
        connect_timeout: Duration,
        tls: Arc<ClientConfig>,
    ) -> Result<Self, NetError> {
        let deadline = Instant::now() + connect_timeout;
        let mut last_err = NetError::network("连接失败");
        let addresses = crate::dns::resolve(host, port)?;
        let eligible = secure && port == 443 && matches!(host, "n.novelia.cc" | "n-cdn.novelia.cc");
        let mut preferred = eligible.then(|| crate::ech::config(host, false, deadline)).flatten();
        let mut tried_lookup = preferred.is_some();
        let mut ech = preferred.clone();
        let mut index = 0;
        while let Some(&candidate) = addresses.get(index) {
            index += 1;
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(NetError::Timeout);
            }
            let attempt = left.min(Duration::from_secs(8));
            let connected = (|| {
                let tcp = TcpStream::connect_timeout(&candidate, attempt)?;
                tcp.set_nodelay(true).ok();
                tcp.set_read_timeout(Some(attempt)).ok();
                tcp.set_write_timeout(Some(attempt)).ok();
                if !secure {
                    return Ok(NetStream::Plain(tcp));
                }
                let server_name = ServerName::try_from(host.to_string())
                    .map_err(|_| NetError::protocol("无效的服务器主机名"))?;
                let conn = ClientConnection::new(ech.as_ref().unwrap_or(&tls).clone(), server_name)
                    .map_err(|e| NetError::network(format!("TLS 初始化失败: {e}")))?;
                let mut owned = StreamOwned::new(conn, tcp);
                owned.conn.complete_io(&mut owned.sock)?;
                if ech.is_some() {
                    log::info!("[net] {host} TLS ECH: {:?}", owned.conn.ech_status());
                }
                Ok(NetStream::Tls(Box::new(owned)))
            })();
            match connected {
                Ok(stream) => return Ok(stream),
                Err(error) => {
                    log::warn!("[net] {host} ({candidate}) TCP/TLS: {error}");
                    // 只重试握手，尚未发送 HTTP 请求。继续按原域名验证证书。
                    if eligible && !tried_lookup {
                        tried_lookup = true;
                        ech = crate::ech::config(host, true, deadline);
                        preferred = ech.clone();
                        if ech.is_some() {
                            index -= 1;
                            continue;
                        }
                    } else if ech.take().is_some() {
                        index -= 1;
                        continue;
                    }
                    ech = preferred.clone();
                    crate::dns::failed(host, candidate.ip());
                    last_err = error;
                }
            }
        }
        crate::dns::forget(host);
        Err(last_err)
    }

    pub(crate) fn peer_addr(&self) -> io::Result<std::net::SocketAddr> {
        match self {
            NetStream::Plain(s) => s.peer_addr(),
            NetStream::Tls(s) => s.get_ref().peer_addr(),
        }
    }

    pub fn try_clone_raw(&self) -> io::Result<TcpStream> {
        match self {
            NetStream::Plain(s) => s.try_clone(),
            NetStream::Tls(s) => s.get_ref().try_clone(),
        }
    }

    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            NetStream::Plain(s) => s.set_read_timeout(timeout),
            NetStream::Tls(s) => s.get_ref().set_read_timeout(timeout),
        }
    }

    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            NetStream::Plain(s) => s.set_write_timeout(timeout),
            NetStream::Tls(s) => s.get_ref().set_write_timeout(timeout),
        }
    }
}

impl Read for NetStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            NetStream::Plain(s) => s.read(buf),
            NetStream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for NetStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            NetStream::Plain(s) => s.write(buf),
            NetStream::Tls(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            NetStream::Plain(s) => s.flush(),
            NetStream::Tls(s) => s.flush(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tls_config_is_shared() {
        assert!(Arc::ptr_eq(&tls_config(), &tls_config()));
    }
}
