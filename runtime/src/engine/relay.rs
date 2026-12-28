//! Session-local relay for a hash-verified snapshot. No destination is read from the guest.
use std::{
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    ops::Range,
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_PACKET: usize = 65_507;
const MAX_CONNECTIONS: usize = 4;
const SOCKET: &str = "dn-relay.sock";

fn valid_host(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.starts_with(|c: char| c.is_ascii_alphabetic()))
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn dex_host(dex: &[u8]) -> Option<&str> {
    if !dex.starts_with(b"dex\n") {
        return None;
    }
    let word = |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().unwrap()) as usize;
    let count = word(dex.get(56..60)?);
    let offset = word(dex.get(60..64)?);
    let ids = dex.get(offset..)?.get(..count.checked_mul(4)?)?;
    // Only complete ASCII string_data_items can match. Their UTF-16 length is
    // their byte count and fits in at most two ULEB128 bytes.
    let mut strings = ids.chunks_exact(4).filter_map(|id| {
        let (&first, rest) = dex.get(word(id)..)?.split_first()?;
        let (len, bytes) = if first < 128 {
            (first as usize, rest)
        } else {
            let (&next, rest) = rest.split_first()?;
            (usize::from(first & 127) + (usize::from(next) << 7), rest)
        };
        if len > 262 || bytes.get(len) != Some(&0) {
            return None;
        }
        std::str::from_utf8(&bytes[..len]).ok()
    });
    let mut hosts = strings
        .clone()
        .filter_map(|s| s.strip_suffix(":4433"))
        .filter(|s| valid_host(s));
    let host = hosts.next()?;
    if hosts.any(|other| !other.eq_ignore_ascii_case(host)) {
        return None;
    }
    strings
        .any(|s| {
            s.strip_prefix("https://").is_some_and(|origin| {
                origin
                    .strip_suffix('/')
                    .unwrap_or(origin)
                    .eq_ignore_ascii_case(host)
            })
        })
        .then_some(host)
}

fn public_peer(addresses: impl Iterator<Item = Ipv4Addr>) -> Option<SocketAddrV4> {
    let mut peer = None;
    for ip in addresses {
        // Exclude special-use blocks, including shared, documentation, benchmark,
        // protocol assignment, AS112, multicast and reserved addresses.
        if matches!(
            ip.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [192, 31, 196, _]
                | [192, 52, 193, _]
                | [192, 88, 99, _]
                | [192, 175, 48, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ) || peer.is_some_and(|previous| previous != ip)
        {
            return None;
        }
        peer = Some(ip);
    }
    Some(SocketAddrV4::new(peer?, 4433))
}

fn wait_for_lookup(child: &mut Child, stop: &AtomicBool) -> io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err(io::ErrorKind::AddrNotAvailable.into()),
            Ok(None) if !stop.load(Ordering::Relaxed) && Instant::now() < deadline => {
                thread::park_timeout(Duration::from_millis(10));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }
}

fn resolve(host: &str, stop: &AtomicBool) -> io::Result<SocketAddrV4> {
    // Blocking getaddrinfo cannot be cancelled on drop. Isolate the host lookup
    // in a single, time-limited system process with no inherited I/O.
    #[cfg(target_os = "macos")]
    let command = ["/usr/bin/dscacheutil", "-q", "host", "-a", "name"];
    #[cfg(not(target_os = "macos"))]
    let command = ["/usr/bin/getent", "ahostsv4"];
    let mut child = Command::new(command[0])
        .args(&command[1..])
        .arg(format!("{host}."))
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    wait_for_lookup(&mut child, stop)?;
    let mut answer = String::new();
    child
        .stdout
        .take()
        .unwrap()
        .take(8193)
        .read_to_string(&mut answer)?;
    if answer.len() > 8192 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let ips = answer.lines().filter_map(|line| {
        #[cfg(target_os = "macos")]
        let address = line.trim().strip_prefix("ip_address:")?.trim();
        #[cfg(not(target_os = "macos"))]
        let address = line.split_ascii_whitespace().next()?;
        Some(address.parse().unwrap_or(Ipv4Addr::UNSPECIFIED))
    });
    public_peer(ips).ok_or(io::ErrorKind::AddrNotAvailable.into())
}

#[cfg(target_os = "macos")]
fn allow_full_datagrams(socket: &UdpSocket) -> io::Result<()> {
    // Darwin defaults to a 9216-byte datagram limit. Change only this socket.
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn setsockopt(fd: i32, level: i32, name: i32, value: *const i32, len: u32) -> i32;
    }
    const SOL_SOCKET: i32 = 0xffff;
    const SO_SNDBUF: i32 = 0x1001;
    let size = MAX_PACKET as i32;
    // SAFETY: the borrowed socket and int are live until setsockopt returns.
    if unsafe {
        setsockopt(
            socket.as_raw_fd(),
            SOL_SOCKET,
            SO_SNDBUF,
            &size,
            size_of::<i32>() as u32,
        )
    } != 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct Connection {
    stream: UnixStream,
    udp: UdpSocket,
    input: Vec<u8>,
    filled: usize,
    output: Vec<u8>,
    pending: Range<usize>,
}

// Zero indicates only backpressure. EOF and empty UDP packets close the connection.
fn progress(result: io::Result<usize>) -> io::Result<usize> {
    match result {
        Ok(0) => Err(io::ErrorKind::UnexpectedEof.into()),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(0),
        other => other,
    }
}

impl Connection {
    fn new(stream: UnixStream, peer: SocketAddrV4) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        let udp = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        #[cfg(target_os = "macos")]
        allow_full_datagrams(&udp)?;
        udp.set_nonblocking(true)?;
        udp.connect(peer)?;
        let mut output = vec![0; MAX_PACKET + 2];
        output[..4].copy_from_slice(&peer.ip().octets());
        output[4..6].copy_from_slice(&peer.port().to_be_bytes());
        output[6..8].copy_from_slice(&udp.local_addr()?.port().to_be_bytes());
        Ok(Self {
            stream,
            udp,
            input: vec![0; MAX_PACKET + 2],
            filled: 0,
            output,
            pending: 0..8,
        })
    }

    // One nonblocking step per direction. A partial frame never stalls other sockets.
    fn pump(&mut self) -> io::Result<bool> {
        self.pump_with_send(UdpSocket::send)
    }

    fn pump_with_send(
        &mut self,
        send: impl FnOnce(&UdpSocket, &[u8]) -> io::Result<usize>,
    ) -> io::Result<bool> {
        let end = if self.filled < 2 {
            2
        } else {
            let n = u16::from_be_bytes([self.input[0], self.input[1]]) as usize;
            if !(1..=MAX_PACKET).contains(&n) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            n + 2
        };
        let mut busy = false;
        // A complete frame stays in input until UDP accepts the whole datagram.
        if self.filled < end {
            let read = progress(self.stream.read(&mut self.input[self.filled..end]))?;
            self.filled += read;
            busy = read > 0;
        }
        if self.filled == end && end > 2 {
            match send(&self.udp, &self.input[2..end]) {
                Ok(n) if n == end - 2 => {
                    self.filled = 0;
                    busy = true;
                }
                Ok(_) => return Err(io::ErrorKind::WriteZero.into()),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
        }
        if self.pending.is_empty() {
            let n = progress(self.udp.recv(&mut self.output[2..]))?;
            if n == 0 {
                return Ok(busy);
            }
            self.output[..2].copy_from_slice(&(n as u16).to_be_bytes());
            self.pending = 0..n + 2;
            busy = true;
        }
        let written = progress(self.stream.write(&self.output[self.pending.clone()]))?;
        self.pending.start += written;
        Ok(busy || written > 0)
    }
}

pub(super) struct Broker {
    stop: Arc<AtomicBool>,
    task: Option<JoinHandle<()>>,
    path: PathBuf,
    inode: u64,
}

impl Broker {
    pub(super) fn start(work: &Path, archive: &Path) -> io::Result<Self> {
        const MAX_DEX: u64 = 32 * 1024 * 1024;
        let mut apk = zip::ZipArchive::new(fs::File::open(archive)?)?;
        let mut dex = Vec::new();
        apk.by_name("classes.dex")?
            .take(MAX_DEX + 1)
            .read_to_end(&mut dex)?;
        if dex.len() as u64 > MAX_DEX {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let host = dex_host(&dex).ok_or(io::ErrorKind::InvalidData)?.to_owned();
        Self::listen(work, move |stop| resolve(&host, stop))
    }

    fn listen(
        work: &Path,
        lookup: impl Fn(&AtomicBool) -> io::Result<SocketAddrV4> + Send + 'static,
    ) -> io::Result<Self> {
        let path = work.join(SOCKET);
        let listener = UnixListener::bind(&path)?;
        let stop = Arc::new(AtomicBool::new(false));
        let mut broker = Self {
            stop: stop.clone(),
            task: None,
            inode: path.symlink_metadata()?.ino(),
            path,
        };
        fs::set_permissions(&broker.path, fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        broker.task = Some(thread::Builder::new().name("session-relay".into()).spawn(
            move || {
                let mut connections = Vec::new();
                let mut pinned = None;
                while !stop.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) if connections.len() < MAX_CONNECTIONS => {
                            let Some(peer) = *pinned.get_or_insert_with(|| lookup(&stop).ok())
                            else {
                                break;
                            };
                            if let Ok(connection) = Connection::new(stream, peer) {
                                connections.push(connection);
                            }
                        }
                        Ok(_) => {}
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                        Err(_) => break,
                    }
                    let mut busy = false;
                    connections.retain_mut(|connection| match connection.pump() {
                        Ok(progress) => {
                            busy |= progress;
                            true
                        }
                        Err(_) => false,
                    });
                    if !busy {
                        thread::park_timeout(Duration::from_millis(if connections.is_empty() {
                            15
                        } else {
                            1
                        }));
                    }
                }
            },
        )?);
        Ok(broker)
    }
}

impl Drop for Broker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(task) = self.task.take() {
            task.thread().unpark();
            let _ = task.join();
        }
        if self
            .path
            .symlink_metadata()
            .is_ok_and(|meta| meta.ino() == self.inode)
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
pub(super) fn loopback(work: &Path, peer: SocketAddrV4) -> io::Result<Broker> {
    let first = if cfg!(target_os = "linux") {
        32768
    } else {
        49152
    };
    if *peer.ip() != Ipv4Addr::LOCALHOST || peer.port() < first {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Broker::listen(work, move |_| Ok(peer))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const TIMEOUT: Duration = Duration::from_secs(2);

    fn dex(strings: &[&str]) -> Vec<u8> {
        let mut data = vec![0u8; 112 + 4 * strings.len()];
        data[..8].copy_from_slice(b"dex\n039\0");
        data[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
        data[60..64].copy_from_slice(&112u32.to_le_bytes());
        for (i, string) in strings.iter().enumerate() {
            let offset = data.len() as u32;
            data[112 + 4 * i..116 + 4 * i].copy_from_slice(&offset.to_le_bytes());
            data.push(string.len() as u8);
            data.extend_from_slice(string.as_bytes());
            data.push(0);
        }
        data
    }

    #[test]
    fn requires_one_dns_name_and_its_exact_https_origin() {
        for host in [
            "", "a", "a..b", ".a.b", "a.b.", "1.2.3.4", "a@b.c", "a-.b", "-a.b", "a_b.c", "é.b",
            "a.b/path",
        ] {
            assert!(!valid_host(host));
        }
        assert!(!valid_host(&format!("{}.test", "a".repeat(64))));
        let origin = "https://one.test";
        let endpoint = "one.test:4433";
        assert!(dex_host(&dex(&[origin, endpoint, "two.test:4433"])).is_none());
        assert!(dex_host(&dex(&["https://one.test.bad", endpoint])).is_none());
        assert!(dex_host(&dex(&[origin, "one.test:44330"])).is_none());
        let data = dex(&[origin, endpoint]);
        assert_eq!(dex_host(&data), Some("one.test"));
        let dir = tempdir().unwrap();
        let archive = dir.path().join("fixture.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        zip.start_file("classes.dex", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&data).unwrap();
        drop(zip.finish().unwrap());
        let broker = Broker::start(dir.path(), &archive).unwrap();
        assert!(dir.path().join(SOCKET).exists());
        drop(broker);
        assert!(!dir.path().join(SOCKET).exists());
    }

    #[test]
    fn rejects_special_mixed_and_multiple_addresses() {
        let valid = Ipv4Addr::new(1, 1, 1, 1);
        assert_eq!(
            public_peer([valid, valid].into_iter()),
            Some(SocketAddrV4::new(valid, 4433))
        );
        assert!(public_peer(std::iter::empty()).is_none());
        assert!(public_peer([valid, Ipv4Addr::new(8, 8, 8, 8)].into_iter()).is_none());
        for ip in "0.1.2.3 10.0.0.1 100.64.0.0 100.127.255.255 127.0.0.1 169.254.1.2
                   172.16.1.1 172.31.255.255 192.0.0.9 192.0.2.1 192.31.196.1 192.52.193.1
                   192.88.99.1 192.168.0.1 192.175.48.1 198.18.1.2 198.19.1.2 198.51.100.1
                   203.0.113.1 224.0.0.1 239.255.255.255 240.0.0.1 255.255.255.255"
            .split_ascii_whitespace()
        {
            let ip = ip.parse().unwrap();
            assert!(public_peer([ip].into_iter()).is_none());
            assert!(public_peer([valid, ip].into_iter()).is_none());
        }
        let dir = tempdir().unwrap();
        for peer in [
            "127.0.0.1:0",
            "127.0.0.1:4433",
            "127.0.0.2:55000",
            "10.0.0.1:55000",
            "1.1.1.1:55000",
        ] {
            assert!(loopback(dir.path(), peer.parse().unwrap()).is_err());
        }
    }

    fn echo_socket() -> (UdpSocket, SocketAddrV4) {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        #[cfg(target_os = "macos")]
        allow_full_datagrams(&socket).unwrap();
        let peer = SocketAddrV4::new(Ipv4Addr::LOCALHOST, socket.local_addr().unwrap().port());
        (socket, peer)
    }

    fn client(work: &Path) -> UnixStream {
        let socket = UnixStream::connect(work.join(SOCKET)).unwrap();
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        socket.set_write_timeout(Some(TIMEOUT)).unwrap();
        socket
    }

    fn connect(work: &Path, peer: SocketAddrV4) -> (UnixStream, SocketAddrV4) {
        let mut socket = client(work);
        let mut header = [0; 8];
        socket.read_exact(&mut header).unwrap();
        assert_eq!(header[..4], peer.ip().octets());
        assert_eq!(header[4..6], peer.port().to_be_bytes());
        let port = u16::from_be_bytes([header[6], header[7]]);
        assert_ne!(port, 0);
        (socket, SocketAddrV4::new(Ipv4Addr::LOCALHOST, port))
    }

    #[test]
    fn udp_would_block_keeps_the_frame_and_allows_reverse_traffic() -> io::Result<()> {
        let (echo, peer) = echo_socket();
        let (mut guest, stream) = UnixStream::pair()?;
        guest.set_read_timeout(Some(TIMEOUT))?;
        let mut connection = Connection::new(stream, peer)?;
        guest.write_all(b"\x00\x03one\x00\x03two")?;
        assert!(connection.pump()?);
        guest.read_exact(&mut [0; 8])?;

        let blocked = |_: &UdpSocket, packet: &[u8]| {
            assert_eq!(packet, b"one");
            Err(io::ErrorKind::WouldBlock.into())
        };
        assert!(connection.pump_with_send(blocked)?); // Read the first payload.
        assert!(!connection.pump_with_send(blocked)?); // Idle while blocked.
        echo.send_to(b"r", connection.udp.local_addr()?)?;
        let deadline = Instant::now() + TIMEOUT;
        while !connection.pump_with_send(blocked)? {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        let mut reply = [0; 3];
        guest.read_exact(&mut reply)?;
        assert_eq!(&reply, b"\x00\x01r");

        assert!(connection.pump()?); // The retry alone makes progress.
        assert!(connection.pump()?); // Next header.
        assert!(connection.pump()?); // Next payload.
        assert!(!connection.pump()?);
        let mut packet = [0; 8];
        for expected in [b"one", b"two"] {
            let n = echo.recv(&mut packet)?;
            assert_eq!(&packet[..n], expected);
        }
        echo.set_nonblocking(true)?;
        assert_eq!(
            echo.recv(&mut packet).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        Ok(())
    }

    #[test]
    fn echo_is_framed_independent_and_filters_other_senders() {
        let dir = tempdir().unwrap();
        let (echo, peer) = echo_socket();
        let _broker = loopback(dir.path(), peer).unwrap();
        let (mut a, first) = connect(dir.path(), peer);
        let (mut b, second) = connect(dir.path(), peer);
        assert_ne!(first, second);
        let (stranger, _) = echo_socket();
        stranger.send_to(&[99], first).unwrap();
        a.write_all(&[0]).unwrap();
        b.write_all(&[0, 1, 42]).unwrap();
        let mut buf = vec![0; MAX_PACKET];
        let (len, from) = echo.recv_from(&mut buf).unwrap();
        assert_eq!(from, second.into());
        assert_eq!(&buf[..len], &[42]);
        echo.send_to(&buf[..len], from).unwrap();
        let mut frame = [0; 3];
        b.read_exact(&mut frame).unwrap();
        assert_eq!(frame, [0, 1, 42]);
        echo.send_to(&[7], first).unwrap();
        a.read_exact(&mut frame).unwrap();
        assert_eq!(frame, [0, 1, 7]);
        a.write_all(&[2, 1]).unwrap();
        a.write_all(&[2]).unwrap();
        let (len, from) = echo.recv_from(&mut buf).unwrap();
        assert_eq!(from, first.into());
        assert_eq!(&buf[..len], &[1, 2]);
        let mut packet = (MAX_PACKET as u16).to_be_bytes().to_vec();
        packet.resize(MAX_PACKET + 2, 11);
        a.write_all(&packet).unwrap();
        let (len, from) = echo.recv_from(&mut buf).unwrap();
        assert_eq!(len, MAX_PACKET);
        assert_eq!(&buf, &packet[2..]);
        echo.send_to(&buf, from).unwrap();
        let mut response = vec![0; packet.len()];
        a.read_exact(&mut response).unwrap();
        assert_eq!(packet, response);
    }

    #[test]
    fn malformed_frames_and_empty_datagrams_close_only_their_stream() {
        let dir = tempdir().unwrap();
        let (echo, peer) = echo_socket();
        let _broker = loopback(dir.path(), peer).unwrap();
        for size in [0, MAX_PACKET as u16 + 1, u16::MAX] {
            let (mut stream, _) = connect(dir.path(), peer);
            stream.write_all(&size.to_be_bytes()).unwrap();
            assert_eq!(stream.read(&mut [0]).unwrap(), 0);
        }
        let (mut stream, addr) = connect(dir.path(), peer);
        echo.send_to(&[], addr).unwrap();
        assert_eq!(stream.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn drop_cancels_a_stalled_lookup_and_reaps_its_child() {
        let dir = tempdir().unwrap();
        let (started, active) = std::sync::mpsc::channel();
        let (done, reaped) = std::sync::mpsc::channel();
        let broker = Broker::listen(dir.path(), move |stop| {
            let mut child = Command::new("/bin/sleep").arg("5").spawn()?;
            let _ = started.send(());
            let result = wait_for_lookup(&mut child, stop);
            let _ = done.send(result.is_err() && child.try_wait()?.is_some());
            Err(io::ErrorKind::AddrNotAvailable.into())
        })
        .unwrap();
        let _stream = client(dir.path());
        active.recv_timeout(TIMEOUT).unwrap();
        let start = Instant::now();
        drop(broker);
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(reaped.try_recv().unwrap());
    }

    fn assert_released(addr: SocketAddrV4) {
        // A socket that just received a burst can still be draining in the
        // kernel. Require a successful bind within the same bound used for EOF.
        let deadline = Instant::now() + TIMEOUT;
        while let Err(error) = UdpSocket::bind(addr) {
            assert_eq!(error.kind(), io::ErrorKind::AddrInUse);
            assert!(
                Instant::now() < deadline,
                "UDP endpoint held after shutdown"
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn a_stalled_reader_does_not_block_other_connections_or_drop() {
        let dir = tempdir().unwrap();
        let (echo, peer) = echo_socket();
        let broker = loopback(dir.path(), peer).unwrap();
        let (_stalled, addr) = connect(dir.path(), peer);
        let packet = vec![1; MAX_PACKET];
        for _ in 0..12 {
            echo.send_to(&packet, addr).unwrap();
        }
        let (_other, _) = connect(dir.path(), peer);
        let start = Instant::now();
        drop(broker);
        assert!(start.elapsed() < TIMEOUT);
        assert_released(addr);
    }

    #[test]
    fn caps_connections_pins_once_and_releases_on_eof_and_drop() {
        use std::sync::atomic::AtomicUsize;
        let dir = tempdir().unwrap();
        let (_echo, peer) = echo_socket();
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let broker = Broker::listen(dir.path(), move |_| {
            count.fetch_add(1, Ordering::Relaxed);
            Ok(peer)
        })
        .unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        let mut clients: Vec<_> = (0..MAX_CONNECTIONS)
            .map(|_| connect(dir.path(), peer))
            .collect();
        assert_eq!(client(dir.path()).read(&mut [0]).unwrap(), 0);
        let (mut stream, addr) = clients.pop().unwrap();
        stream.write_all(&[0, 2, 3]).unwrap();
        drop(stream);
        assert_released(addr);
        clients.push(connect(dir.path(), peer));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        clients[0].0.write_all(&[0]).unwrap();
        let start = Instant::now();
        drop(broker);
        assert!(start.elapsed() < TIMEOUT);
        assert!(!dir.path().join(SOCKET).exists());
        for (mut stream, addr) in clients {
            match stream.read(&mut [0]) {
                Err(e) => assert_eq!(e.kind(), io::ErrorKind::ConnectionReset),
                Ok(n) => assert_eq!(n, 0),
            }
            assert_released(addr);
        }
    }
}
