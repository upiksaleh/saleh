#!/usr/bin/env python3
"""Stand in for mpv on its inherited IPC socket."""
import json
import os
from pathlib import Path
import select
import socket
import sys

if "--version" in sys.argv:
    print("mpv test player")
    sys.exit()

ipc = socket.socket(fileno=1)
reader = ipc.makefile("rb")
profile = Path(os.environ["SALEH_DATA_DIR"])


def send(message):
    ipc.sendall(json.dumps(message).encode() + b"\n")


for line in reader:
    msg = json.loads(line)
    cmd = msg["command"]
    if cmd == ["quit"]:
        (profile / "player-quit").touch()
        break
    reply = {"request_id": msg["request_id"], "error": "success"}
    if cmd[0] == "loadfile":
        _, target, mode = cmd
        assert mode == "replace"
        if target == "fd://0":
            if "--demuxer-lavf-format=mp3" in sys.argv:
                audio, = profile.glob("recordings/assets/*.mp3")
            else:
                audio = profile / "recordings/1/audio.wav"
            assert os.path.samestat(os.fstat(0), audio.stat())
        else:
            assert target == "https://server13.mp3quran.net/husr/001.mp3"
            assert "--demuxer-lavf-format=mp3" in sys.argv
        send(reply)
        # No commands should arrive until the media is ready.
        assert not select.select([ipc], [], [], 0.20)[0]
        send({"event": "file-loaded"})
        send({"event": "playback-restart"})
        continue
    if cmd[0] == "seek":
        (profile / "last-seek").write_text(str(cmd[1]))
        with (profile / "seek-events").open("a") as log:
            print(cmd[1], file=log)
        if os.getenv("FAIL_SEEK"):
            reply["error"] = "command failed"
        else:
            send({"event": "seek"})
            send({"event": "playback-restart"})
    elif cmd == ["get_property", "time-pos"]:
        send({"request_id": 0, "error": "success", "data": 99})
        reply["data"] = 3.125
    elif cmd == ["get_property", "idle-active"]:
        reply["data"] = False
    elif cmd == ["get_property", "seekable"]:
        reply["data"] = not os.getenv("NOT_SEEKABLE")
    elif cmd == ["get_property", "duration"]:
        if os.getenv("NO_DURATION"):
            reply["error"] = "property unavailable"
        else:
            reply["data"] = 12.0
    else:
        assert cmd in (["set_property", "pause", True], ["set_property", "pause", False])
        with (profile / "pause-events").open("a") as log:
            print(cmd[2], file=log)
    send(reply)
