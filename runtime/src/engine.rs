//! Local development backend. Only the verified input copy reaches a guest VM.
#[cfg(unix)]
mod keys;
#[cfg(unix)]
mod relay;
#[cfg(all(test, target_os = "macos"))]
mod relay_test;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use droidnest_runtime::{BasicView, LoadedActivity, protocol::RuntimeInputEvent};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const APPROVED: &str = "22322606040d817a3f4ac85c3e0d132f8dcd307e375fe67d65630e6bfbba6b6c";
const MAX_PNG: usize = 655_360;
const STARTUP: Duration = Duration::from_secs(45);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Network {
    Offline,
    Web,
    Relay,
}

pub struct Worker {
    child: Child,
    #[cfg(unix)]
    broker: Option<keys::Broker>,
    #[cfg(unix)]
    _relay: Option<relay::Broker>,
    frames: Receiver<io::Result<Packet>>,
    calls: u32,
}

pub struct Packet {
    pub view: BasicView,
    pub calls: u32,
}

fn check_open(closed: &AtomicBool) -> io::Result<()> {
    if closed.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

fn wait(child: &mut Child, timeout: Duration) -> io::Result<()> {
    wait_open(child, timeout, &AtomicBool::new(false))
}

fn wait_open(child: &mut Child, timeout: Duration, closed: &AtomicBool) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        check_open(closed)?;
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other("worker failed"))
            };
        }
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn read_packet(input: &mut impl Read, expected: u32) -> io::Result<Packet> {
    let mut word = [0u8; 4];
    input.read_exact(&mut word)?;
    let sequence = u32::from_be_bytes(word);
    input.read_exact(&mut word)?;
    let calls = u32::from_be_bytes(word);
    input.read_exact(&mut word)?;
    let size = u32::from_be_bytes(word) as usize;
    if expected != sequence || calls == 0 || !(45..=MAX_PNG).contains(&size) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes)?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || !bytes.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    word.copy_from_slice(&bytes[16..20]);
    let width = u32::from_be_bytes(word);
    word.copy_from_slice(&bytes[20..24]);
    let height = u32::from_be_bytes(word);
    if (width, height) != (400, 760) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Packet {
        view: BasicView::Frame {
            sequence,
            width,
            height,
            png: STANDARD.encode(bytes),
        },
        calls,
    })
}

fn input_line(input: &RuntimeInputEvent) -> Option<String> {
    if input.target_id.is_some()
        || input
            .modifiers
            .iter()
            .any(|m| m != "capsLock" && m != "shift")
    {
        return None;
    }
    match input.kind.as_str() {
        "tap" if matches!(input.x, Some(0..400)) && matches!(input.y, Some(0..760)) => {
            Some(format!("tap {} {}", input.x?, input.y?))
        }
        "refresh" => Some("refresh".into()),
        "keyDown" => {
            let key = match input.key.as_deref()? {
                "\r" | "enter" => "enter",
                "\t" | "tab" => "tab",
                "\x7f" | "\x08" | "backspace" => "backspace",
                "\x1b" | "escape" => "escape",
                name if name.len() == 1 && name.as_bytes()[0].is_ascii_digit() => name,
                _ => return None,
            };
            Some(format!("key {key}"))
        }
        _ => None,
    }
}

pub struct Snapshot {
    _directory: TempDir,
    pub archive: PathBuf,
    resources: PathBuf,
}

impl Snapshot {
    pub fn capture(path: &Path) -> io::Result<Option<Self>> {
        if !cfg!(target_os = "macos")
            || !path
                .metadata()
                .is_ok_and(|item| item.is_file() && item.len() == 23_956_543)
        {
            return Ok(None);
        }
        let exe = std::env::current_exe()?.canonicalize()?;
        let Some(helpers) = exe.parent().filter(|p| p.ends_with("Contents/Helpers")) else {
            return Ok(None);
        };
        let resources = helpers.with_file_name("Resources");
        let engine = resources.join("AndroidEngine");
        if !engine.is_dir() {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(32 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        if format!("{:x}", Sha256::digest(&bytes)) != APPROVED {
            return Ok(None);
        }
        let directory = tempfile::Builder::new().prefix("dn-").tempdir()?;
        let root = directory.path().canonicalize()?;
        let archive = root.join("input.apk");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        }
        fs::write(&archive, bytes)?;
        let mut permissions = archive.metadata()?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&archive, permissions)?;
        Ok(Some(Self {
            _directory: directory,
            archive,
            resources,
        }))
    }
}

impl Worker {
    pub fn start(
        snapshot: Option<&Snapshot>,
        activity: &LoadedActivity,
        network: Network,
        closed: &AtomicBool,
    ) -> io::Result<Option<(Self, Packet)>> {
        let Some(snapshot) = snapshot else {
            return Ok(None);
        };
        if activity.application_class != "app.airhand.android.AirhandApp"
            || activity.class_name != "app.airhand.android.ui.MainActivity"
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let archive = &snapshot.archive;
        let work = archive.with_file_name("work");
        fs::create_dir(&work)?;
        let engine = snapshot.resources.join("AndroidEngine");
        let java_home = snapshot.resources.join("Java");
        let java = java_home.join("bin/java");
        let profile = engine.join("worker.sb");
        let builder = |class: &str| -> io::Result<Command> {
            let mut command = Command::new("/usr/bin/sandbox-exec");
            command
                .env_clear()
                .env("HOME", &work)
                .env("TMPDIR", &work)
                .env("LANG", "en_US.UTF-8")
                .current_dir(&work)
                .stderr(Stdio::null());
            for (key, val) in [
                ("JAVA", &java),
                ("JDK", &java_home),
                ("INPUT", archive),
                ("WORK", &work),
                ("ENGINE", &engine),
            ] {
                command.arg("-D").arg(format!("{key}={}", val.display()));
            }
            let session = class == "SessionMain";
            if session && network != Network::Offline {
                command.args(["-D", "ENABLE_WEB=yes"]);
            }
            let allow_relay = session && network == Network::Relay;
            if allow_relay {
                command.args(["-D", "ENABLE_RELAY=yes"]);
            }
            let cp = std::env::join_paths([
                engine.clone(),
                engine.join("*"),
                work.join("application.jar"),
            ])
            .map_err(io::Error::other)?;
            command
                .arg("-f")
                .arg(&profile)
                .arg(&java)
                .arg(format!("-Ddroidnest.relay={allow_relay}"))
                .args([
                    "-Xmx1536m",
                    "-Xverify:all",
                    "-XX:-UsePerfData",
                    "-Djava.awt.headless=true",
                    "-Drobolectric.offline=true",
                    "-Drobolectric.enabledSdks=35",
                ])
                .arg(format!("-Djava.io.tmpdir={}", work.display()))
                .arg(format!("-Duser.home={}", work.display()))
                .arg(format!("-Drobolectric.dependency.dir={}", engine.display()))
                .arg("-cp")
                .arg(cp)
                .arg(format!("dev.droidnest.engine.{class}"))
                .arg(archive);
            Ok(command)
        };
        check_open(closed)?;
        let mut convert = builder("ApkClasses")?
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()?;
        if let Err(error) = wait_open(&mut convert, STARTUP, closed) {
            let _ = convert.kill();
            let _ = convert.wait();
            return Err(error);
        }
        check_open(closed)?;
        let deadline = Instant::now() + STARTUP;
        let mut command = builder("SessionMain")?;
        #[cfg(unix)]
        let listener = std::os::unix::net::UnixListener::bind(work.join("dn.sock"))?;
        #[cfg(unix)]
        let relay = (network == Network::Relay)
            .then(|| relay::Broker::start(&work, archive))
            .transpose()?;
        check_open(closed)?;
        let mut child = command
            .arg(&activity.application_class)
            .arg(&activity.class_name)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut stdout = child.stdout.take().expect("piped worker stdout");
        let (sender, frames) = mpsc::sync_channel(0);
        std::thread::spawn(move || {
            for sequence in 1..=u32::MAX {
                let packet = read_packet(&mut stdout, sequence);
                let failed = packet.is_err();
                if sender.send(packet).is_err() || failed {
                    break;
                }
            }
        });
        let mut worker = Worker {
            child,
            #[cfg(unix)]
            broker: None,
            #[cfg(unix)]
            _relay: relay,
            frames,
            calls: 0,
        };
        #[cfg(unix)]
        {
            worker.broker = Some(keys::Broker::start(listener, &mut worker.child, closed)?);
        }
        let initial = worker.next(deadline.saturating_duration_since(Instant::now()), closed)?;
        check_open(closed)?;
        Ok(Some((worker, initial)))
    }

    pub fn shutdown(mut self) -> io::Result<()> {
        if self.child.try_wait()?.is_some() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut input = self.child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        input.write_all(b"stop\n")?;
        drop(input);
        wait(&mut self.child, Duration::from_secs(3))?;
        #[cfg(unix)]
        if let Some(broker) = self.broker.take() {
            broker.finish()?;
        }
        Ok(())
    }

    fn next(&mut self, timeout: Duration, closed: &AtomicBool) -> io::Result<Packet> {
        let deadline = Instant::now() + timeout;
        let packet = loop {
            check_open(closed)?;
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            match self
                .frames
                .recv_timeout(remaining.min(Duration::from_millis(50)))
            {
                Ok(result) => break result?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
            }
        };
        #[cfg(unix)]
        if self.broker.as_ref().is_some_and(keys::Broker::ended) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        if packet.calls < self.calls {
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.calls = packet.calls;
        Ok(packet)
    }

    pub fn input(&mut self, input: &RuntimeInputEvent) -> io::Result<Option<Packet>> {
        let Some(line) = input_line(input) else {
            return Ok(None);
        };
        let stdin = self.child.stdin.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
        writeln!(stdin, "{line}")?;
        self.next(Duration::from_secs(5), &AtomicBool::new(false))
            .map(Some)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn abnormal_worker_exit_must_not_complete_the_lifecycle() {
        for script in ["exit 1", "read command; exit 9"] {
            let child = Command::new("/bin/sh")
                .args(["-c", script])
                .stdin(Stdio::piped())
                .spawn()
                .unwrap();
            let worker = Worker {
                child,
                broker: None,
                _relay: None,
                frames: mpsc::channel().1,
                calls: 1,
            };
            assert!(worker.shutdown().is_err());
        }
    }

    #[test]
    fn malformed_frame_headers_and_partial_payloads_fail() {
        for (seq, calls, size) in [
            (0_u32, 1_u32, 45_u32),
            (1, 0, 90),
            (1, 1, 655361),
            (1, 1, 128),
        ] {
            let bytes: Vec<_> = [seq, calls, size]
                .into_iter()
                .flat_map(u32::to_be_bytes)
                .collect();
            assert!(read_packet(&mut bytes.as_slice(), 1).is_err());
        }
    }

    #[test]
    fn frame_commands_do_not_accept_offscreen_or_injected_events() {
        let mut input = RuntimeInputEvent {
            kind: "tap".into(),
            x: Some(399),
            y: Some(759),
            target_id: None,
            key: None,
            modifiers: vec![],
        };
        assert_eq!(input_line(&input).as_deref(), Some("tap 399 759"));
        for x in [-1, 400, i32::MAX] {
            input.x = Some(x);
            assert!(input_line(&input).is_none());
        }
        input.kind = "keyDown".into();
        input.key = Some("3\nstop".into());
        assert!(input_line(&input).is_none());
        input.key = Some("3".into());
        assert_eq!(input_line(&input).as_deref(), Some("key 3"));
        input.modifiers.push("command".into());
        assert!(input_line(&input).is_none());
    }
}
