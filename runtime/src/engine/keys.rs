// Session-only AES service. The JVM receives handles and IVs, never key material.
// No alias, account, plaintext, IV or ciphertext is logged or persisted here.
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, AeadCore, OsRng, Payload},
};
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    process::Child,
    thread::JoinHandle,
    time::{Duration, Instant},
};

const MAX_BYTES: usize = 64 * 1024;

struct Key {
    cipher: Aes256Gcm,
    pending: HashSet<[u8; 12]>,
}

#[derive(Default)]
struct Session {
    keys: HashMap<u32, Key>,
    last: u32,
}

impl Session {
    fn request(
        &mut self,
        op: u8,
        handle: u32,
        iv: &[u8; 12],
        aad: &[u8],
        data: &[u8],
    ) -> Option<Vec<u8>> {
        if op == 1 && handle == 0 && self.keys.len() < 16 {
            self.last = self.last.checked_add(1)?;
            self.keys.insert(
                self.last,
                Key {
                    cipher: Aes256Gcm::new(&Aes256Gcm::generate_key(&mut OsRng)),
                    pending: HashSet::new(),
                },
            );
            return Some(self.last.to_be_bytes().to_vec());
        }
        if op == 6 {
            if let Some(key) = self.keys.get_mut(&handle) {
                key.pending.remove(iv);
            }
            return Some(Vec::new());
        }
        let key = self.keys.get_mut(&handle)?;
        match op {
            2 if key.pending.len() < 32 => {
                let value = Aes256Gcm::generate_nonce(&mut OsRng);
                key.pending.insert(value.into()).then(|| value.to_vec())
            }
            3 if key.pending.remove(iv) => key
                .cipher
                .encrypt(iv.into(), Payload { msg: data, aad })
                .ok(),
            4 => key
                .cipher
                .decrypt(iv.into(), Payload { msg: data, aad })
                .ok(),
            5 => self.keys.remove(&handle).map(|_| Vec::new()),
            _ => None,
        }
    }

    fn serve(mut self, mut socket: UnixStream) -> io::Result<()> {
        let mut header = [0; 25];
        loop {
            if socket.read(&mut header[..1])? == 0 {
                return Ok(());
            }
            socket.read_exact(&mut header[1..])?;
            let handle = u32::from_be_bytes(header[1..5].try_into().unwrap());
            let aad_length = u32::from_be_bytes(header[5..9].try_into().unwrap()) as usize;
            let length = u32::from_be_bytes(header[9..13].try_into().unwrap()) as usize;
            if aad_length > 1024 || length > MAX_BYTES + if header[0] == 4 { 16 } else { 0 } {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut aad = vec![0; aad_length];
            let mut body = vec![0; length];
            socket.read_exact(&mut aad)?;
            socket.read_exact(&mut body)?;
            let iv = header[13..].try_into().unwrap();
            match self.request(header[0], handle, iv, &aad, &body) {
                Some(result) => {
                    socket.write_all(&(result.len() as u32).to_be_bytes())?;
                    socket.write_all(&result)?;
                }
                None => socket.write_all(&u32::MAX.to_be_bytes())?,
            }
        }
    }
}

pub(super) struct Broker(JoinHandle<io::Result<()>>);

impl Broker {
    pub fn start(listener: UnixListener, child: &mut Child) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        let deadline = Instant::now() + super::STARTUP;
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream.set_nonblocking(false)?;
                    return std::thread::Builder::new()
                        .name("session-keys".into())
                        .spawn(move || Session::default().serve(stream))
                        .map(Self);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if child.try_wait()?.is_some() {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    if Instant::now() >= deadline {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(e) => return Err(e),
            }
        }
    }

    pub fn ended(&self) -> bool {
        self.0.is_finished()
    }

    pub fn finish(self) -> io::Result<()> {
        self.0
            .join()
            .map_err(|_| io::Error::other("key broker failed"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_scoped_and_ivs_are_consumed_once() {
        let mut session = Session::default();
        let empty = &[0; 12];
        let handle = u32::from_be_bytes(
            session
                .request(1, 0, empty, &[], &[])
                .unwrap()
                .try_into()
                .unwrap(),
        );
        let iv: [u8; 12] = session
            .request(2, handle, empty, &[], &[])
            .unwrap()
            .try_into()
            .unwrap();
        let payload = b"test record";
        let sealed = session.request(3, handle, &iv, b"name", payload).unwrap();
        assert!(session.request(3, handle, &iv, b"name", payload).is_none());
        assert!(session.request(4, handle, &iv, b"other", &sealed).is_none());
        assert!(
            Session::default()
                .request(4, handle, &iv, b"name", &sealed)
                .is_none()
        );
        assert_eq!(
            session.request(4, handle, &iv, b"name", &sealed).unwrap(),
            payload
        );
        assert!(session.request(5, handle, empty, &[], &[]).is_some());
        assert!(session.request(4, handle, &iv, b"name", &sealed).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires JDK 21 and DROIDNEST_ENGINE_TEST_CLASSES from assembleEngine"]
    fn java_keystore_round_trip() {
        let classes =
            std::path::PathBuf::from(std::env::var_os("DROIDNEST_ENGINE_TEST_CLASSES").unwrap())
                .canonicalize()
                .unwrap();
        let home = std::path::PathBuf::from(std::env::var_os("JAVA_HOME").unwrap())
            .canonicalize()
            .unwrap();
        let bin = home.join("bin/java");
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let mut java = std::process::Command::new("/usr/bin/sandbox-exec");
        for (key, path) in [
            ("JAVA", &bin),
            ("JDK", &home),
            ("WORK", &dir),
            ("ENGINE", &classes),
            ("INPUT", &dir),
        ] {
            java.arg("-D").arg(format!("{key}={}", path.display()));
        }
        java.arg("-f")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/worker.sb"))
            .arg(bin)
            .current_dir(&dir)
            .env_clear()
            .env("HOME", &dir)
            .env("TMPDIR", &dir)
            .args([
                "-Xverify:all",
                "-XX:-UsePerfData",
                "-Djava.awt.headless=true",
            ])
            .arg(format!("-Duser.home={}", dir.display()))
            .arg(format!("-Djava.io.tmpdir={}", dir.display()))
            .arg("-Drobolectric.offline=true")
            .arg(format!(
                "-Drobolectric.dependency.dir={}",
                classes.display()
            ))
            .arg("-cp")
            .arg(std::env::join_paths([classes.clone(), classes.join("*")]).unwrap())
            .arg("dev.droidnest.engine.SessionKeyTest");
        let listener = UnixListener::bind(dir.join("dn.sock")).unwrap();
        let mut process = java.spawn().unwrap();
        let broker = Broker::start(listener, &mut process);
        let result = super::super::wait(&mut process, std::time::Duration::from_secs(45));
        if result.is_err() {
            let _ = process.kill();
            let _ = process.wait();
        }
        result.unwrap();
        broker.unwrap().finish().unwrap();
    }
}
