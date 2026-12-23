"""A virtual machine that is watched and typed at like a real one, through QEMU's control socket."""

import json
import os
import socket
import subprocess
import time
from pathlib import Path

GPUS = {
    # The virtual GPU of most hypervisors, with a real driver.
    "virtio": (["-vga", "none", "-device", "virtio-gpu-pci,xres={w},yres={h}"], "", ["virtio_gpu"]),
    # Only the picture the firmware left behind: simpledrm, as before any driver is loaded.
    "firmware": (["-vga", "std"], "vga={vbe}", []),
    # QEMU's plain card with its driver.
    "bochs": (["-vga", "none", "-device", "bochs-display,xres={w},yres={h}"], "", ["bochs"]),
}
VBE = {(1024, 768): 0x344, (1280, 1024): 0x345, (1920, 1080): 0x392}

US = {
    **{c: c for c in "abcdefghijklmnopqrstuvwxyz0123456789"},
    " ": "spc", "-": "minus", "=": "equal", ",": "comma", ".": "dot", "/": "slash", ";": "semicolon", "'": "apostrophe",
    "[": "bracket_left", "]": "bracket_right", "\\": "backslash", "\n": "ret", "\t": "tab",
}


class Machine:
    def __init__(self, kernel, initrd, work, gpu="virtio", size=(1920, 1080), append="", memory=1024, extra=()):
        self.work = Path(work)
        self.work.mkdir(parents=True, exist_ok=True)
        self.log = self.work / "serial.log"
        self.log.write_text("")
        control = self.work / "qmp.sock"
        control.unlink(missing_ok=True)
        options, line, _ = GPUS[gpu]
        fill = {"w": size[0], "h": size[1], "vbe": VBE.get(size, 0)}
        command = [
            "qemu-system-x86_64", "-machine", "q35", "-accel", "tcg,thread=multi", "-cpu", "max", "-smp", "2",
            "-m", str(memory), "-display", "none", "-no-reboot", "-nic", "none",
            "-serial", f"file:{self.log}", "-qmp", f"unix:{control},server=on,wait=off",
            "-kernel", str(kernel), "-initrd", str(initrd),
            "-append", f"console=tty0 console=ttyS0 panic=1 quiet loglevel=4 {line.format(**fill)} {append}",
            *(o.format(**fill) for o in options), *extra,
        ]
        self.process = subprocess.Popen(command, stdout=open(self.work / "qemu.log", "w"), stderr=subprocess.STDOUT)
        for _ in range(100):
            if control.exists():
                break
            time.sleep(0.05)
        self.socket = socket.socket(socket.AF_UNIX)
        self.socket.connect(str(control))
        self.lines = self.socket.makefile("r")
        self.lines.readline()
        self.ask("qmp_capabilities")

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def ask(self, command, **arguments):
        self.socket.sendall(json.dumps({"execute": command, "arguments": arguments}).encode() + b"\n")
        while True:
            answer = json.loads(self.lines.readline() or '{"error": "qemu is gone"}')
            if "return" in answer:
                return answer["return"]
            if "error" in answer:
                raise RuntimeError(f"{command}: {answer['error']}")

    def serial(self):
        return self.log.read_text(errors="replace")

    def wait_for(self, text, seconds=60, after=0):
        """Waits until `text` shows up in the serial log behind position `after`; returns its end."""
        end = time.time() + seconds
        while time.time() < end:
            at = self.serial().find(text, after)
            if at >= 0:
                return at + len(text)
            if self.process.poll() is not None and self.serial().find(text, after) < 0:
                break
            time.sleep(0.1)
        raise TimeoutError(f"{text!r} did not appear; the log ends with\n{self.serial()[-3000:]}")

    def events(self, *events):
        self.ask("input-send-event", events=list(events))

    @staticmethod
    def _key(name, down):
        return {"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": name}}}

    def down(self, *names):
        for name in names:
            self.events(self._key(name, True))

    def up(self, *names):
        for name in reversed(names):
            self.events(self._key(name, False))

    def press(self, *names, pause=0.08):
        """Presses keys together, like ctrl, alt and delete."""
        self.down(*names)
        time.sleep(pause)
        self.up(*names)
        time.sleep(pause)

    def write(self, text):
        """Types with the keys of an American keyboard; the layout in the machine decides what comes out."""
        for c in text:
            keys = ["shift", US[c.lower()]] if c.isupper() else [US[c]]
            self.press(*keys, pause=0.04)

    def move(self, dx, dy, steps=8):
        for _ in range(steps):
            self.events(*({"type": "rel", "data": {"axis": a, "value": round(v / steps)}} for a, v in (("x", dx), ("y", dy))))
            time.sleep(0.03)

    def click(self):
        for down in (True, False):
            self.events({"type": "btn", "data": {"down": down, "button": "left"}})
            time.sleep(0.1)

    def shot(self, path, settle=0.0):
        """Takes a picture. With `settle`, waits until two pictures so many seconds apart are the same."""
        path = Path(path)
        path.parent.mkdir(parents=True, exist_ok=True)
        before = None
        for _ in range(40):
            self.ask("screendump", filename=str(path), format="png")
            now = path.read_bytes()
            if not settle or now == before:
                return path
            before = now
            time.sleep(settle)
        return path

    def close(self):
        if self.process.poll() is None:
            try:
                self.ask("quit")
                self.process.wait(10)
            except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired):
                os.kill(self.process.pid, 9)
        self.socket.close()
