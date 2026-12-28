"""Development launcher for a single verified APK on macOS."""
import argparse
import hashlib
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile

AIRHAND = '22322606040d817a3f4ac85c3e0d132f8dcd307e375fe67d65630e6bfbba6b6c'
MODES = {
    'isolation': 'IsolationTest',
    'native': 'NativeEngineTest',
    'android': 'AndroidSessionTest',
    'convert': 'ApkClasses',
    'frames': 'FramePumpTest',
    'video': 'VideoTest',
    'controller': 'ControllerTest',
    'net': 'NetworkPolicyTest',
}


def run(engine, mode, source, directory):
    work = directory / 'work'
    work.mkdir(mode=0o700)
    archive = directory / 'input.apk'
    if mode in ('isolation', 'net'):
        argument = source
    else:
        with open(source, 'rb') as stream:
            data = stream.read(32 * 1024 * 1024 + 1)
        if hashlib.sha256(data).hexdigest() != AIRHAND:
            sys.exit('archive_identity_mismatch')
        archive.write_bytes(data)
        archive.chmod(0o400)
        argument = str(archive)

    if mode in ('android', 'frames', 'controller', 'video'):
        result = launch(engine, 'convert', argument, work, archive)
        if result:
            return result
    return launch(engine, mode, argument, work, archive)


def launch(engine, mode, argument, work, archive):
    home = Path(subprocess.check_output(
        ['/usr/libexec/java_home', '-v', '21'], text=True).strip()).resolve()
    java = home / 'bin/java'
    args = ['/usr/bin/sandbox-exec']
    if mode == 'net' and argument == 'web':
        args.extend(['-D', 'ENABLE_WEB=yes'])
    for key, value in dict(JAVA=java, JDK=home, INPUT=archive, WORK=work, ENGINE=engine).items():
        args.extend(['-D', f'{key}={value}'])
    args.extend(['-f', str(Path(__file__).with_name('worker.sb')), str(java),
                 '-Djdk.lang.Process.launchMechanism=FORK', '-Xmx1536m', '-Xverify:all', '-XX:-UsePerfData', '-Djava.awt.headless=true',
                 '-Drobolectric.offline=true', f'-Drobolectric.dependency.dir={engine}',
                 '-Drobolectric.enabledSdks=35', '-Drobolectric.logging.enabled=false',
                 f'-Duser.home={work}', f'-Djava.io.tmpdir={work}', '-cp', f'{engine}:{engine}/*:{work}/application.jar',
                 'dev.droidnest.engine.' + MODES[mode], argument])
    child = subprocess.Popen(args, cwd=work, start_new_session=True, stdin=subprocess.DEVNULL,
                             env={'HOME': str(work), 'TMPDIR': str(work), 'LANG': 'en_US.UTF-8'})
    try:
        return child.wait(timeout=3 if mode == 'isolation' else 90)
    except subprocess.TimeoutExpired:
        return 124
    finally:
        if child.poll() is None:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait()


def interrupted(signum, _frame):
    raise SystemExit(128 + signum)


def main():
    for signum in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(signum, interrupted)
    parser = argparse.ArgumentParser()
    parser.add_argument('engine', type=Path)
    parser.add_argument('mode', choices=MODES)
    parser.add_argument('input')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix='droidnest-worker-') as root:
        return run(args.engine.resolve(strict=True), args.mode, args.input, Path(root).resolve())


if __name__ == '__main__':
    sys.exit(main())
