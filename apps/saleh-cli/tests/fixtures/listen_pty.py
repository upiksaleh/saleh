"""Drive the offline reader and IPC test player from a pseudo-terminal."""
import base64
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import pty
import select
import shutil
import shlex
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import termios
import time


@contextlib.contextmanager
def terminal(binary, env, *, offline=True, language="en"):
    master, slave = pty.openpty()
    before = termios.tcgetattr(slave)
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 25, 100, 0, 0))
    args = [binary, "--lang", language] + (["--offline"] if offline else [])
    process = subprocess.Popen(args, stdin=slave, stdout=slave, stderr=slave, env=env)
    pending = bytearray()

    def expect(value):
        deadline = time.monotonic() + (8 if offline else 35)
        while value not in pending:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
                raise AssertionError((value, pending[-3000:], process.poll()))
            pending.extend(os.read(master, 16384))
        del pending[:pending.index(value) + len(value)]

    def resize(width, height):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))
        process.send_signal(signal.SIGWINCH)

    try:
        expect(b"Library" if language == "en" else b"Pustaka")
        yield lambda keys: os.write(master, keys), expect, resize
        os.write(master, b"q")
        assert process.wait(timeout=5) == 0
        assert termios.tcgetattr(slave) == before
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        os.close(master)
        os.close(slave)


def check_local(binary, profile):
    fixtures = Path(__file__).resolve().parent
    media = profile / "recordings/1"
    shutil.copytree(fixtures / "recording", media)
    cache = profile / "cache"
    cache.mkdir()
    player = profile / "mpv"
    shutil.copy(fixtures / "mpv.py", player)
    player.chmod(0o700)
    env = dict(os.environ, TERM="xterm-256color", SALEH_DATA_DIR=str(profile),
               XDG_CACHE_HOME=str(cache), PATH=str(profile) + os.pathsep + os.environ["PATH"])
    edition = fixtures.parents[3] / "crates/saleh-reader/tests/fixtures/edition"
    subprocess.run([binary, "--offline", "quran", "install", edition],
                   env=env, check=True, capture_output=True)
    verse = json.loads((edition / "verses.json").read_text())[1]["text"]
    clipboard = b"\x1b]52;c;" + base64.b64encode(verse.encode())

    def open_recording(send, expect):
        send(b"\r\x1b[Bl")
        expect(b"Synthetic tone")
        send(b"\r")

    with terminal(binary, env) as (send, expect, resize):
        open_recording(send, expect)
        expect(b"Playing")
        send(b"i")
        expect(b"Generated test signal")
        send(b"\x1b")
        expect(b"Al-Fatihah")
        send(b"g")
        expect(b"Go to ayah number")
        resize(32, 18)
        expect(b"Go to ayah number")
        send(b"7\r")
        send(b"y")
        last_verse = json.loads((edition / "verses.json").read_text())[-1]["text"]
        expect(b"\x1b]52;c;" + base64.b64encode(last_verse.encode()))
        send(b"g2\r ")
        send(b"y")
        expect(clipboard)
        send(b"mquiet morning?\r")
        expect(b"Saved bookmark")
        send(b"\x1b")
        expect(b"Library")
        send(b"/al fatihah\r")
        expect(b"Ayah 1 / 7")
        resize(100, 25)
        expect(b"Al-Fatihah")
        send(b" g2\ry")
        expect(clipboard)

    # Only the two explicit player controls should have reached mpv.
    assert (profile / "pause-events").read_text().splitlines() == ["True", "False"]
    opened = subprocess.check_output([binary, "--offline", "bookmark", "open", "quiet morning?", "--json"], env=env)
    assert json.loads(opened)["verses"][0]["text"] == verse
    with sqlite3.connect(profile / "recordings.sqlite3") as db:
        saved = db.execute("SELECT digest,ms FROM positions").fetchall()
    digest = hashlib.sha256((media / "audio.wav").read_bytes()).hexdigest()
    assert saved == [(digest, 3125)], saved
    shutil.rmtree(cache)
    assert (profile / "player-quit").is_file()

    with terminal(binary, env) as (send, expect, _):
        open_recording(send, expect)
        expect(b"Playing")
        assert (profile / "last-seek").read_text() == "3.125"
        send(b"y")
        expect(clipboard)

    (profile / "last-seek").unlink()
    audio = media / "audio.wav"
    audio.write_bytes(audio.read_bytes() + bytes(2))
    manifest = media / "manifest.json"
    metadata = json.loads(manifest.read_text())
    metadata["sha256"] = hashlib.sha256(audio.read_bytes()).hexdigest()
    manifest.write_text(json.dumps(metadata))
    with terminal(binary, env) as (send, expect, _):
        open_recording(send, expect)
        expect(b"The file changed")
        send(b"\x1b")
        expect(b"Synthetic tone")
        send(b"0")
        expect(b"Playing")
        assert not (profile / "last-seek").exists()
        send(b"y")
        expect(clipboard)

    with terminal(binary, dict(env, PATH=str(profile / "empty")), language="id") as (send, expect, _):
        send(b"\r\x1b[Bl")
        expect(b"Synthetic tone")
        send(b"\r")
        expect(b"Pasang mpv")
        send(b"\x1b")
        expect(b"Synthetic tone")
        send(b"\x1b")
        expect(b"Al-Fatihah")
        send(b"y")
        expect(clipboard)


def check_download(binary, profile):
    mpv = shutil.which("mpv")
    assert mpv, "mpv must be on PATH"
    # Exercise the real decoder on hosts without an audio device.
    wrapper = profile / "mpv"
    wrapper.write_text("#!/bin/sh\nexec " + shlex.quote(mpv) + ' --ao=null "$@"\n')
    wrapper.chmod(0o700)
    cache = profile / "cache"
    cache.mkdir()
    env = dict(os.environ, TERM="xterm-256color", SALEH_DATA_DIR=str(profile),
               XDG_CACHE_HOME=str(cache), PATH=str(profile) + os.pathsep + os.environ["PATH"])

    def position():
        with sqlite3.connect(profile / "recordings.sqlite3") as db:
            return db.execute("SELECT digest, ms FROM positions").fetchone()

    with terminal(binary, env, offline=False) as (send, expect, _):
        send(b"l/")
        expect(b"Reciter name")
        send(b"mahmoud-husary\r")
        expect(b"Al-Hussary")
        send(b"\r")
        expect(b"/r1")
        send(b"\r")
        expect(b"Al-Fatihah")
        send(b"d")
        expect(b"#1")
        send(b"\r")
        expect(b"Playing")
        time.sleep(2)
        send(b" ")
        deadline = time.monotonic() + 6
        while position() is None and time.monotonic() < deadline:
            time.sleep(0.05)
        saved = position()
        assert saved and saved[1] > 1000, saved

    shutil.rmtree(cache)
    with terminal(binary, env) as (send, expect, _):
        send(b"l")
        expect(b"/r1")
        send(b"\r")
        expect(b"Playing")
        send(b" ")
    restored = position()
    assert restored[0] == saved[0] and abs(restored[1] - saved[1]) < 700, (saved, restored)
    asset = profile / "recordings/assets" / (saved[0] + ".mp3")
    assert hashlib.sha256(asset.read_bytes()).hexdigest() == saved[0]


with tempfile.TemporaryDirectory() as directory:
    check = check_download if sys.argv[2:] == ["download"] else check_local
    check(sys.argv[1], Path(directory))
