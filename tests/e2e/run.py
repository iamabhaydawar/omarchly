#!/usr/bin/env python3
"""End-to-end tests: the real app on a screen nobody sees.

  cargo build --release --locked -p omarchly
  tests/e2e/run.py [--app target/release/omarchly] [--keep DIR] [name...]

Each test gets its own headless sway, D-Bus, home folder, recorder and AI
service, so nothing touches your desktop, microphone, settings or accounts.
They run side by side and take about half a minute together.
Needs: sway, dbus, python-gobject, at-spi2-core; grim for pictures.
"""
import argparse, concurrent.futures, glob, http.server, json, os, re, shutil, signal, subprocess, sys, tempfile, threading, time
from pathlib import Path
from tones import WORDS, word

HERE = Path(__file__).resolve().parent
PAGES = "home modes practice general calendar keybinds profile privacy language models experimental".split()
BURSTS = 5
LAST_WORD = 1 + 2.5 * (BURSTS - 1) + 1.5  # when the last burst ends


def service(limited=(), dropped=(), delay=0.5, broke=False, says="The {} point is about {} things."):
    """The AI: transcribes tones, answers questions, and fails on request."""

    class Handler(http.server.BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def reply(self, code, body, kind="application/json", **headers):
            self.send_response(code)
            self.send_header("content-type", kind)
            self.send_header("content-length", str(len(body)))
            for k, v in headers.items():
                self.send_header(k.replace("_", "-"), v)
            self.end_headers()
            try:
                self.wfile.write(body)
            except BrokenPipeError:
                pass  # the app was closed on purpose

        def do_GET(self):
            self.reply(200, b'{"data":[{"id":"fake"}]}')

        def do_POST(self):
            body = self.rfile.read(int(self.headers["content-length"]))
            if "transcriptions" not in self.path:
                self.server.chats.append(json.loads(body))
                if broke:
                    return self.reply(429, b'{"error":{"message":"You have no credits remaining.","type":"insufficient_quota"}}')
                parts = ["It came down to ", "[main reason]."]
                lines = [json.dumps({"choices": [{"index": 0, "delta": {"content": p}}]}) for p in parts]
                lines += [json.dumps({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}), "[DONE]"]
                return self.reply(200, "".join(f"data: {l}\n\n" for l in lines).encode(), "text/event-stream")
            with self.server.lock:
                self.server.calls += 1
                call = self.server.calls
            if call in limited:
                return self.reply(429, b"{}", retry_after="1")
            if call in dropped:
                self.close_connection = True
                return self.connection.close()
            time.sleep(delay)
            heard = word(body)
            self.reply(200, json.dumps({"text": says.format(heard, heard)}).encode())

    s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    s.daemon_threads, s.lock, s.calls, s.chats = True, threading.Lock(), 0, []
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return s


def wait_for(what, check, seconds=10):
    until = time.time() + seconds
    while time.time() < until:
        got = check()
        if got:
            return got
        time.sleep(0.05)
    raise AssertionError(f"waited {seconds} s for {what}")


class World:
    """One invisible desktop with the app on it."""

    def __init__(self, app, folder, small_disk=False, secrets=None, transcriber="openai-compatible", fallback=False, call=False, **service_options):
        self.app, self.dir, self.procs = app, Path(folder).resolve(), []
        self.small_disk = small_disk
        self.ai = service(**service_options)
        for d in ("home", "cfg/omarchly", "data", "state"):
            (self.dir / d).mkdir(parents=True)
        # Sockets need a short path.
        self.run = Path(tempfile.mkdtemp(prefix="oe2e-"))
        base = f"http://127.0.0.1:{self.ai.server_port}/v1"
        (self.dir / "cfg/omarchly/config.toml").write_text(f"""
[ai]
fast_model = "custom:fake"
[providers]
custom_url = "{base}"
[transcription]
provider = "{transcriber}"
offline_fallback = {str(fallback).lower()}
base_url = "{base}"
model = "fake"
[audio]
detector = "loudness"
[assistant]
include_screen = false
[ui]
tray = false
[experimental]
interview_practice = true
""")
        if secrets is not None:
            (self.dir / "cfg/omarchly/secrets.toml").write_text(secrets)
        keep = {k: v for k, v in os.environ.items() if k in ("LANG", "USER", "LOGNAME", "TZ")}
        self.env = keep | ({"E2E_CALL": "1"} if call else {}) | {
            "PATH": f"{HERE}/bin:/usr/bin:/bin", "HOME": f"{self.dir}/home", "E2E_DIR": str(self.dir),
            "XDG_RUNTIME_DIR": str(self.run), "XDG_CONFIG_HOME": f"{self.dir}/cfg",
            "XDG_DATA_HOME": f"{self.dir}/data", "XDG_STATE_HOME": f"{self.dir}/state",
            "GDK_BACKEND": "wayland", "GDK_DEBUG": "no-portals", "GSK_RENDERER": "cairo", "ATSPI_DBUS_IMPLEMENTATION": "dbus-daemon",
            "WLR_BACKENDS": "headless", "WLR_LIBINPUT_NO_DEVICES": "1", "WLR_RENDERER": "pixman",
        }

    def __enter__(self):
        try:
            self.spawn("bus", ["dbus-daemon", "--session", "--nofork", f"--address=unix:path={self.run}/bus"])
            self.env["DBUS_SESSION_BUS_ADDRESS"] = f"unix:path={self.run}/bus"
            wait_for("D-Bus", (self.run / "bus").exists)
            (self.dir / "sway.conf").write_text("output HEADLESS-1 resolution 1600x1000\nxwayland disable\n")
            self.spawn("sway", ["sway", "-c", str(self.dir / "sway.conf")])
            find = lambda: [p for p in glob.glob(f"{self.run}/wayland-*") if not p.endswith(".lock")]
            self.env["WAYLAND_DISPLAY"] = Path(wait_for("sway", find)[0]).name
            command = [self.app, "--background"]
            if self.small_disk:
                mount = f'mount -t tmpfs -o size=256k,mode=700 none "{self.dir}/data" && exec "$0" "$@"'
                command = ["unshare", "--map-current-user", "--mount", "--keep-caps", "sh", "-c", mount, *command]
            self.main = self.spawn("app", command)
            name = ["busctl", f"--address={self.env['DBUS_SESSION_BUS_ADDRESS']}", "call", "org.freedesktop.DBus", "/", "org.freedesktop.DBus", "NameHasOwner", "s", "dev.omarchly.Omarchly"]
            wait_for("the app", lambda: "true" in subprocess.run(name, env=self.env, capture_output=True, text=True).stdout)
            assert json.loads(self.do("status"))["running"]
            return self
        except BaseException:
            self.__exit__()
            raise

    def __exit__(self, *_):
        for p in reversed(self.procs):
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(4)
                except subprocess.TimeoutExpired:
                    p.kill()
                    p.wait()
        self.ai.shutdown()
        shutil.rmtree(self.run, ignore_errors=True)

    def spawn(self, name, command):
        with open(self.dir / f"{name}.log", "w") as log:
            self.procs.append(subprocess.Popen(command, env=self.env, stdout=log, stderr=log))
        return self.procs[-1]

    def do(self, *command):
        r = subprocess.run([self.app, *command], env=self.env, capture_output=True, text=True, timeout=15)
        assert r.returncode == 0, f"{command}: {r.stderr}"
        return r.stdout

    def ui(self, *command):
        r = subprocess.run([sys.executable, HERE / "ui.py", *command], env=self.env, capture_output=True, text=True, timeout=30)
        assert r.returncode == 0, f"ui {command}: {r.stderr}"
        return r.stdout

    def listen(self):
        self.do("listen", "on")
        self.began = time.time()

    def until(self, seconds):
        time.sleep(max(0, self.began + seconds - time.time()))

    def ended(self):
        self.main.wait(8)

    @property
    def data(self):
        # A small disk is only mounted for the app itself.
        return Path(f"/proc/{self.main.pid}/root{self.dir}/data" if self.small_disk else self.dir / "data") / "omarchly"

    def sessions(self):
        """Saved sessions, oldest first. Fails if one is damaged."""
        return [json.loads(p.read_text()) for p in sorted((self.data / "sessions").glob("[!.]*.json"))]


def said(session):
    """Which bursts a session holds, by number."""
    return [WORDS.index(u["text"].split()[1]) for u in session["transcript"]]


ALL = list(range(BURSTS))
FAILURES = dict(limited=(2, 3), dropped=(5,))  # often the same piece, three times in a row


def quit_keeps_everything(world):
    with world(**FAILURES) as w:
        w.listen()
        w.do("ask", "Why did sales fall?")
        w.until(LAST_WORD + 0.2)
        w.do("quit")
        w.ended()
        (s,) = w.sessions()
        assert said(s) == ALL, f"heard {said(s)}"
        assert s["exchanges"][0]["answer"] == "It came down to [main reason]."
        rules = w.ai.chats[0]["messages"][0]["content"]
        assert "a made-up detail is worse than a gap" in rules, "the AI isn't told to leave gaps"


def logout_keeps_everything(world):
    with world(**FAILURES) as w:
        w.listen()
        w.until(LAST_WORD + 0.2)
        w.main.send_signal(signal.SIGTERM)
        w.ended()
        (s,) = w.sessions()
        assert said(s) == ALL, f"heard {said(s)}"


OUTAGE = range(1, 1000)


def heard_offline(session):
    return [WORDS.index(u["text"].split()[1]) for u in session["transcript"] if u["text"].endswith("heard offline.")]


def helper_ended(w):
    """The app started one helper, and it's gone again."""
    (pid,) = (w.dir / "helpers").read_text().split()

    def ended():
        try:
            # Z: it has ended, but nothing cleared it away, as in GitHub's container.
            return Path(f"/proc/{pid}/stat").read_text().rpartition(")")[2].split()[0] == "Z"
        except FileNotFoundError:
            return True

    wait_for("the helper to end", ended, 3)


def service_down_is_heard_offline(world):
    with world(fallback=True, dropped=OUTAGE) as w:
        w.do("show")
        w.listen()
        wait_for("the message", lambda: "written down on this computer" in w.ui("tree"), 12)
        w.until(LAST_WORD + 0.2)
        w.do("quit")
        w.ended()
        (s,) = w.sessions()
        assert said(s) == ALL, f"heard {said(s)}"
        assert heard_offline(s) == ALL, f"heard {heard_offline(s)} offline"
        assert w.ai.calls <= 6, f"kept asking a service that's down: {w.ai.calls} times"
        helper_ended(w)


def service_down_while_quitting_is_heard_offline(world):
    with world(fallback=True, dropped=range(BURSTS, 1000)) as w:
        w.listen()
        w.until(LAST_WORD + 0.2)
        w.do("quit")
        w.ended()
        (s,) = w.sessions()
        assert said(s) == ALL, f"heard {said(s)}"
        assert heard_offline(s) == [BURSTS - 1], f"heard {heard_offline(s)} offline"
        helper_ended(w)


def offline_can_be_the_choice(world):
    with world(transcriber="tinyasr") as w:
        w.listen()
        w.until(LAST_WORD + 0.2)
        w.main.send_signal(signal.SIGTERM)
        w.ended()
        (s,) = w.sessions()
        assert heard_offline(s) == ALL, f"heard {heard_offline(s)}"
        assert w.ai.calls == 0, "speech left the computer"
        helper_ended(w)


def crash_keeps_what_was_heard(world):
    with world() as w:
        w.listen()
        w.until(LAST_WORD + 1.5 + 3.5)  # written down, then saved within 3 s
        w.main.kill()
        w.ended()
        assert w.sessions(), "nothing was saved"
        assert said(w.sessions()[0]) == ALL, f"heard {said(w.sessions()[0])}"


def new_session_leaves_last_words_in_the_old_one(world):
    with world(delay=1.5) as w:
        w.listen()
        w.until(LAST_WORD + 0.2)
        w.do("clear")
        time.sleep(6)
        w.do("quit")
        w.ended()
        old, new = w.sessions()
        assert said(old) == ALL, f"the old session heard {said(old)}"
        assert said(new)[:1] == [BURSTS] and min(said(new)) >= BURSTS, f"the new session heard {said(new)}"


def going_back_to_a_session_brings_its_last_words(world):
    with world(delay=2.5) as w:
        w.listen()
        w.until(LAST_WORD + 0.2)
        w.do("clear")
        time.sleep(0.4)
        w.do("resume")
        time.sleep(7)
        w.do("quit")
        w.ended()
        old = w.sessions()[0]
        assert said(old)[:BURSTS] == ALL, f"heard {said(old)}"
        assert len(said(old)) > BURSTS, "recording didn't carry on"


def switching_back_and_forth_loses_nothing(world):
    with world(delay=4) as w:
        w.listen()
        w.until(LAST_WORD + 0.2)
        w.do("clear")
        time.sleep(0.3)
        w.do("resume")
        w.do("ask", "Why did sales fall?")
        time.sleep(0.7)
        w.do("clear")
        time.sleep(6)
        w.do("quit")
        w.ended()
        old = w.sessions()[0]
        assert said(old)[:BURSTS] == ALL, f"heard {said(old)}"
        assert len(old["exchanges"]) == 1, "the answer is gone"


def earlier_answers_scroll_back(world):
    with world() as w:
        status = lambda: json.loads(w.do("status"))
        for n in range(1, 13):
            w.do("ask", f"Question number {n}?")
            wait_for("the answer", lambda: status()["answers"] == n and not status()["answering"])
        assert status()["answers_showing"] == 1
        assert "number 11?" not in w.ui("tree")
        w.do("scroll", "up")
        wait_for("earlier answers", lambda: "number 11?" in w.ui("tree"))
        assert "number 1?" not in w.ui("tree"), "all drawn at once"
        w.ui("click", "↑ 1 earlier answer")
        wait_for("the first one", lambda: "number 1?" in w.ui("tree"))
        assert status()["answers_showing"] == 12
        w.ui("click", "↓ Latest")
        wait_for("the newest alone", lambda: status()["answers_showing"] == 1)
        w.do("clear")
        wait_for("an empty session", lambda: status()["answers"] == 0)
        w.do("resume")
        wait_for("its answers back", lambda: status()["answers"] == 12)
        assert "number 12?" in w.ui("tree")
        problems = [l for l in (w.dir / "app.log").read_text().splitlines() if re.search(r"CRITICAL|panicked", l)]
        assert not problems, "\n".join(problems[:5])


def questions_are_listed(world):
    with world(says="Let's move on. How would you explain the {} point? Take your time.") as w:
        w.do("show")
        w.do("ask", "Why did sales fall?")
        wait_for("the answer", lambda: "[main reason]" in w.ui("tree"))
        w.ui("click", "Questions")
        wait_for("why there are none", lambda: "No questions heard yet" in w.ui("tree"))
        w.listen()
        wait_for("a line", lambda: json.loads(w.do("status"))["transcript_lines"] >= 1)
        w.ui("click", "Questions")
        listed = lambda: int((re.search(r"Questions asked · (\d+)", w.ui("tree")) or [0, 0])[1])
        first = wait_for("the list", listed)
        wait_for("new ones joining it", lambda: listed() > first, 15)
        w.ui("click", "Questions")
        wait_for("the answer again", lambda: not listed() and "[main reason]" in w.ui("tree"))


def live_answers_come_by_themselves(world):
    with world(call=True, says="Let's move on. How would you explain the {} point? Take your time.") as w:
        asked = lambda: [c for c in w.ai.chats if "Someone in my meeting just asked" in json.dumps(c)]
        status = lambda: json.loads(w.do("status"))
        w.do("show")
        assert not status()["live_answers"]
        w.listen()
        wait_for("a question", lambda: status()["transcript_lines"] >= 1)
        time.sleep(1)
        assert not asked(), "off until you turn it on"
        w.do("live", "on")
        wait_for("the setting", lambda: status()["live_answers"])
        wait_for("a live answer", asked, 15)
        wait_for("it in the overlay", lambda: "[main reason]" in w.ui("tree"))
        time.sleep(3)
        assert len(asked()) == 1, "not one after another"


def notes_are_written_when_a_session_ends(world):
    with world(says="We agreed that the {} point needs a new budget before the end of March this year.") as w:
        w.listen()
        w.until(LAST_WORD + 1)
        w.do("listen", "off")
        written = lambda: [s for s in w.sessions() if "[main reason]" in (s.get("notes") or "")]
        wait_for("the notes", written, 15)


def avoiding_focus_changes_the_window(world):
    with world() as w:
        status = lambda: json.loads(w.do("status"))
        config = w.dir / "cfg/omarchly/config.toml"
        w.do("show")
        w.do("detectable", "on")
        wait_for("a normal window", lambda: not status()["private"] and not status()["avoid_focus"])
        config.write_text(config.read_text().replace("[ui]\n", "[ui]\navoid_focus = true\n"))
        w.do("reload")
        wait_for("the option", lambda: status()["avoid_focus"])
        assert status()["visible"] and not status()["private"], "still detectable"
        assert not status()["has_keyboard"]
        w.do("ask", "Why did sales fall?")
        wait_for("the answer", lambda: "[main reason]" in w.ui("tree"))
        for to, private in (("off", True), ("on", False)):
            w.do("detectable", to)
            wait_for("the switch", lambda: status()["private"] == private)
            assert status()["avoid_focus"] and "[main reason]" in w.ui("tree")
        problems = [l for l in (w.dir / "app.log").read_text().splitlines() if re.search(r"CRITICAL|panicked", l)]
        assert not problems, "\n".join(problems[:5])


def deleted_session_stays_deleted(world):
    with world(delay=2.5) as w:
        w.do("dashboard", "privacy")
        w.listen()
        w.until(LAST_WORD - 1)
        w.ui("click", "Delete all…")
        w.until(LAST_WORD + 0.2)
        assert any(0 in said(s) for s in w.sessions()), "nothing to delete"
        w.do("clear")
        w.ui("click", "Delete all")  # the question's button
        wait_for("the deletion", lambda: not any(0 in said(s) for s in w.sessions()), 3)
        time.sleep(3.5)
        assert not any(0 in said(s) for s in w.sessions()), "a deleted session came back"


def deleting_the_session_going_on_starts_a_new_one(world):
    with world() as w:
        w.do("dashboard", "privacy")
        w.listen()
        w.until(5)
        wait_for("the first save", lambda: any(0 in said(s) for s in w.sessions()))
        w.ui("click", "Delete all…")
        w.ui("click", "Delete all")
        wait_for("the deletion", lambda: not any(0 in said(s) for s in w.sessions()), 3)
        w.until(LAST_WORD + 1)
        w.do("quit")
        w.ended()
        (s,) = w.sessions()
        # The recorder started again, and its words are numbered on from there.
        assert min(said(s)) >= BURSTS, f"what was deleted came back: {said(s)}"


def full_disk_damages_nothing(world):
    with world(small_disk=True) as w:
        w.listen()
        w.do("ask", "Why did sales fall?")
        before = wait_for("the first save", w.sessions)
        filler = w.data / "filler"
        with open(filler, "wb", buffering=0) as f:
            try:
                while True:
                    f.write(b"x" * 4096)
            except OSError:
                pass
        w.until(8)
        (s,) = w.sessions()  # still readable
        assert s["exchanges"] == before[0]["exchanges"]
        assert w.main.poll() is None, "the app ended"
        w.do("ask", "What about a full disk?")
        wait_for("the answer", lambda: len(w.ai.chats) == 2)
        time.sleep(0.7)  # the app tried to save it
        (s,) = w.sessions()
        assert s["exchanges"] == before[0]["exchanges"], "a failed save changed the file"
        filler.unlink()
        w.until(LAST_WORD + 1.5 + 3.5)
        (s,) = w.sessions()
        assert said(s) == ALL, f"after making room it had {said(s)}"
        assert len(s["exchanges"]) == 2
        assert not list((w.data / "sessions").glob(".*")), "half-written files were left behind"


def damaged_keys_are_kept_and_reported(world):
    damaged = '# mine\ngroq = "made-up-key'
    with world(secrets=damaged) as w:
        folder = w.dir / "cfg/omarchly"
        time.sleep(10)  # hidden since login: the warning waits to be seen
        w.do("show")
        time.sleep(0.5)
        screen = w.ui("tree")
        assert "saved keys can't be read" in screen, "no warning"
        assert "made-up-key" not in screen, "the key is on screen"
        doctor = subprocess.run([w.app, "doctor"], env=w.env, capture_output=True, text=True).stdout
        assert "mistake on line 2" in doctor and "made-up-key" not in doctor
        w.do("dashboard", "models")
        w.ui("type", KEY_FIELD, "another-made-up-key")
        w.ui("click", SAVE_BUTTON)
        wait_for("the new key", lambda: "another-made-up-key" in (folder / "secrets.toml").read_text())
        assert (folder / "secrets.toml.bak").read_text() == damaged, "the damaged file is gone"
        assert (folder / "secrets.toml").stat().st_mode & 0o777 == 0o600


def settings_turn_on_the_offline_fallback(world):
    with world() as w:
        config = w.dir / "cfg/omarchly/config.toml"
        w.do("dashboard", "models")
        for wanted in ("true", "false"):
            w.ui("click", FALLBACK_SWITCH)
            wait_for("the setting", lambda: f"offline_fallback = {wanted}" in config.read_text(), 3)


def effort_follows_the_model(world):
    with world() as w:
        config = w.dir / "cfg/omarchly/config.toml"
        page = lambda: w.ui("tree")
        w.do("dashboard", "models")
        wait_for("the settings of both models", lambda: "Custom effort: quick answers" in page() and "Claude effort: reasoning" in page())
        assert "Claude effort: quick answers" not in page(), "Claude isn't the model for quick answers"
        w.do("ask", "Why did sales fall?")
        wait_for("a question", lambda: w.ai.chats)
        assert "reasoning_effort" not in w.ai.chats[-1], "automatic leaves it to the model"
        config.write_text(config.read_text() + '\n[tuning.custom]\neffort = "medium"\n')
        w.do("reload")
        wait_for("the level", lambda: "combo box: medium" in page(), 3)
        asked = len(w.ai.chats)
        w.do("ask", "And then?")
        wait_for("another question", lambda: len(w.ai.chats) > asked)
        assert w.ai.chats[-1]["reasoning_effort"] == "medium"
        # Another provider: its name, its levels, its fast mode.
        w.do("model", "openai:gpt-6.1-sol")
        wait_for("OpenAI's settings", lambda: "OpenAI effort: quick answers" in page() and "OpenAI fast mode" in page(), 3)
        assert "Custom effort" not in page()
        w.ui("click", "OpenAI fast mode")
        wait_for("the setting", lambda: "[tuning.openai]\nfast_mode = true" in config.read_text(), 3)
        w.do("model", "openai:gpt-4o")
        wait_for("why there is none", lambda: "gpt-4o has no effort setting" in page(), 3)


def no_credit_is_said_plainly(world):
    with world(broke=True) as w:
        w.do("show")
        w.do("ask", "Why did sales fall?")
        wait_for("the message", lambda: "account is out of credit" in w.ui("tree"))


def every_page_opens(world):
    with world() as w:
        w.do("show")
        w.do("ask", "Why did sales fall?")
        wait_for("the answer", lambda: "[main reason]" in w.ui("tree"))
        seen = {}
        for page in PAGES:
            w.do("dashboard", page)
            time.sleep(0.4)
            assert json.loads(w.do("status"))["running"], page
            seen[page] = w.ui("tree")
            if shutil.which("grim"):
                subprocess.run(["grim", w.dir / f"{page}.png"], env=w.env, check=True)
        assert len(set(seen.values())) == len(PAGES), "some pages look the same"
        problems = [l for l in (w.dir / "app.log").read_text().splitlines() if re.search(r"CRITICAL|panicked", l)]
        assert not problems, "\n".join(problems[:5])


KEY_FIELD, SAVE_BUTTON = "Groq (chat, transcription) key", "Save keys"
FALLBACK_SWITCH = "Transcribe offline when the service fails"
TESTS = [f for n, f in list(globals().items()) if callable(f) and getattr(f, "__code__", None) and f.__code__.co_varnames[:1] == ("world",)]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--app", default=str(HERE.parents[1] / "target/release/omarchly"))
    ap.add_argument("--keep", help="keep each test's files (logs, sessions, pictures) in this folder")
    ap.add_argument("--jobs", type=int, default=min(len(TESTS), os.cpu_count() or 2))
    ap.add_argument("names", nargs="*", help=", ".join(t.__name__ for t in TESTS))
    a = ap.parse_args()
    tests = [t for t in TESTS if not a.names or t.__name__ in a.names]
    root = Path(a.keep or tempfile.mkdtemp(prefix="omarchly-e2e-")).resolve()

    def run(test):
        shutil.rmtree(root / test.__name__, ignore_errors=True)
        start = time.time()
        try:
            test(lambda **o: World(str(Path(a.app).resolve()), root / test.__name__, **o))
            problem = None
        except Exception as e:
            problem = f"{type(e).__name__}: {e}"
        return test.__name__, problem, time.time() - start

    failed = 0
    with concurrent.futures.ThreadPoolExecutor(a.jobs) as pool:
        for name, problem, took in pool.map(run, tests):
            failed += problem is not None
            print(f"{'ok  ' if problem is None else 'FAIL'}  {name.replace('_', ' ')} ({took:.0f} s)" + (f"\n        {problem}" if problem else ""), flush=True)
    print(f"\n{len(tests) - failed} of {len(tests)} passed")
    if not a.keep and not failed:
        shutil.rmtree(root)
    elif failed:
        print(f"Files: {root}")
    sys.exit(bool(failed))


if __name__ == "__main__":
    main()
