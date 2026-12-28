use super::{APPROVED, STARTUP, relay, wait};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

// The default ignored test uses only loopback. Contacting the actual pinned
// endpoint needs an additional explicit opt-in and never sends credentials.
#[test]
#[ignore = "requires DROIDNEST_AIRHAND_APK, DROIDNEST_ENGINE_TEST_CLASSES and JDK 21"]
fn java_relay_controller() {
    let classes = PathBuf::from(env::var_os("DROIDNEST_ENGINE_TEST_CLASSES").unwrap())
        .canonicalize()
        .unwrap();
    let home = PathBuf::from(env::var_os("JAVA_HOME").unwrap())
        .canonicalize()
        .unwrap();
    let bin = home.join("bin/java");
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let archive = root.join("input.apk");
    let work = root.join("work");
    fs::create_dir(&work).unwrap();
    fs::copy(env::var_os("DROIDNEST_AIRHAND_APK").unwrap(), &archive).unwrap();
    let digest = Sha256::digest(fs::read(&archive).unwrap());
    assert_eq!(format!("{digest:x}"), APPROVED);
    let mut permissions = archive.metadata().unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&archive, permissions).unwrap();

    let mut java = Command::new("/usr/bin/sandbox-exec");
    for (key, path) in [
        ("JAVA", &bin),
        ("JDK", &home),
        ("WORK", &work),
        ("ENGINE", &classes),
        ("INPUT", &archive),
    ] {
        java.arg("-D").arg(format!("{key}={}", path.display()));
    }
    let live = env::var("DROIDNEST_LIVE_RELAY").as_deref() == Ok("1");
    if live {
        java.args(["-D", "ENABLE_WEB=yes"]);
    }
    java.args(["-D", "ENABLE_RELAY=yes", "-f"])
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/worker.sb"))
        .arg(bin)
        .current_dir(&work)
        .env_clear()
        .env("HOME", &work)
        .env("TMPDIR", &work)
        .env("LANG", "en_US.UTF-8")
        .stdin(Stdio::null())
        .args([
            "-Xverify:all",
            "-XX:-UsePerfData",
            "-Djava.awt.headless=true",
            "-Ddroidnest.relay=true",
        ])
        .arg(format!("-Duser.home={}", work.display()))
        .arg(format!("-Djava.io.tmpdir={}", work.display()))
        .arg("-cp")
        .arg(env::join_paths([classes.clone(), classes.join("*")]).unwrap())
        .arg("dev.droidnest.engine.RelayControllerTest")
        .arg(&archive);

    let mut echo = None;
    let _broker = if live {
        java.arg("live");
        relay::Broker::start(&work, &archive).unwrap()
    } else {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let SocketAddr::V4(peer) = socket.local_addr().unwrap() else {
            unreachable!()
        };
        java.arg(peer.port().to_string());
        socket
            .set_read_timeout(Some(Duration::from_secs(12)))
            .unwrap();
        let broker = relay::loopback(&work, peer).unwrap();
        echo = Some(std::thread::spawn(move || {
            let mut packet = [0; 65507];
            let (length, from) = socket.recv_from(&mut packet).unwrap();
            assert!(from.ip().is_loopback() && length >= 1200);
            assert_eq!(packet[0] & 0xc0, 0xc0);
            socket.send_to(&packet[..length], from).unwrap();
        }));
        broker
    };
    let mut child = java.spawn().unwrap();
    let result = wait(&mut child, STARTUP);
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    if let Some(echo) = echo {
        echo.join().unwrap();
    }
    result.unwrap();
}
