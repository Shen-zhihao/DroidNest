//! Local development backend. Only the verified input copy reaches a guest VM.
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use droidnest_runtime::{BasicView, LoadedActivity, protocol::RuntimeInputEvent};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const APPROVED: &str = "22322606040d817a3f4ac85c3e0d132f8dcd307e375fe67d65630e6bfbba6b6c";
const MAX_PNG: usize = 655_360;
const STARTUP: Duration = Duration::from_secs(45);

pub struct Worker {
    child: Child,
    frames: Receiver<io::Result<Packet>>,
    calls: u32,
    _directory: TempDir,
}

pub struct Packet {
    pub view: BasicView,
    pub calls: u32,
}

fn wait(child: &mut Child, timeout: Duration) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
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

impl Worker {
    pub fn start(path: &Path, activity: &LoadedActivity) -> io::Result<Option<(Self, Packet)>> {
        if !cfg!(target_os = "macos")
            || activity.application_class != "app.airhand.android.AirhandApp"
            || activity.class_name != "app.airhand.android.ui.MainActivity"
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
        let directory = tempfile::Builder::new()
            .prefix("droidnest-engine-")
            .tempdir()?;
        let root = directory.path().canonicalize()?;
        let archive = root.join("input.apk");
        let work = root.join("work");
        fs::create_dir(&work)?;
        fs::write(&archive, bytes)?;
        let mut permissions = archive.metadata()?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&archive, permissions)?;
        let java_home = resources.join("Java");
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
                ("INPUT", &archive),
                ("WORK", &work),
                ("ENGINE", &engine),
            ] {
                command.arg("-D").arg(format!("{key}={}", val.display()));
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
                .arg(&archive);
            Ok(command)
        };
        let mut convert = builder("ApkClasses")?
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()?;
        if let Err(error) = wait(&mut convert, STARTUP) {
            let _ = convert.kill();
            let _ = convert.wait();
            return Err(error);
        }
        let mut child = builder("SessionMain")?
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
            frames,
            calls: 0,
            _directory: directory,
        };
        let initial = worker.next(STARTUP)?;
        Ok(Some((worker, initial)))
    }

    fn next(&mut self, timeout: Duration) -> io::Result<Packet> {
        let packet = self
            .frames
            .recv_timeout(timeout)
            .map_err(io::Error::other)??;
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
        self.next(Duration::from_secs(5)).map(Some)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.child.stdin.take();
        if wait(&mut self.child, Duration::from_secs(2)).is_err() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
