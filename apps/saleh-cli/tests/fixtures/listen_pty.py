"""Drive the binary in a PTY and address the controls shown on its screen."""
import base64
import codecs
import fcntl
import hashlib
import json
import os
from pathlib import Path
import pty
import re
import select
import shutil
import signal
import sqlite3
import struct
import subprocess
import sys
import tempfile
import termios
import time
import unicodedata


class Screen:
    """Interpret the cursor, erase and text operations used by Crossterm."""
    escape = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x1b\x07]*(?:\x1b\\|\x07)|[()][0-~])")

    def __init__(self, width, height):
        self.decode = codecs.getincrementaldecoder("utf-8")()
        self.pending = ""
        self.resize(width, height)

    def resize(self, width, height):
        self.width, self.height = width, height
        self.cells = [[" "] * width for _ in range(height)]
        self.x = self.y = 0

    def feed(self, data):
        text = self.pending + self.decode.decode(data)
        index = 0
        while index < len(text):
            char = text[index]
            if char == "\x1b":
                match = self.escape.match(text, index)
                if not match:
                    break
                self.control(match[0])
                index = match.end()
                continue
            index += 1
            if char == "\r":
                self.x = 0
            elif char == "\n":
                self.y = min(self.y + 1, self.height - 1)
            elif unicodedata.category(char).startswith("M"):
                if self.x > 0:
                    self.cells[self.y][self.x - 1] += char
            elif char.isprintable() and self.x < self.width:
                self.cells[self.y][self.x] = char
                self.x += 2 if unicodedata.east_asian_width(char) in "WF" else 1
                self.x = min(self.width, self.x)
        self.pending = text[index:]

    def control(self, sequence):
        if not sequence.startswith("\x1b[") or sequence[2] in "?><":
            return
        command = sequence[-1]
        if command in "Hf":
            coordinates = (sequence[2:-1] + ";").split(";")
            self.y = min(int(coordinates[0] or 1) - 1, self.height - 1)
            self.x = min(int(coordinates[1] or 1) - 1, self.width - 1)
        elif command == "J" and sequence[2:-1] == "2":
            self.cells = [[" "] * self.width for _ in range(self.height)]

    def lines(self):
        return ["".join(row) for row in self.cells]

    def points(self, label):
        for y, line in enumerate(self.lines(), 1):
            for match in re.finditer(re.escape(label), line):
                x = len([ch for ch in line[:match.start()] if not unicodedata.category(ch).startswith("M")])
                yield (x + 1, y)


class Terminal:
    def __init__(self, binary, env, *, offline=True, language="en", mouse=True, size=(100, 25),
                 runner=(), keyboard_enhancement=False):
        self.master, self.slave = pty.openpty()
        self.before = termios.tcgetattr(self.slave)
        self.screen = Screen(*size)
        self.set_size(*size)
        args = ["--lang", language]
        if offline:
            args.append("--offline")
        if not mouse:
            args.append("--no-mouse")
        if runner:
            env = dict(env, SALEH_TEST_CLI_ARGS=json.dumps(args))
            args = runner
        self.mouse = mouse
        self.keyboard_enhancement = keyboard_enhancement
        self.keyboard_queried = False
        self.process = subprocess.Popen([binary, *args], stdin=self.slave, stdout=self.slave,
                                        stderr=self.slave, env=env, start_new_session=True)
        self.trace = bytearray()
        self.timeout = 8

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()
        os.close(self.master)
        os.close(self.slave)

    def send(self, keys):
        os.write(self.master, keys if isinstance(keys, bytes) else keys.encode())

    def set_size(self, width, height):
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))

    def resize(self, width, height):
        self.set_size(width, height)
        self.screen.resize(width, height)
        self.process.send_signal(signal.SIGWINCH)

    def read(self, timeout):
        if select.select([self.master], [], [], timeout)[0]:
            data = os.read(self.master, 65536)
            self.trace.extend(data)
            if not self.keyboard_queried and b"\x1b[?u\x1b[c" in self.trace:
                self.keyboard_queried = True
                flags = b"\x1b[?0u" if self.keyboard_enhancement else b""
                self.send(flags + b"\x1b[?1;2c")
            self.screen.feed(data)
            return bool(data)
        return False

    def settle(self):
        while self.read(0.03):
            pass

    def wait(self, check, label):
        deadline = time.monotonic() + self.timeout
        while not check():
            remaining = deadline - time.monotonic()
            if remaining <= 0 or self.process.poll() is not None:
                raise AssertionError((label, self.process.poll(), "\n".join(self.screen.lines())))
            self.read(min(remaining, 0.15))

    def expect(self, label):
        self.wait(lambda: any(label in line for line in self.screen.lines()), label)

    def dock(self):
        """Return the dock state, its first row and the column of its state icon."""
        lines = self.screen.lines()
        for y in range(max(0, len(lines) - 4), len(lines)):
            text = lines[y].lstrip()
            for icon, state in (("▶ ", "playing"), ("❚❚ ", "paused")):
                if text.startswith(icon):
                    return state, text, (len(lines[y]) - len(text) + 1, y + 1)
        return None, "", None

    def expect_dock(self, state, text=""):
        self.wait(lambda: self.dock()[0] == state and text in self.dock()[1],
                  (state, text))

    def click_dock(self):
        self.wait(lambda: self.dock()[0] is not None, "playback dock")
        self.settle()
        point = self.dock()[2]
        self.mouse_event(0, point)
        self.mouse_event(0, point, "m")

    def expect_bytes(self, value, after=0):
        self.wait(lambda: self.trace.find(value, after) >= 0, value)

    def point(self, label, index=0):
        self.expect(label)
        self.settle()
        return list(self.screen.points(label))[index]

    def mouse_event(self, kind, point, end="M"):
        x, y = point
        self.send(f"\x1b[<{kind};{x};{y}{end}")

    def click(self, label, index=0, count=1):
        point = self.point(label, index)
        for _ in range(count):
            self.mouse_event(0, point)
            self.mouse_event(0, point, "m")

    def click_button(self, label):
        self.click(f" {label} ")

    def wheel(self, label, direction, count=1):
        point = self.point(label)
        for _ in range(count):
            self.mouse_event(direction, point)

    def track(self):
        def track_bounds():
            for y, line in enumerate(self.screen.lines(), 1):
                match = re.search(r"[━─●]*●[━─●]*", line)
                if match:
                    return (match.start() + 1, y), (match.end(), y)
            return None

        self.wait(track_bounds, "seek bar")
        self.settle()
        return track_bounds()

    def restored(self, status=0):
        deadline = time.monotonic() + 8
        while self.process.poll() is None and time.monotonic() < deadline:
            self.read(0.1)
        while select.select([self.master], [], [], 0)[0]:
            self.read(0)
        assert self.process.wait(timeout=2) == status, "\n".join(self.screen.lines())
        assert termios.tcgetattr(self.slave) == self.before
        on = b"\x1b[?1006h"
        off = b"\x1b[?1006l"
        if self.mouse:
            assert on in self.trace and off in self.trace
            assert self.trace.index(off) < self.trace.index(b"\x1b[?1049l")
        else:
            assert on not in self.trace and off not in self.trace
        for mode in (b"\x1b[?1049h", b"\x1b[?1049l", b"\x1b[?25h"):
            assert mode in self.trace, mode
        push = b"\x1b[>1u"
        pop = b"\x1b[<1u"
        if self.keyboard_enhancement:
            assert self.trace.count(push) == self.trace.count(pop) == 1
            assert self.trace.index(b"\x1b[?1049h") < self.trace.index(push)
            assert self.trace.index(push) < self.trace.index(pop) < self.trace.index(b"\x1b[?1049l")
        else:
            assert push not in self.trace and pop not in self.trace

    def quit(self, status=0):
        self.send("q")
        self.restored(status)


FIXTURES = Path(__file__).resolve().parent
EDITIONS = FIXTURES.parents[3] / "crates/saleh-reader/tests/fixtures"
CATALOGS = FIXTURES.parents[3] / "crates/saleh-catalog/tests/fixtures"


def install(binary, env, edition):
    subprocess.run([binary, "--offline", "quran", "install", edition],
                   env=env, check=True, capture_output=True)


def fixture_env(profile):
    player = profile / "mpv"
    shutil.copy(FIXTURES / "mpv.py", player)
    player.chmod(0o700)
    cache = profile / "cache"
    cache.mkdir()
    return dict(os.environ, TERM="xterm-256color", NO_COLOR="", SALEH_DATA_DIR=str(profile),
                XDG_CACHE_HOME=str(cache), PATH=str(profile) + os.pathsep + os.environ["PATH"])


def prepare_local(binary, profile):
    shutil.copytree(FIXTURES / "recording", profile / "recordings/1")
    env = fixture_env(profile)
    install(binary, env, EDITIONS / "edition")
    return env


def check_keyboard(binary, profile):
    env = prepare_local(binary, profile)
    commands = "┌ Commands"
    search = "┌ Quick open"
    ctrl_shift_p = b"\x1b[112;6u"

    def dismiss(term, esc, label):
        term.send(esc)
        term.wait(lambda: all(label not in line for line in term.screen.lines()), f"{label} closes")

    for enhanced in (False, True):
        with Terminal(binary, env, mouse=False, keyboard_enhancement=enhanced) as term:
            term.expect("Al-Fatihah")
            esc = b"\x1b[27u" if enhanced else b"\x1b"
            if enhanced:
                term.send(ctrl_shift_p)
                term.expect(commands)
                dismiss(term, esc, commands)
            else:
                term.send(ctrl_shift_p)
            term.send(b"\x1b[112;5u" if enhanced else b"\x10")
            term.expect(search)
            dismiss(term, esc, search)

            for key in (b":", b"\x1b[P" if enhanced else b"\x1bOP"):
                term.send(key)
                term.expect(commands)
                dismiss(term, esc, commands)
            if enhanced:
                term.process.send_signal(signal.SIGTERM)
                term.restored()
            else:
                term.quit()

    (profile / "keys.toml").write_text('"app.quick-open" = "Alt+6"\n')
    with Terminal(binary, env) as term:
        term.expect("Al-Fatihah")
        term.click("Alt+6 Search")
        term.expect(search)
        dismiss(term, b"\x1b", search)
        term.send(b"\x1b6")
        term.expect(search)
        dismiss(term, b"\x1b", search)
        term.quit()


def check_global_keys(binary, profile):
    env = prepare_local(binary, profile)
    with Terminal(binary, env, mouse=False) as term:
        term.expect("› Library")
        for key, section in ((b"2", "› Local recordings"), (b"3", "› Bookmarks"),
                             (b"1", "› Library")):
            term.send(key)
            term.expect(section)
        term.send(b"\x14")
        term.expect("Theme: ")
        open_recording(term)
        term.expect_dock("playing")
        term.quit()
    with Terminal(binary, env, mouse=False) as term:
        term.expect("› Library")
        term.send(b" ")
        term.expect_dock("playing")
        term.quit()


def check_keys_after_playback(binary, profile):
    env = prepare_local(binary, profile)
    install_long_list(binary, env, profile)
    with Terminal(binary, env, mouse=False) as term:
        term.expect("› Library")
        term.send(b"l")
        term.expect("Synthetic tone")
        # Keys sent while the recording starts belong to the page the player returns to.
        term.send(b"\r\x1b[B")
        term.expect("▌  2  Al-Baqarah")
        term.expect_dock("playing")
        term.send(b"\r")
        term.expect("› Al-Baqarah 2:1")
        term.expect_dock("playing")
        term.quit()


def read_verse(ayah):
    verses = json.loads((EDITIONS / "edition/verses.json").read_text())
    return verses[ayah - 1]["text"]


def clipboard(ayah):
    return b"\x1b]52;c;" + base64.b64encode(read_verse(ayah).encode())


def open_recording(term):
    term.expect("Library")
    term.send(b"\r\x1b[Bl")
    term.expect("Synthetic tone")
    term.send(b"\r")


def check_local(binary, profile):
    env = prepare_local(binary, profile)
    with Terminal(binary, env, mouse=False) as term:
        term.click_button("Read")
        term.expect("/ Search name")
        term.send(b"\r\x1b[B\x10")
        term.expect("┌ Quick open")
        term.send(b"@synthetic\r")
        term.expect("Local recordings")
        term.send(b"\x10")
        term.expect("┌ Quick open")
        term.send(b"fatihah synthetic\r")
        term.expect_dock("playing")
        term.send("i")
        term.expect("Generated test signal")
        term.send(b"\x1b")
        term.expect("Ayah 2/7")
        term.expect("0:03")
        term.send("p")
        term.expect("Playback controls")
        term.send(b"\x1b[Z\x1b[C")
        seek_log = profile / "seek-events"
        term.wait(seek_log.exists, "keyboard five-second seek")
        term.send(b"\r0:05\r")
        term.wait(lambda: seek_log.read_text().splitlines() == ["8.125", "5.0"], "keyboard time entry")
        term.expect("Playback controls")
        term.send(b"\x1b")
        term.wait(lambda: not any(term.screen.points("Playback controls")), "closed playback controls")
        term.expect("Ayah 2/7")
        term.send("g")
        term.expect("┌ Quick open")
        term.send("7")
        term.expect(" :1:7▏")
        term.resize(32, 18)
        term.expect(" :1:7▏")
        term.send(b"\ry")
        term.expect_bytes(clipboard(7))
        term.send(b"g2\r y")
        term.expect_bytes(clipboard(2))
        term.send(b"mquiet morning? q/\r")
        term.expect("Saved bookmark quiet")
        term.wait(lambda: not any(term.screen.points("Saved bookmark quiet")), "toast expiry")
        term.send(b"\x10")
        term.expect("┌ Quick open")
        term.send(b"*quiet morning\r")
        term.expect("Bookmark · quiet morning")
        term.send(b"\x1b")
        term.wait(lambda: not any(term.screen.points("Bookmark · quiet morning")), "closed bookmark")
        term.send(b"\x1b")
        term.expect("/ Search name")
        term.send(b"/al fatihah\r")
        term.expect("1/7")
        term.resize(100, 25)
        term.expect("Ayah 1/7")
        offset = len(term.trace)
        term.send(b" g2\ry")
        term.expect_bytes(clipboard(2), after=offset)
        term.quit()

    assert (profile / "pause-events").read_text().splitlines() == ["True", "False"]
    opened = subprocess.check_output([binary, "--offline", "bookmark", "open", "quiet morning? q/", "--json"], env=env)
    assert json.loads(opened)["verses"][0]["text"] == read_verse(2)
    media = profile / "recordings/1"
    with sqlite3.connect(profile / "recordings.sqlite3") as db:
        saved = db.execute("SELECT digest,ms FROM positions").fetchall()
    digest = hashlib.sha256((media / "audio.wav").read_bytes()).hexdigest()
    assert saved == [(digest, 3125)], saved
    shutil.rmtree(profile / "cache")
    assert (profile / "player-quit").is_file()

    # A profile from before the dock has only its per-recording checkpoints.
    with sqlite3.connect(profile / "recordings.sqlite3") as db:
        db.execute("DROP TABLE latest_playback")
        db.execute("PRAGMA user_version=1")
    with Terminal(binary, env, mouse=False) as term:
        term.expect("c Resume Synthetic tone · Al-Fatihah")
        term.send(b"\r\x1b[B\x10")
        term.expect("┌ Quick open")
        term.send(b"resume synthetic\r")
        term.expect_dock("playing")
        assert (profile / "last-seek").read_text() == "3.125"
        term.send("y")
        term.expect_bytes(clipboard(2))
        term.quit()

    with Terminal(binary, env) as term:
        term.click("c Resume")
        term.expect_dock("playing")
        assert (profile / "last-seek").read_text() == "3.125"
        term.quit()

    (profile / "last-seek").unlink()
    audio = media / "audio.wav"
    audio.write_bytes(audio.read_bytes() + bytes(2))
    manifest = media / "manifest.json"
    metadata = json.loads(manifest.read_text())
    metadata["sha256"] = hashlib.sha256(audio.read_bytes()).hexdigest()
    manifest.write_text(json.dumps(metadata))
    with Terminal(binary, env) as term:
        open_recording(term)
        term.expect("The file changed")
        term.click(" From start   Close ")
        term.expect_dock("playing")
        assert not (profile / "last-seek").exists()
        term.send("y")
        term.expect_bytes(clipboard(2))
        term.quit()

    with Terminal(binary, dict(env, PATH=str(profile / "empty")), language="id") as term:
        term.expect("Pustaka")
        term.send(b"\r\x1b[Bl")
        term.expect("Synthetic tone")
        term.send(b"\r")
        term.expect("Pasang mpv")
        term.click_button("Tutup")
        term.send(b"\x1b")
        term.expect("Ayat 2/7")
        term.send("y")
        term.expect_bytes(clipboard(2))
        term.quit()

    with sqlite3.connect(profile / "recordings.sqlite3") as db:
        db.execute("CREATE TRIGGER fail_save BEFORE INSERT ON positions "
                   "BEGIN SELECT RAISE(ABORT, 'cannot save test position'); END")
    with Terminal(binary, env) as term:
        open_recording(term)
        term.expect_dock("playing")
        term.quit(status=1)
        assert term.trace.index(b"\x1b[?1049l") < term.trace.index(b"cannot save test position")


def install_long_list(binary, env, profile):
    package = profile / "package"
    package.mkdir()
    manifest = json.loads((EDITIONS / "edition/manifest.json").read_text())
    verses = json.loads((EDITIONS / "edition/verses.json").read_text())
    text = verses[1]["text"]
    for surah, count in enumerate([286, 200, 176, 120, 165, 206, 75, 129, 109, 123, 111], 2):
        for ayah in range(1, count + 1):
            verses.append({"surah": surah, "ayah": ayah, "text": text})
    manifest["last_surah"] = 12
    data = json.dumps(verses, ensure_ascii=False).encode()
    manifest["verses_sha256"] = hashlib.sha256(data).hexdigest()
    (package / "verses.json").write_bytes(data)
    (package / "manifest.json").write_text(json.dumps(manifest))
    install(binary, env, package)


def back(term):
    """Return to the previous page through the Saleh menu, without the keyboard."""
    term.click("◆")
    term.expect("Kembali ")
    term.click("Kembali ")


def unmarked(lines):
    """Drop the recitation marker, which moves while the recording plays."""
    return [line.replace("♪", " ") for line in lines]


def check_pointer(binary, profile):
    env = prepare_local(binary, profile)
    install_long_list(binary, env, profile)
    install(binary, env, EDITIONS / "translation-b")
    seek_log = profile / "seek-events"

    with Terminal(binary, env, language="id", size=(28, 12)) as term:
        # Mouse only from Pustaka to Baca, Dengar, pause, time seek and back to Baca.
        term.expect("▌  1  Al-Fatihah")
        search = "┌ Buka cepat"
        term.click("⌕")
        term.expect(search)
        term.send(b"\x1b")
        term.wait(lambda: not any(term.screen.points(search)), "closed search")
        term.click("⌕")
        term.expect(search)
        term.send("2:255")
        term.expect(" 2:255▏")
        term.click("▌  Al-Baqarah", count=2)
        term.expect("255/286")
        back(term)
        term.expect("▌  1  Al-Fatihah")
        header = term.screen.lines()[0]
        other_row = term.point("2  Al-Baqarah")
        term.mouse_event(4, other_row)
        term.mouse_event(4, other_row, "m")
        term.settle()
        assert any(term.screen.points("▌  1  Al-Fatihah"))
        term.click("2  Al-Baqarah")
        term.expect("▌  2  Al-Baqarah")
        term.wheel("2  Al-Baqarah", 65)
        term.wheel("┃", 65)
        term.expect("12  Yusuf")
        assert not any(term.screen.points("▌ 12  Yusuf"))
        term.click("7  Al-A'raf", count=2)
        term.expect("1/206")
        back(term)
        term.wheel("7  Al-A'raf", 64, count=3)
        term.click("1  Al-Fatihah", count=2)
        term.expect("1/7")
        assert term.screen.lines()[0] == header, term.screen.lines()
        term.wheel("▌  1", 65, count=2)
        term.expect("3/7")
        term.expect("Second line.")
        text_lines = unmarked(term.screen.lines()[2:10])
        term.click("◆")
        term.click("Lihat")
        term.click_button("Dengar")
        term.expect(" Lokal ")
        # Small terminals drop the side panel, so a double click plays the row.
        term.click("Al-Fatihah · Sy", count=2)
        term.expect_dock("playing", "0:03/0:12 Al-Fatihah")
        term.expect("0:03")
        term.expect("3/7")
        # The dock has the same height while idle and playing on this terminal.
        assert text_lines == unmarked(term.screen.lines()[2:10]), term.screen.lines()
        translation = [line for line in term.screen.lines()[2:11]
                       if line[2:6] == "    " and line.strip(" ♪▌")]
        assert len(translation) >= 4, term.screen.lines()
        term.click_dock()
        term.click_button("Jeda")
        term.expect(" Lanjut ")
        start, end = term.track()
        term.mouse_event(0, start)
        term.mouse_event(32, end)
        term.expect("→ 0:12")
        assert not seek_log.exists()
        term.mouse_event(0, (end[0] + 3, end[1]), "m")
        term.expect("0:03")
        term.wait(seek_log.exists, "seek request")
        assert seek_log.read_text().splitlines() == ["12.0"]
        term.click_button("Tutup")
        term.expect("3/7")
        term.expect_dock("paused")
        term.expect("Example note.")

        term.resize(28, 19)
        term.expect_dock("paused", "0:03/0:12")
        assert not any(term.screen.points("◀◀   ▶   ▶▶"))
        term.resize(28, 20)
        term.expect("◀◀   ▶   ▶▶")
        term.expect("Lokal")
        assert term.screen.lines()[-3].strip().startswith("❚❚")

        term.resize(120, 30)
        term.expect("Ayat 3/7")
        term.expect("◀◀   ▶   ▶▶")
        start, end = term.track()
        term.mouse_event(0, start)
        term.mouse_event(32, end)
        term.expect("→ 0:12")
        term.resize(80, 24)
        term.expect("Ayat 3/7")
        term.mouse_event(0, (80, 22), "m")
        term.expect("Example note.")
        assert seek_log.read_text().splitlines() == ["12.0"]

        start, end = term.track()
        term.mouse_event(0, end)
        term.expect("→ 0:12")
        term.send(b"\x1b")
        term.wait(lambda: not any(term.screen.points("→ 0:12")), "cancelled drag")
        term.mouse_event(0, start, "m")
        term.expect("Ayat 3/7")
        assert seek_log.read_text().splitlines() == ["12.0"]

        # The rendered dock and keyboard bindings control the same playback session.
        term.click("▶   ▶▶")
        term.expect_dock("playing")
        term.send(" ")
        term.expect_dock("paused")
        term.click("▶▶")
        term.wait(lambda: seek_log.read_text().splitlines() == ["12.0", "8.125"], "dock seek")
        term.send(".")
        term.wait(lambda: seek_log.read_text().splitlines() == ["12.0", "8.125", "8.125"], "keyboard seek")

        # Click a filtered result after a resize. Heading and modal targets are exclusive.
        back(term)
        term.expect("/ Cari")
        term.click("/ Cari")
        term.expect("/ ▏")
        term.send("012")
        term.expect("/ 012▏")
        term.expect("12  Yusuf")
        term.resize(46, 18)
        term.expect("12  Yusuf")
        term.click("12  Yusuf", count=2)
        term.expect("Ayat 1/111")
        term.mouse_event(2, term.point("▌  1"))
        term.expect("┌ Aksi")
        term.click("Sumber")
        term.expect("Saleh test data")
        term.click("◆")
        term.expect("Saleh test data")
        term.click_button("Tutup")
        term.expect("Ayat 1/111")
        term.click("◆")
        term.click_button("Keluar")
        term.restored()

    with Terminal(binary, dict(env, NO_DURATION="1")) as term:
        open_recording(term)
        term.expect_dock("playing")
        term.click_dock()
        term.expect("Duration unavailable")
        assert not any(term.screen.points(" Time "))
        term.process.send_signal(signal.SIGTERM)
        term.restored()

    with Terminal(binary, dict(env, NOT_SEEKABLE="1")) as term:
        open_recording(term)
        term.click_dock()
        term.expect("This recording does not support seeking.")
        assert not any(term.screen.points(" Time "))
        term.click_button("Close")
        term.quit()

    with Terminal(binary, dict(env, FAIL_SEEK="1")) as term:
        term.expect("Library")
        term.send(b"\r\x1b[Bl0")
        term.expect_dock("playing")
        term.click_dock()
        term.click_button("Time")
        term.send(b"0:07\r")
        term.expect("command failed")
        term.click_button("Close")
        term.expect("Ayah 2/7")
        term.quit()


def check_download(binary, profile, runner):
    assert runner, "The download check requires the fixture CLI runner"
    env = fixture_env(profile)

    def position():
        with sqlite3.connect(profile / "recordings.sqlite3") as db:
            return db.execute("SELECT digest, ms FROM positions").fetchone()

    with Terminal(binary, env, offline=False, runner=runner) as term:
        term.send(b"\x10@husary")
        term.expect("┌ Quick open")
        term.expect("Search MP3Quran")
        assert not any(term.screen.points("Mahmoud Khalil"))
        term.send(b"\r")
        term.expect("> MP3Quran reciters")
        term.send(b"\x10@husary")
        term.expect("┌ Quick open")
        term.expect("▌  Mahmoud Khalil Al-Hussary")
        term.send(b"\r")
        term.expect("mahmoud-husary/r1")
        term.click_button("Select")
        term.expect("001  Al-Fatihah")
        term.click_button("Stream")
        term.expect_dock("playing")
        term.expect("Stream")
        term.click("Listen")
        term.click(" Catalog ")
        term.expect("Search MP3Quran")
        term.send(b"\x1b[F\r")
        term.expect("Reciter name")
        term.send(b"hussary\r")
        term.expect("> MP3Quran reciters")
        term.send(b"\r")
        term.expect("mahmoud-husary/r1")
        term.send(b"\r")
        term.expect("001  Al-Fatihah")
        term.click_button("Download")
        term.expect("Available offline")
        term.expect("#1")
        term.click_button("Play")
        term.wait(
            lambda: term.dock()[0] == "playing" and "Local" in term.dock()[1],
            "local playback",
        )
        term.send(" ")
        term.expect_dock("paused")
        saved = position()
        assert saved and saved[1] == 3125, saved
        term.quit()

    shutil.rmtree(profile / "cache")
    (profile / "last-seek").unlink(missing_ok=True)
    with Terminal(binary, env, runner=runner) as term:
        term.send("l")
        term.expect("mahmoud-husary/r1")
        term.send(b"\r")
        term.expect_dock("playing")
        term.send(" ")
        term.expect_dock("paused")
        term.quit()
    restored = position()
    assert restored == saved, (saved, restored)
    assert (profile / "last-seek").read_text() == "3.125"
    asset = profile / "recordings/assets" / (saved[0] + ".mp3")
    assert hashlib.sha256(asset.read_bytes()).hexdigest() == saved[0]


def check_catalog(binary, profile, runner):
    assert runner, "The catalog check requires the fixture CLI runner"
    env = fixture_env(profile)
    site = profile / "site"
    shutil.copytree(CATALOGS / "sharded", site)
    added = subprocess.run([binary, *runner], capture_output=True, text=True, env=dict(
        env, SALEH_TEST_CLI_ARGS=json.dumps(["--offline", "catalog", "add", str(site), "--yes"])))
    assert added.returncode == 0, added.stderr + added.stdout

    with Terminal(binary, env, offline=False, runner=runner) as term:
        term.send("l")
        term.click(" Catalog ")
        term.expect("Sample catalog")
        term.expect("Unverified")
        term.expect("Search MP3Quran")
        term.click("Sample catalog")
        term.send(b"\r")
        term.expect("Catalog · Sample catalog")
        term.expect("Mahmoud Khalil Al-Hussary")
        term.expect("Juz Amma")
        term.send(b"\r")
        term.expect("mahmoud-husary/r1")
        term.expect("001  Al-Fatihah")
        term.click_button("Stream")
        term.expect_dock("playing")
        term.quit()


def add_recording(profile, surah):
    folder = profile / f"recordings/{surah}"
    shutil.copytree(FIXTURES / "recording", folder)
    manifest = json.loads((folder / "manifest.json").read_text())
    manifest.update(surah=surah, id=f"tone-{surah}")
    (folder / "manifest.json").write_text(json.dumps(manifest))


def check_queue(binary, profile):
    env = prepare_local(binary, profile)
    install_long_list(binary, env, profile)
    add_recording(profile, 2)
    loaded = profile / "loaded"

    def loads(*names):
        term.wait(lambda: loaded.exists() and loaded.read_text().splitlines() == list(names),
                  ("loaded", names))

    def lines(name):
        path = profile / name
        return path.read_text().splitlines() if path.exists() else []

    with Terminal(binary, env) as term:
        term.expect("› Library")
        term.send(b"2")
        term.expect("› Local recordings")
        term.expect("Al-Baqarah")
        term.send(b"+")
        term.expect("to the queue")
        term.send(b"\x1b[B+")
        term.expect("Queue · 2")
        term.click("Queue · 2")
        term.expect("1.")
        term.send(b"\r")
        term.expect_dock("playing", "Al-Fatihah")
        loads("1")
        # The dock offers only the moves the queue allows.
        term.expect("▶▶")
        term.send(b">")
        term.expect_dock("playing", "Al-Baqarah")
        loads("1", "2")
        term.send(b"<")
        term.expect_dock("playing", "Al-Fatihah")
        loads("1", "2", "1")
        # The queue moves on by itself when a track ends, and stops after the last one.
        (profile / "end-track").touch()
        term.expect_dock("playing", "Al-Baqarah")
        loads("1", "2", "1", "2")
        # In the library r refreshes, so repeat goes through the dock chip there.
        term.click("↻ off")
        term.wait(lambda: lines("loop-events") == ["inf"], "repeat surah")
        term.click("↻ surah")
        term.wait(lambda: lines("loop-events") == ["inf", "no"], "repeat off")
        term.send(b"]]")
        term.wait(lambda: lines("speed-events") == ["1.25", "1.5"], "faster")
        term.expect("1.5×")
        term.send(b"[")
        term.wait(lambda: lines("speed-events") == ["1.25", "1.5", "1.25"], "slower")
        term.click("↻ off")
        term.wait(lambda: lines("loop-events") == ["inf", "no", "inf"], "repeat again")
        (profile / "end-track").touch()
        term.wait(lambda: term.dock()[0] is None, "queue finished")
        term.quit()
    # Speed and repeat stay in the profile for the next recording.
    with Terminal(binary, env, mouse=False) as term:
        term.expect("› Library")
        term.send(b" ")
        term.expect_dock("playing")
        term.wait(lambda: lines("speed-events")[-1] == "1.25", "saved speed")
        term.wait(lambda: lines("loop-events")[-1] == "inf", "saved repeat")
        term.send(b"\r")
        term.expect("› Al-Fatihah 1:1")
        term.send(b"r")
        term.wait(lambda: lines("loop-events")[-1] == "no", "repeat key while reading")
        term.expect("↻ off")
        term.quit()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        binary = sys.argv[1]
        profile = Path(directory)
        mode = sys.argv[2] if len(sys.argv) > 2 else ""
        if mode == "download":
            check_download(binary, profile, sys.argv[3:])
        elif mode == "catalog":
            check_catalog(binary, profile, sys.argv[3:])
        elif mode == "keys":
            check_global_keys(binary, profile)
        elif mode == "after-playback":
            check_keys_after_playback(binary, profile)
        elif mode == "keyboard":
            check_keyboard(binary, profile)
        elif mode == "queue":
            check_queue(binary, profile)
        elif mode == "mouse":
            check_pointer(binary, profile)
        else:
            check_local(binary, profile)
