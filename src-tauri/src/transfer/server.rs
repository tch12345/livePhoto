use std::io::Write;
use std::net::{IpAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::error::CommandError;

pub(super) const SESSION_TTL_SECS: u64 = 600;
const MAX_CONCURRENT_REQUESTS: usize = 16;
pub(super) const MAX_HEADER_BYTES: usize = 16 * 1024;

/// A running server. It ends by itself after `SESSION_TTL_SECS`.
pub(super) struct Server {
    pub(super) port: u16,
    stop: Arc<AtomicBool>,
    active: Arc<AtomicBool>,
    in_flight: Arc<AtomicUsize>,
}

/// Counts a request as finished even if its handler panics.
struct InFlight(Arc<AtomicUsize>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Server {
    /// Listens on a random port and gives every connection its own thread.
    pub(super) fn start(
        host: &str,
        handle: impl Fn(TcpStream) -> std::io::Result<()> + Send + Sync + 'static,
    ) -> Result<Self, CommandError> {
        let failed = |error: std::io::Error| CommandError::new("transfer_failed", error);
        let address = if host == "127.0.0.1" { "127.0.0.1:0" } else { "0.0.0.0:0" };
        let listener = TcpListener::bind(address).map_err(failed)?;
        listener.set_nonblocking(true).map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let server = Self {
            port,
            stop: Arc::default(),
            active: Arc::new(AtomicBool::new(true)),
            in_flight: Arc::default(),
        };
        let (stop, active, in_flight) =
            (Arc::clone(&server.stop), Arc::clone(&server.active), Arc::clone(&server.in_flight));
        let handle = Arc::new(handle);
        thread::spawn(move || {
            let started = Instant::now();
            while !stop.load(Ordering::Relaxed)
                && started.elapsed() < Duration::from_secs(SESSION_TTL_SECS)
            {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if in_flight.load(Ordering::Relaxed) >= MAX_CONCURRENT_REQUESTS {
                            continue;
                        }
                        in_flight.fetch_add(1, Ordering::Relaxed);
                        let (handle, request) = (Arc::clone(&handle), InFlight(Arc::clone(&in_flight)));
                        thread::spawn(move || {
                            let _request = request;
                            let _ = handle(stream);
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(80));
                    }
                    Err(_) => break,
                }
            }
            active.store(false, Ordering::Relaxed);
        });
        Ok(server)
    }

    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub(super) fn is_active(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    /// A phone can still connect, or a request is still being handled.
    pub(super) fn is_busy(&self) -> bool {
        (self.is_active() && !self.stop.load(Ordering::Relaxed)) || self.in_flight.load(Ordering::Relaxed) > 0
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(super) fn lan_host() -> Result<String, CommandError> {
    detect_lan_ipv4()
        .ok_or_else(|| CommandError::new("transfer_no_network", "No local Wi-Fi/LAN IPv4 address"))
}

/// Asks the OS routing table which local IPv4 interface reaches the network (no packet is sent).
fn detect_lan_ipv4() -> Option<String> {
    for target in ["1.1.1.1:80", "192.168.1.1:80", "10.0.0.1:80"] {
        let Ok(socket) = UdpSocket::bind("0.0.0.0:0") else { continue };
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(addr) = socket.local_addr() {
            if let IpAddr::V4(ip) = addr.ip() {
                if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                    return Some(ip.to_string());
                }
            }
        }
    }
    None
}

pub(super) fn write_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    disposition: Option<&str>,
    body: &[u8],
    head_only: bool,
) -> std::io::Result<()> {
    write_head(stream, status, content_type, disposition, body.len() as u64)?;
    if !head_only {
        stream.write_all(body)?;
    }
    stream.flush()
}

/// Sends a file piece by piece. A video may be larger than what should be held in memory.
pub(super) fn write_file_response(
    stream: &mut TcpStream,
    content_type: &str,
    disposition: Option<&str>,
    path: &std::path::Path,
    head_only: bool,
) -> std::io::Result<()> {
    let mut file = std::fs::File::open(path)?;
    write_head(stream, "200 OK", content_type, disposition, file.metadata()?.len())?;
    if !head_only {
        std::io::copy(&mut file, stream)?;
    }
    stream.flush()
}

fn write_head(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    disposition: Option<&str>,
    length: u64,
) -> std::io::Result<()> {
    let mut header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {length}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n"
    );
    if let Some(disp) = disposition {
        header.push_str(&format!("Content-Disposition: {disp}\r\n"));
    }
    header.push_str("\r\n");
    stream.write_all(header.as_bytes())
}

pub(super) fn attachment_header(filename: &str) -> String {
    let safe: String = filename
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    format!("attachment; filename=\"{safe}\"")
}
