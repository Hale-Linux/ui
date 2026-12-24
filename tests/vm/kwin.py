#!/usr/bin/env python3
"""The approval screen above a real desktop: the image tree boots as it is, KWin runs in a session of logind
and hale-ui-demo is a window in it. Shows that KWin gives the display away and takes it back.

    kwin.py --tree TREE --installed build/root --examples build/cargo/release/examples --demo build/hale-ui-demo
"""

import sys
import time
from pathlib import Path

from PIL import Image, ImageChops

from approve import CHORD, HALED, arguments, boot, person, request
from initramfs import Pack
from machine import GPUS

TARGET = """[Unit]
Requires=basic.target
After=basic.target
Wants=systemd-logind.service shell.service desktop.service fake-haled.service hale-approve.service
AllowIsolate=yes
"""
DESKTOP = """[Unit]
After=systemd-logind.service dbus-broker.service systemd-user-sessions.service
Wants=dbus-broker.service systemd-user-sessions.service
[Service]
User=deniz
PAMName=login
WorkingDirectory=~
TTYPath=/dev/tty1
StandardInput=tty
StandardOutput=journal
StandardError=journal
TTYReset=yes
TTYVHangup=yes
Environment=XDG_SEAT=seat0 XDG_VTNR=1 XDG_SESSION_TYPE=wayland XDG_SESSION_CLASS=user XDG_CURRENT_DESKTOP=KDE QT_LOGGING_RULES=kwin*.warning=true
ExecStart=/usr/bin/kwin_wayland --drm --no-lockscreen "/usr/bin/hale-ui-demo window --page 1 --lang tr"
"""


# What a desktop needs little of and what takes long without KVM.
NOT_NOW = """systemd-oomd uresourced systemd-resolved systemd-timesyncd plymouth-start plymouth-read-write selinux-autorelabel-mark
    systemd-vconsole-setup audit-rules auditd""".split()


def colours(path):
    return len(Image.open(path).convert("RGB").getcolors(1 << 24))


def shown(t):
    """KWin has the display and draws the window; the console has far fewer colours."""
    return colours(t.vm.shot(t.out / "work" / t.name / "now.png", settle=1, seconds=10)) > 300


def below(path):
    """The picture without the title of the window. KWin writes there for moments that the window does not
    answer, when the machine is slow."""
    picture = Image.open(path).convert("RGB")
    return picture.crop((0, picture.height // 6, *picture.size))


def back(t, before, seconds=240):
    """Waits for the picture `before` and counts how often the monitor was dark on the way to it. KWin
    builds everything anew when it gets the display back, which takes long without KVM."""
    now, dark, start = t.out / "work" / t.name / "now.png", 0, time.time()
    before = below(before).tobytes()
    while time.time() - start < seconds:
        t.vm.shot(now)
        if below(now).tobytes() == before:
            return True, dark, time.time() - start
        dark += colours(now) < 20
        time.sleep(0.1)
    return False, dark, seconds


def play(t):
    vm = t.vm
    kwin = lambda: vm.run("pidof kwin_wayland", check=False)
    first = kwin()
    t.check("KWin shows a window", t.until("KWin draws", lambda: shown(t), 400))
    before = t.shot("0-desktop", settle=2)
    print(vm.run("loginctl list-sessions --no-legend --no-pager; loginctl show-session $(loginctl list-sessions --no-legend | head -n 1 | tr -s ' ' | cut -d ' ' -f 1) -p Type -p Active -p VTNr -p Seat", check=False))

    t.offer(request("one", "hold", "Birinci istek"))
    vm.press(*CHORD)
    t.check("the chord opens the screen above KWin", t.opened(60))
    t.shot("1-request")
    print(vm.run("loginctl list-sessions --no-legend --no-pager", check=False))
    vm.down("ret")
    time.sleep(4)
    vm.up("ret")
    same, dark, seconds = back(t, before)
    t.shot("2-desktop")
    heard = t.heard()
    t.check("holding approves", [h["op"] for h in heard] == ["approve"], str(heard))
    t.check("the desktop is back as it was", same, f"after {seconds:.1f} s")
    t.check("and the monitor was never dark", dark == 0, f"{dark} dark pictures")

    vm.press("tab")
    vm.press("ctrl", "a")
    vm.write("hale")
    after = t.shot("3-typed", settle=8, unlike=before, seconds=120)
    typed = ImageChops.difference(below(before), below(after)).getbbox()
    t.check("and its windows can be typed in", typed is not None, str(typed))

    t.offer(request("two", "hold", "İkinci istek"))
    for way in ("kill -9", "kill -STOP"):
        vm.press(*CHORD)
        t.opened(60)
        vm.run(f"{way} {t.screen()}")
        t.closed(60)
        t.check(f"it also comes back after {way}", t.terminal() == "tty1")
        same, dark, seconds = back(t, after)
        t.check("with everything in its place", same, f"after {seconds:.1f} s, {dark} dark pictures")
    t.shot("4-after-crashes")
    for _ in range(3):
        vm.press(*CHORD)
        t.opened(60)
        vm.press("esc")
        t.closed(60)
        t.offer(request("again", "hold", "Yeniden"))
    same, dark, seconds = back(t, after)
    t.check("and after three rounds without a pause", same, f"after {seconds:.1f} s")
    t.shot("5-after-rounds")
    t.check("KWin runs on", kwin() == first and first != "", first)
    log = vm.run("journalctl -b -u hale-approve -o cat --no-pager")
    print("\n".join(f"        {l}" for l in log.splitlines()))


def main():
    parser = arguments(__doc__, "tests/out/kwin")
    parser.add_argument("--examples", required=True)
    args = parser.parse_args()
    bad = 0
    for gpu in args.gpus:
        pack = Pack(args.tree)
        pack.base(udev=False)
        pack.whole()
        pack.folder(args.installed, "extra")
        pack.outside(args.demo, "extra/usr/bin/hale-ui-demo")
        pack.outside(Path(args.examples) / "fake-haled", "extra/usr/bin/fake-haled")
        person(pack, args.tree, "extra/")
        here = "extra/etc/systemd/system"
        pack.text(f"{here}/test.target", TARGET)
        pack.text(f"{here}/desktop.service", DESKTOP)
        pack.text(f"{here}/fake-haled.service", HALED)
        pack.text(f"{here}/user@.service.d/slow.conf", "[Service]\nTimeoutStartSec=infinity\n")
        pack.text("extra/var/home/deniz/.keep", "")
        pack.module(*GPUS[gpu][2])
        bad += boot(args, gpu, pack, play, ready=lambda t: t.vm.run("pidof hale-ui-demo", check=False) != "", patience=900,
                    append="selinux=0 systemd.unit=test.target systemd.condition_needs_update=0 systemd.firstboot=no " + " ".join(f"systemd.mask={u}.service" for u in NOT_NOW),
                    memory=3072, cpus=4, extra=pack.share())
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
