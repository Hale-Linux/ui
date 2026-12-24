#!/usr/bin/env python3
"""Runs the approval screen as it is installed: with its unit, a real kernel, systemd, logind and PAM.

    make build install DESTDIR=build/root && cargo build --release -p hale-approve --examples
    approve.py --tree TREE --installed build/root --examples build/cargo/release/examples --demo build/hale-ui-demo

hale-ui-demo plays the desktop on the first terminal, fake-haled the system service.
"""

import argparse
import json
import re
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image

import attack
import keyboards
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
        "title": {"tr": title, "en": title}, "needs": needs, "asked": {"who": "Memo", "known": True, "quote": "deneme"},
        "rows": [{"label": {"tr": "Ne değişecek", "en": "What changes"}, "text": {"tr": "Yalnızca bir deneme.", "en": "Just a test."}}],
        "undo": {"possible": True, "text": {"tr": "Evet.", "en": "Yes."}},
    }


def vm_lines(text, wanted):
    return [l for l in text.splitlines() if wanted in l]


def speaks(path):
    """Whether this is the approval screen, and something is written beside the big ring or in it."""
    picture = Image.open(path).convert("RGB")
    w, h = picture.size
    red, _, blue = picture.getpixel((w // 100, h // 2))
    if red < blue + 60:
        return False  # not bronze
    parts = ((0.05, 0.15, 0.45, 0.85), (0.57, 0.3, 0.87, 0.75))
    crops = (picture.crop((int(a * w), int(b * h), int(c * w), int(d * h))) for a, b, c, d in parts)
    return any(len(c.getcolors(1 << 24)) > 40 for c in crops)


class Test:
    def __init__(self, vm, out, name):
        self.vm, self.out, self.name = vm, out, name
        self.bad = 0

    def check(self, what, good, more=""):
        print(f"{'ok      ' if good else 'FAILED  '}{self.name}: {what}{f' ({more})' if more else ''}", flush=True)
        self.bad += not good

    def shot(self, name, settle=0.4, unlike=None, seconds=40):
        return self.vm.shot(self.out / f"{self.name}-{name}.png", settle=settle, unlike=unlike, seconds=seconds)

    def terminal(self):
        return self.vm.run("cat /sys/class/tty/tty0/active")

    def until(self, what, test, seconds=60):
        end = time.time() + seconds
        while time.time() < end:
            if test():
                return True
            time.sleep(0.3)
        self.check(what, False, f"not within {seconds} s")
        return False

    def opened(self, seconds=60, to_read=True):
        """The screen is there and, if it stays long enough `to_read`, says something. Until it does, the
        last picture of the desktop stays on the monitor."""
        now = lambda: self.vm.shot(self.out / "work" / self.name / "now.png", settle=0.3, seconds=2)
        return (self.until("the screen opens", lambda: self.terminal() != "tty1", seconds)
                and (not to_read or self.until("the screen says something", lambda: speaks(now()), seconds)))

    def glimpse(self, name, seconds=30):
        """Watches a screen that leaves by itself, and keeps the last picture on which it says something."""
        path, best, end = self.out / f"{self.name}-{name}.png", None, time.time() + seconds
        while time.time() < end and (best is None or self.terminal() != "tty1"):
            if speaks(self.vm.shot(path)):
                best = path.read_bytes()
        if best:
            path.write_bytes(best)
        return best is not None

    def closed(self, seconds=60):
        return self.until("the desktop comes back", lambda: self.terminal() == "tty1" and not self.screen(), seconds)

    def screen(self):
        return self.vm.run("pidof hale-approve-screen", check=False)

    def keeper(self):
        return self.vm.run("systemctl show -P MainPID hale-approve")

    def watches(self, old="0"):
        """Waits until the service, and not the one of before, listens to the keyboards."""
        def listens():
            pid = self.keeper()
            return pid not in ("0", old) and "/dev/input/" in self.vm.run(f"ls -l /proc/{pid}/fd", check=False)
        return self.until("the service listens to the keyboards", listens, 60)

    def offer(self, *items):
        self.vm.run(f"echo 'pending {json.dumps(items)}' > /run/commands")

    def heard(self):
        """What the screen said since the last call, without its greetings."""
        lines = [l.split(" ", 1)[1] for l in self.vm.run("cat /run/heard; : > /run/heard").splitlines() if " {" in l]
        return [o for o in map(json.loads, lines) if o["op"] != "subscribe"]

    def lawful(self):
        """What SELinux had against the programs of Hale."""
        denied = vm_lines(self.vm.run("journalctl -b -k -o cat --no-pager", 60), "avc:  denied")
        ours = [l for l in denied if "hale" in l]
        self.check("SELinux had nothing against it", not ours, "; ".join(ours[:5]))
        if len(denied) > len(ours):
            print(f"        and {len(denied) - len(ours)} times something against others, first: {denied[0]}")

    def memory(self):
        """Resident memory of the waiting program in KiB: all of it, and what is not shared with anybody."""
        text = self.vm.run(f"cat /proc/{self.keeper()}/smaps_rollup")
        value = {l.split(":")[0]: int(l.split()[1]) for l in text.splitlines()[1:]}
        return value["Rss"], value["Private_Clean"] + value["Private_Dirty"]


def play(t, parts):
    """The machine at rest, then these parts, then at rest again."""
    vm = t.vm
    t.check("nobody opened it", t.terminal() == "tty1" and not t.screen())
    t.check("SELinux watches", vm.run("getenforce") == "Enforcing", vm.run(f"tr -d '\\000' </proc/{t.keeper()}/attr/current; echo"))
    all_, own = t.memory()
    t.check("it rests in less than 6 MB", all_ < 6144, f"{all_} KiB resident, {own} KiB of its own")
    for part in parts:
        started = time.time()
        part(t, request)
        print(f"        {part.__name__}: {time.time() - started:.0f} s", flush=True)
    t.offer()  # one that a part has left would keep the screen open until it expires
    for _ in range(5):
        vm.press(*CHORD)
        t.opened(to_read=False)
        t.closed()
    all_, own = t.memory()
    t.check("it stays small", all_ < 6144, f"{all_} KiB resident, {own} KiB of its own")
    log = vm.run("journalctl -b -u hale-approve -o cat")
    print("\n".join(f"        {l}" for l in log.splitlines()))
    t.check("nothing panicked", "panicked" not in log)
    t.lawful()


def answers(t, request):
    """What people do."""
    vm = t.vm
    desktop = t.shot("0-desktop")
    vm.press(*CHORD)
    t.check("the chord opens it, and it says that nothing waits", t.glimpse("1-nothing"))
    t.closed()
    t.check("then it leaves", t.heard() == [])
    t.check("the desktop looks as before", t.shot("2-desktop").read_bytes() == desktop.read_bytes())

    t.offer(request("one", "hold", "Birinci istek"), request("two", "hold", "İkinci istek"))
    vm.run("echo show > /run/commands")
    t.opened()
    t.shot("3-request")
    vm.down("ret")
    time.sleep(1)
    vm.up("ret")
    time.sleep(2)
    t.check("letting go too early approves nothing", t.heard() == [])
    vm.down("ret")
    time.sleep(1)
    t.shot("4-held", settle=0)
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
    typed = t.shot("6-password")
    vm.press("ret")
    wrong = t.shot("7-wrong", settle=1.5, unlike=typed)  # the ring moves for as long as the check takes
    vm.write(PASSWORD)
    typed = t.shot("8-password", unlike=wrong)
    vm.press("ret")
    t.shot("8-right", settle=1.5, unlike=typed)
    vm.down("ret")
    time.sleep(4)
    vm.up("ret")
    t.closed()
    heard = t.heard()
    t.check("the right password and holding approve", heard == [{"op": "approve", "id": "three", "hash": "hash of three", "with": "password"}], str(heard))


def crashes(t, request):
    """Whatever happens to it, the desktop comes back, and terminals can be switched."""
    vm = t.vm
    t.offer(request("four", "hold", "Hepsi ölür"))
    vm.press(*CHORD)
    t.opened()
    vm.run(f"kill -9 {t.screen()}")
    t.closed()
    t.shot("9-desktop")
    vm.press("tab")
    t.check("after a crash", t.terminal() == "tty1")
    attack.free(t, "after a crash")
    vm.press(*CHORD)
    t.check("and it opens again", t.opened())
    vm.run(f"kill -STOP {t.screen()}")
    t.closed(40)
    t.check("when it hangs", t.terminal() == "tty1")
    attack.free(t, "after it hung")
    vm.press(*CHORD)
    t.opened()
    old = t.keeper()
    vm.run(f"kill -9 {old} {t.screen()}")
    t.closed()
    t.watches(old)
    t.check("when both are killed at once", t.terminal() == "tty1")
    attack.free(t, "after both were killed")
    vm.press(*CHORD)
    t.opened()
    old = t.keeper()
    vm.run(f"kill -9 {old}")
    t.closed()
    t.watches(old)
    t.check("when only the service is killed", t.terminal() == "tty1")
    attack.free(t, "after the service was killed")
    vm.press(*CHORD)
    t.opened()
    vm.run("systemctl stop hale-approve", 40)
    t.check("when the service is stopped", t.terminal() == "tty1" and not t.screen())
    attack.free(t, "while the service does not run")
    vm.run("systemctl start hale-approve")
    t.watches()


def locked(t, request):
    """The session is locked: only a number is shown until the password was right."""
    vm = t.vm
    t.offer(request("five", "hold", "Kilit arkasında"))
    vm.run("echo 'lock 1000' > /run/commands")
    vm.press(*CHORD)
    t.opened()
    t.shot("12-locked")
    vm.write(PASSWORD)
    vm.press("ret")
    t.until("the password opens it", lambda: '"reveal"' in vm.run("cat /run/heard"))
    t.shot("13-unlocked", settle=1.5)
    t.check("the password only reveals", t.heard() == [{"op": "reveal", "uid": 1000}])
    vm.press("esc")
    t.closed()
    t.check("then it is a request like any other", t.heard() == [{"op": "refuse", "id": "five"}])


PARTS = (answers, crashes, keyboards.made_up, keyboards.writable, keyboards.late, keyboards.place, locked,
         attack.switching, attack.monitors)


def person(pack, tree, prefix=""):
    """Somebody with a password who may administer the computer."""
    hashed = subprocess.run(["openssl", "passwd", "-6", "-salt", "hale", PASSWORD], capture_output=True, text=True, check=True).stdout.strip()
    old = lambda name: (Path(tree) / "etc" / name).read_text()
    pack.text(prefix + "etc/passwd", old("passwd") + "deniz:x:1000:1000:Deniz:/home/deniz:/usr/bin/bash\n")
    pack.text(prefix + "etc/group", re.sub("(?m)^wheel:.*$", "wheel:x:10:deniz", old("group")) + "deniz:x:1000:\n")
    pack.text(prefix + "etc/shadow", f"root:*:20000:0:99999:7:::\ndeniz:{hashed}:20000:0:99999:7:::\n", 0)
    pack.text(prefix + "etc/vconsole.conf", "KEYMAP=us\nXKBLAYOUT=us\n")
    pack.text(prefix + "etc/locale.conf", "LANG=tr_TR.UTF-8\n")


def prepare(args, gpu, services):
    """An archive with the installed screen, a desktop, a person with a password, and these services."""
    pack = Pack(args.tree)
    pack.base()
    pack.systemd()
    pack.selinux()
    pack.folder(args.installed)
    pack.outside(args.demo, "usr/bin/hale-ui-demo")
    pack.add(*(f"usr/lib64/security/pam_{m}.so" for m in "env faildelay unix deny permit localuser succeed_if faillock".split()),
             "usr/bin/unix_chkpwd", "usr/bin/chmod", "usr/bin/cp", "usr/bin/setfacl", "usr/bin/uniq", "usr/bin/umount",
             "usr/lib/systemd/system/sys-kernel-debug.mount", "etc/pam.d/password-auth", "etc/pam.d/other", "etc/login.defs", "etc/security")
    person(pack, args.tree)
    units = "usr/lib/systemd/system"
    for name, text in {"desktop.service": DESKTOP, **services}.items():
        if text:
            pack.text(f"{units}/{name}", text)
        pack.link(f"{units}/multi-user.target.wants/{name}", f"../{name}")
    pack.link(f"{units}/multi-user.target.wants/hale-approve.service", "../hale-approve.service")
    pack.link(f"{units}/sysinit.target.wants/sys-kernel-debug.mount", "../sys-kernel-debug.mount")
    pack.module("uinput", "uhid", "usbhid", *GPUS[gpu][2])
    return pack


def lit(t):
    return "display: " in t.vm.run("journalctl -b -u desktop", check=False)


def boot(args, gpu, pack, play, ready=lit, patience=300, append="", **more):
    """Starts the machine, plays the test in it, keeps its journal and returns how much went wrong."""
    out = Path(args.out)
    work = out / "work" / gpu
    work.mkdir(parents=True, exist_ok=True)
    initrd = pack.write(work / "initramfs.cpio")
    size = tuple(int(v) for v in args.size.split("x"))
    started = time.time()
    extra = ("-device", "qemu-xhci,id=usb", *more.pop("extra", ()))
    with Machine(pack.vmlinuz, initrd, work, gpu=gpu, size=size, append=f"systemd.show_status=0 {append}", extra=extra, **more) as vm:
        vm.shell_ready(patience)
        print(f"{gpu}: up after {time.time() - started:.0f} s, {initrd.stat().st_size >> 20} MiB", flush=True)
        t = Test(vm, out, gpu)
        try:
            t.until("the desktop is there", lambda: ready(t), patience)
            t.watches()
            time.sleep(1)
            play(t)
        finally:
            (work / "journal.log").write_text(vm.run("journalctl -b --no-pager", 60, check=False))
        return t.bad


def arguments(description, out):
    parser = argparse.ArgumentParser(description=description, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("gpus", nargs="*", default=["virtio"])
    parser.add_argument("--tree", required=True)
    parser.add_argument("--installed", required=True)
    parser.add_argument("--demo", required=True)
    parser.add_argument("--out", default=out)
    parser.add_argument("--size", default="1920x1080")
    return parser


def main():
    parser = arguments(__doc__, "tests/out/approve-vm")
    parser.add_argument("--examples", required=True)
    names = [p.__name__ for p in PARTS]
    parser.add_argument("--only", action="append", choices=names, metavar="PART", help=f"play only this part: {', '.join(names)}")
    args = parser.parse_args()
    parts = [p for p in PARTS if not args.only or p.__name__ in args.only]
    bad = 0
    for gpu in args.gpus:
        pack = prepare(args, gpu, {"fake-haled.service": HALED})
        for name in ("fake-haled", "inject", "rival"):
            pack.outside(Path(args.examples) / name, f"usr/bin/{name}")
        bad += boot(args, gpu, pack, lambda t: play(t, parts))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
