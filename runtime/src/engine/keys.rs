// Session-only AES service. The JVM receives handles and IVs, never key material.
// No alias, account, plaintext, IV or ciphertext is logged or persisted here.
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{Aead, AeadCore, OsRng, Payload},
};
use ring::{
    rand::SystemRandom,
    signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair, KeyPair},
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
    signers: HashMap<u32, EcdsaKeyPair>,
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
        if matches!(op, 1 | 7) {
            if handle != 0
                || self.keys.len() + self.signers.len() >= 16
                || !data.is_empty()
                || !aad.is_empty()
                || *iv != [0; 12]
            {
                return None;
            }
            self.last = self.last.checked_add(1)?;
            let mut response = self.last.to_be_bytes().to_vec();
            if op == 7 {
                let rng = SystemRandom::new();
                let algorithm = &ECDSA_P256_SHA256_ASN1_SIGNING;
                let pkcs8 = EcdsaKeyPair::generate_pkcs8(algorithm, &rng).ok()?;
                let pair = EcdsaKeyPair::from_pkcs8(algorithm, pkcs8.as_ref(), &rng).ok()?;
                response.extend_from_slice(pair.public_key().as_ref());
                self.signers.insert(self.last, pair);
                return Some(response);
            }
            self.keys.insert(
                self.last,
                Key {
                    cipher: Aes256Gcm::new(&Aes256Gcm::generate_key(&mut OsRng)),
                    pending: HashSet::new(),
                },
            );
            return Some(response);
        }
        if op == 8 && aad.is_empty() && *iv == [0; 12] {
            let signature = self
                .signers
                .get(&handle)?
                .sign(&SystemRandom::new(), data)
                .ok()?;
            return Some(signature.as_ref().to_vec());
        }
        if op == 5 && self.signers.remove(&handle).is_some() {
            return Some(Vec::new());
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
    pub fn start(
        listener: UnixListener,
        child: &mut Child,
        closed: &std::sync::atomic::AtomicBool,
    ) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        let deadline = Instant::now() + super::STARTUP;
        loop {
            super::check_open(closed)?;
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
    fn signing_handles_are_bound_to_one_session_and_purpose() {
        use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
        let mut session = Session::default();
        let iv = &[0; 12];
        let generated = session.request(7, 0, iv, &[], &[]).unwrap();
        assert_eq!(generated.len(), 69);
        let id = u32::from_be_bytes(generated[..4].try_into().unwrap());
        let key = UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, &generated[4..]);
        let message = b"session test";
        let proof = session.request(8, id, iv, &[], message).unwrap();
        key.verify(message, &proof).unwrap();
        assert!(key.verify(b"different", &proof).is_err());
        assert!(session.request(2, id, iv, &[], &[]).is_none());
        assert!(
            Session::default()
                .request(8, id, iv, &[], message)
                .is_none()
        );
        assert!(session.request(8, id, iv, b"unexpected", message).is_none());
        assert!(session.request(5, id, iv, &[], &[]).is_some());
        assert!(session.request(8, id, iv, &[], message).is_none());
        let aes = session.request(1, 0, iv, &[], &[]).unwrap();
        let aes_id = u32::from_be_bytes(aes.try_into().unwrap());
        assert!(session.request(8, aes_id, iv, &[], message).is_none());
    }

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
        java_test(false);
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "requires JDK 21, DROIDNEST_ENGINE_TEST_CLASSES and the original DROIDNEST_AIRHAND_APK"]
    fn java_login_request() {
        java_test(true);
    }

    #[cfg(target_os = "macos")]
    fn java_test(login: bool) {
        use sha2::{Digest, Sha256};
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
        let archive = dir.join("input.apk");
        if login {
            std::fs::copy(std::env::var_os("DROIDNEST_AIRHAND_APK").unwrap(), &archive).unwrap();
            let digest = Sha256::digest(std::fs::read(&archive).unwrap());
            assert_eq!(format!("{digest:x}"), super::super::APPROVED);
            let mut permissions = archive.metadata().unwrap().permissions();
            permissions.set_readonly(true);
            std::fs::set_permissions(&archive, permissions).unwrap();
        }
        let command = |class: &str| {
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
            let live_challenge = class == "LoginRequestTest"
                && std::env::var("DROIDNEST_LIVE_CHALLENGE").as_deref() == Ok("1");
            if class == "ChallengeProbe" {
                java.args(["-D", "ENABLE_WEB=yes"]);
            }
            java.arg("-f")
                .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/worker.sb"))
                .arg(&bin)
                .arg(format!("-Ddroidnest.liveChallenge={live_challenge}"))
                .current_dir(&dir)
                .env_clear()
                .env("HOME", &dir)
                .env("TMPDIR", &dir)
                .env("LANG", "en_US.UTF-8")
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
                .arg(
                    std::env::join_paths([
                        classes.clone(),
                        classes.join("*"),
                        dir.join("application.jar"),
                    ])
                    .unwrap(),
                )
                .arg(format!("dev.droidnest.engine.{class}"))
                .arg(&archive);
            java
        };
        let run = |class: &str| {
            let mut convert = command(class).spawn().unwrap();
            let result = super::super::wait(&mut convert, super::super::STARTUP);
            if result.is_err() {
                let _ = convert.kill();
                let _ = convert.wait();
            }
            result.unwrap();
        };
        if login {
            if std::env::var("DROIDNEST_LIVE_CHALLENGE").as_deref() == Ok("1") {
                run("ChallengeProbe");
            }
            run("ApkClasses");
        }
        let listener = UnixListener::bind(dir.join("dn.sock")).unwrap();
        let mut process = command(if login {
            "LoginRequestTest"
        } else {
            "SessionKeyTest"
        })
        .spawn()
        .unwrap();
        let broker = Broker::start(
            listener,
            &mut process,
            &std::sync::atomic::AtomicBool::new(false),
        );
        let result = super::super::wait(&mut process, std::time::Duration::from_secs(45));
        if result.is_err() {
            let _ = process.kill();
            let _ = process.wait();
        }
        result.unwrap();
        broker.unwrap().finish().unwrap();
    }
}
