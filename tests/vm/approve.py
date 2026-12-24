#!/usr/bin/env python3
"""Runs the approval screen as it is installed: with its unit, a real kernel, systemd, logind and PAM.

    make build install DESTDIR=build/root && cargo build --release -p hale-approve --examples
    approve.py --tree TREE --installed build/root --examples build/cargo/release/examples --demo build/hale-ui-demo

hale-ui-demo plays the desktop on the first terminal, fake-haled the system service.
"""

import argparse
import json
import subprocess
import sys
import time
from pathlib import Path

from initramfs import Pack
from machine import GPUS, Machine

CHORD = ("ctrl", "alt", "shift", "esc")
PASSWORD = "gizli123"
DESKTOP = """[Unit]
After=systemd-logind.service
[Service]
ExecStart=/usr/bin/hale-ui-demo kms --terminal 1 --lang tr --page 1
Restart=on-failure
"""
HALED = """[Service]
ExecStart=/usr/bin/fake-haled /run/hale/approve.sock /run/commands
StandardOutput=file:/run/heard
RuntimeDirectory=hale
"""


def request(name, needs, title, minutes=5):
    now = int(time.time() * 1000)
    return {
        "id": name, "hash": f"hash of {name}", "created": now, "expires": now + minutes * 60_000, "uid": 1000,
        "title": {"tr": title, "en": title}, "needs": needs, "asked": {"who": "Memo", "quote": "deneme"},
        "rows": [{"label": {"tr": "Ne değişecek", "en": "What changes"}, "text": {"tr": "Yalnızca bir deneme.", "en": "Just a test."}}],
        "undo": {"possible": True, "text": {"tr": "Evet.", "en": "Yes."}},
    }


class Test:
    def __init__(self, vm, out, name):
        self.vm, self.out, self.name = vm, out, name
        self.bad = 0

    def check(self, what, good, more=""):
        print(f"{'ok      ' if good else 'FAILED  '}{self.name}: {what}{f' ({more})' if more else ''}", flush=True)
        self.bad += not good

    def shot(self, name, settle=0.4):
        return self.vm.shot(self.out / f"{self.name}-{name}.png", settle=settle)

    def terminal(self):
        return self.vm.run("cat /sys/class/tty/tty0/active")

    def until(self, what, test, seconds=30):
        end = time.time() + seconds
        while time.time() < end:
            if test():
                return True
            time.sleep(0.3)
        self.check(what, False, f"not within {seconds} s")
        return False

    def opened(self, seconds=30):
        """The screen is there and has drawn itself."""
        if not self.until("the screen opens", lambda: self.terminal() != "tty1", seconds):
            return False
        time.sleep(1.5)
        return True

    def closed(self, seconds=30):
        return self.until("the desktop comes back", lambda: self.terminal() == "tty1" and not self.screen(), seconds)

    def screen(self):
        return self.vm.run("pidof hale-approve-screen", check=False)

    def keeper(self):
        return self.vm.run("systemctl show -P MainPID hale-approve")

    def offer(self, *items):
        self.vm.run(f"echo 'pending {json.dumps(items)}' > /run/commands")

    def heard(self):
        """What the screen said since the last call, without its greetings."""
        lines = [l.split(" ", 1)[1] for l in self.vm.run("cat /run/heard; : > /run/heard").splitlines() if " {" in l]
        return [o for o in map(json.loads, lines) if o["op"] != "subscribe"]

    def memory(self):
        """Resident memory of the waiting program in KiB: all of it, and what is not shared with anybody."""
        text = self.vm.run(f"cat /proc/{self.keeper()}/smaps_rollup")
        value = {l.split(":")[0]: int(l.split()[1]) for l in text.splitlines()[1:]}
        return value["Rss"], value["Private_Clean"] + value["Private_Dirty"]


def play(t):
    vm = t.vm
    t.until("the desktop is there", lambda: "display: " in vm.run("journalctl -b -u desktop", check=False), 90)
    t.until("the service runs", lambda: vm.run("systemctl is-active hale-approve", check=False) == "active")
    time.sleep(3)
    before = t.shot("0-desktop").read_bytes()
    t.check("nobody opened it", t.terminal() == "tty1" and not t.screen())
    all_, own = t.memory()
    t.check("it rests in less than 6 MB", all_ < 6144, f"{all_} KiB resident, {own} KiB of its own")

    vm.press(*CHORD)
    t.opened()
    t.shot("1-nothing")
    t.closed()
    t.check("the chord opens it, and with nothing to do it leaves", t.heard() == [])
    t.check("the desktop looks as before", t.shot("2-desktop").read_bytes() == before)

    t.offer(request("one", "hold", "Birinci istek"), request("two", "hold", "İkinci istek"))
    vm.run("echo show > /run/commands")
    t.opened()
    t.shot("3-request")
    vm.down("ret")
    time.sleep(1.2)
    t.shot("4-held", settle=0)
    vm.up("ret")
    time.sleep(1)
    t.check("letting go too early approves nothing", t.heard() == [])
    vm.down("ret")
    time.sleep(3)
    vm.up("ret")
    t.until("an approval", lambda: vm.run("grep -c approve /run/heard", check=False) != "0")
    heard = t.heard()
    t.check("holding approves what was shown", heard == [{"op": "approve", "id": "one", "hash": "hash of one", "with": "hold"}], str(heard))
    time.sleep(3)
    t.shot("5-second")
    vm.press("esc")
    t.closed()
    t.check("Esc refuses", t.heard() == [{"op": "refuse", "id": "two"}])

    t.offer(request("three", "password", "Parola isteyen bir istek"))
    vm.press(*CHORD)
    t.opened()
    vm.write("yanlis")
    t.shot("6-password")
    vm.press("ret")
    time.sleep(5)
    t.shot("7-wrong")
    vm.write(PASSWORD)
    vm.press("ret")
    time.sleep(4)
    t.shot("8-right")
    vm.down("ret")
    time.sleep(3.5)
    vm.up("ret")
    t.closed()
    heard = t.heard()
    t.check("the right password and holding approve", heard == [{"op": "approve", "id": "three", "hash": "hash of three", "with": "password"}], str(heard))

    # A program cannot do any of this.
    t.offer(request("four", "hold", "Kimse dokunmuyor"))
    vm.run("inject 29 56 42 1", 60)
    t.check("a made-up keyboard does not open it", t.terminal() == "tty1" and not t.screen())
    vm.run("echo show > /run/commands")
    t.opened()
    vm.run("inject 28", 60)
    vm.run("inject 1", 60)
    t.check("nor does it approve or refuse", t.heard() == [] and t.terminal() != "tty1")

    # Whatever happens to it, the desktop comes back.
    vm.run(f"kill -9 {t.screen()}")
    t.closed()
    t.shot("9-desktop")
    vm.press("tab")
    t.check("after a crash", t.terminal() == "tty1")
    vm.press(*CHORD)
    t.check("and it opens again", t.opened())
    vm.run(f"kill -STOP {t.screen()}")
    t.closed(40)
    t.check("when it hangs", t.terminal() == "tty1")
    vm.press(*CHORD)
    t.opened()
    old = t.keeper()
    vm.run(f"kill -9 {old} {t.screen()}")
    t.closed()
    t.until("a new start", lambda: t.keeper() not in ("0", old))
    t.check("when both are killed at once", t.terminal() == "tty1")
    time.sleep(1)
    vm.press(*CHORD)
    t.opened()
    vm.run("systemctl stop hale-approve", 40)
    t.check("when the service is stopped", t.terminal() == "tty1" and not t.screen())
    vm.run("systemctl start hale-approve")
    time.sleep(1)

    # A keyboard that comes later counts, too.
    vm.ask("device_add", driver="usb-kbd", id="late", bus="usb.0")
    time.sleep(4)
    vm.press(*CHORD)
    t.check("a keyboard that was plugged in later works", t.opened())
    vm.press("esc")
    t.closed()
    t.check("and refuses", t.heard() == [{"op": "refuse", "id": "four"}])
    vm.ask("device_del", id="late")
    time.sleep(2)

    for _ in range(5):
        vm.press(*CHORD)
        t.opened()
        t.closed()
    all_, own = t.memory()
    t.check("it stays small", all_ < 6144, f"{all_} KiB resident, {own} KiB of its own")
    log = vm.run("journalctl -b -u hale-approve -o cat")
    print("\n".join(f"        {l}" for l in log.splitlines()))
    t.check("nothing panicked", "panicked" not in log)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("gpus", nargs="*", default=["virtio"])
    parser.add_argument("--tree", required=True)
    parser.add_argument("--installed", required=True)
    parser.add_argument("--examples", required=True)
    parser.add_argument("--demo", required=True)
    parser.add_argument("--out", default="tests/out/approve-vm")
    parser.add_argument("--size", default="1920x1080")
    args = parser.parse_args()
    bad = 0
    for gpu in args.gpus:
        pack = Pack(args.tree)
        pack.base()
        pack.systemd()
        pack.folder(args.installed)
        pack.outside(args.demo, "usr/bin/hale-ui-demo")
        for name in ("fake-haled", "inject"):
            pack.outside(Path(args.examples) / name, f"usr/bin/{name}")
        pack.add(*(f"usr/lib64/security/pam_{m}.so" for m in "env faildelay unix deny permit localuser succeed_if faillock".split()),
                 "usr/bin/unix_chkpwd", "etc/pam.d/password-auth", "etc/pam.d/other", "etc/login.defs", "etc/security")
        hashed = subprocess.run(["openssl", "passwd", "-6", "-salt", "hale", PASSWORD], capture_output=True, text=True, check=True).stdout.strip()
        users = (Path(args.tree) / "etc/passwd").read_text()
        pack.text("etc/passwd", users + "deniz:x:1000:1000:Deniz:/home/deniz:/usr/bin/bash\n")
        pack.text("etc/shadow", f"root:*:20000:0:99999:7:::\ndeniz:{hashed}:20000:0:99999:7:::\n", 0)
        pack.text("etc/vconsole.conf", "KEYMAP=us\nXKBLAYOUT=us\n")
        pack.text("etc/locale.conf", "LANG=tr_TR.UTF-8\n")
        units = "usr/lib/systemd/system"
        pack.text(f"{units}/desktop.service", DESKTOP)
        pack.text(f"{units}/fake-haled.service", HALED)
        for unit in ("desktop", "fake-haled", "hale-approve"):
            pack.link(f"{units}/multi-user.target.wants/{unit}.service", f"../{unit}.service")
        pack.module("uinput", "usbhid", *GPUS[gpu][2])
        out = Path(args.out)
        work = out / "work" / gpu
        work.mkdir(parents=True, exist_ok=True)
        initrd = pack.write(work / "initramfs.cpio")
        size = tuple(int(v) for v in args.size.split("x"))
        started = time.time()
        with Machine(pack.vmlinuz, initrd, work, gpu=gpu, size=size, append="systemd.show_status=0",
                     extra=("-device", "qemu-xhci,id=usb")) as vm:
            vm.shell_ready(300)
            print(f"{gpu}: up after {time.time() - started:.0f} s, {initrd.stat().st_size >> 20} MiB")
            t = Test(vm, out, gpu)
            try:
                play(t)
            finally:
                (work / "journal.log").write_text(vm.run("journalctl -b --no-pager", 60, check=False))
            bad += t.bad
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
