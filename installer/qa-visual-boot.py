#!/usr/bin/env python3
"""Collect screenshots from a disposable, isolated QEMU boot of Canary QA media.

Screenshots are evidence, not proof of login, persistence, or authentication.
No credentials, physical disks, host folders, or production network are used.
"""
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import time

from PIL import Image

ISO = Path(os.environ["VANTAGE_QA_ISO"])
SOURCE_SHA = os.environ["VANTAGE_QA_SOURCE_SHA"]
if not re.fullmatch(r"[0-9a-f]{40}", SOURCE_SHA):
    raise SystemExit("VANTAGE_QA_SOURCE_SHA must be a full lowercase Git commit SHA")
OUT = Path(os.environ["VANTAGE_EVIDENCE_DIR"])
OUT.mkdir(parents=True, exist_ok=True)
MONITOR = OUT / "qemu-monitor.sock"
RECORDS = []


def record(event, **details):
    item = {"elapsed_seconds": round(time.monotonic() - START, 2), "event": event}
    item.update(details)
    RECORDS.append(item)
    print(json.dumps(item), flush=True)


def wait_until(seconds, process):
    while time.monotonic() - START < seconds:
        if process.poll() is not None:
            raise RuntimeError(f"QEMU stopped unexpectedly with exit {process.returncode}")
        time.sleep(min(2, max(0.1, seconds - (time.monotonic() - START))))


def hmp_command(command):
    conn.sendall((command + "\n").encode("utf-8"))
    response = bytearray()
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        try:
            block = conn.recv(8192)
        except socket.timeout:
            continue
        if not block:
            raise RuntimeError("QEMU monitor connection closed")
        response.extend(block)
        if b"(qemu)" in response:
            break
    else:
        raise TimeoutError(f"QEMU monitor did not acknowledge {command!r}")
    return response.decode("utf-8", errors="replace")


def capture(name):
    ppm = OUT / (name + ".ppm")
    png = OUT / (name + ".png")
    response = hmp_command("screendump " + str(ppm))
    if not ppm.is_file() or ppm.stat().st_size < 200:
        raise RuntimeError("QEMU screendump failed: " + response)
    with Image.open(ppm) as photo:
        photo.convert("RGB").save(png, optimize=True)
        dimensions = [photo.width, photo.height]
    ppm.unlink()
    record("screenshot", name=name, size=dimensions, path=png.name)


def send_key(keys):
    output = hmp_command("sendkey " + keys)
    if "unknown" in output.lower() or "error" in output.lower():
        raise RuntimeError(f"QEMU refused {keys}: {output}")
    record("key", keys=keys)


def send_word(word):
    for character in word:
        send_key(character)
        time.sleep(0.12)


if not ISO.is_file() or ISO.stat().st_size < 100_000_000:
    raise SystemExit("Missing or invalid Vantage QA ISO")
START = time.monotonic()
accel = "kvm" if os.access("/dev/kvm", os.R_OK | os.W_OK) else "tcg,thread=multi"
cmd = [
    "qemu-system-x86_64", "-machine", "q35", "-accel", accel,
    "-cpu", "host" if accel == "kvm" else "max",
    "-smp", "2", "-m", "4096",
    "-cdrom", str(ISO), "-boot", "d",
    "-vga", "std", "-display", "none",
    "-monitor", f"unix:{MONITOR},server,nowait",
    "-serial", f"file:{OUT / 'serial.log'}",
    "-nic", "none", "-no-reboot",
]
(OUT / "test-metadata.json").write_text(
    json.dumps({"source_sha": SOURCE_SHA,
                "iso": ISO.name, "vm_mode": "software VGA",
                "acceleration": accel, "vm_command": cmd,
                "limitations": ["no actual mouse or touchpad", "no authenticated login",
                                "no persistence check", "no real GPU acceleration"]}, indent=2),
    encoding="utf-8",
)
record("start", acceleration=accel)
with (OUT / "qemu-output.log").open("wb") as log:
    process = subprocess.Popen(cmd, stdout=log, stderr=subprocess.STDOUT)
    conn = socket.socket(socket.AF_UNIX)
    conn.settimeout(1)
    try:
        deadline = time.monotonic() + 30
        while not MONITOR.exists():
            if process.poll() is not None:
                raise RuntimeError("QEMU exited before exposing its monitor")
            if time.monotonic() > deadline:
                raise TimeoutError("QEMU monitor socket was not created")
            time.sleep(0.5)
        while True:
            try:
                conn.connect(str(MONITOR))
                break
            except (ConnectionRefusedError, FileNotFoundError):
                if process.poll() is not None:
                    raise RuntimeError("QEMU exited before accepting monitor connection")
                if time.monotonic() > deadline:
                    raise
                time.sleep(0.4)
        conn.settimeout(2)
        greeting = conn.recv(8192).decode("utf-8", errors="replace")
        record("monitor_connected", greeting=greeting[:180])
        wait_until(20, process)
        send_key("ret")
        wait_until(85, process)
        capture("01-boot")
        wait_until(145, process)
        capture("02-live-desktop")
        send_key("meta_l-s")
        wait_until(157, process)
        capture("03-launcher")
        send_word("settings")
        send_key("ret")
        wait_until(207, process)
        capture("04-settings")
        send_key("meta_l-s")
        wait_until(216, process)
        send_word("notes")
        send_key("ret")
        wait_until(253, process)
        capture("05-notes")
        send_key("meta_l-l")
        wait_until(283, process)
        capture("06-lock")
        send_key("left")
        wait_until(306, process)
        capture("07-wake")
        record("completed", note="Screenshots require human visual review.")
    finally:
        (OUT / "events.json").write_text(json.dumps(RECORDS, indent=2), encoding="utf-8")
        try:
            hmp_command("quit")
        except Exception:
            pass
        conn.close()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
        MONITOR.unlink(missing_ok=True)
