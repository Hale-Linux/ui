#!/usr/bin/env python3
"""Tries what happens to a display in daily life: two monitors, page flips, monitors that come and go, saving
power, other terminals, a program that is stopped or killed.

    monitors.py --tree TREE --program build/hale-ui-demo --grab build/cargo/release/examples/grab

The first monitor is QEMU's, driven by copying. The second is the kernel's own test driver, vkms, driven by
flipping between two buffers. Both show the same, so their pictures have to be the same. Needs Pillow.
"""

import argparse
import sys
import time
from pathlib import Path

from PIL import Image, ImageChops

from initramfs import Pack
from machine import Machine

HERE = "/sys/kernel/config/vkms/late"


class Test:
    def __init__(self, vm, out):
        self.vm, self.out, self.bad = vm, out, 0

    def check(self, what, good, more=""):
        print(f"{'ok      ' if good else 'FAILED  '}{what}{f' ({more})' if more else ''}", flush=True)
        self.bad += not good

    def start(self, options):
        """Starts the demo as a program of its own; what it says goes to /run/demo."""
        self.vm.run(f"(setsid hale-ui-demo kms --lang tr {options} >/run/demo 2>&1; echo ended with $? >>/run/demo) &")

    def says(self, text, seconds=30, count=1):
        end = time.time() + seconds
        while time.time() < end:
            if self.vm.run("cat /run/demo", check=False).count(text) >= count:
                return True
            time.sleep(0.3)
        print(self.vm.run("cat /run/demo", check=False))
        return False

    def terminal(self):
        return self.vm.run("cat /sys/class/tty/tty0/active")

    def same(self, name, driver="vkms"):
        """Compares what the two monitors show."""
        first = self.vm.shot(self.out / f"{name}-virtio.png", settle=0.4)
        self.vm.run("rm -f /tmp/*.png; grab /tmp")
        second = self.vm.fetch(f"/tmp/{driver}-0.png", self.out / f"{name}-{driver}.png")
        a, b = Image.open(first).convert("RGB"), Image.open(second).convert("RGB")
        if a.size != b.size:
            return self.check(name, False, f"{a.size} and {b.size}")
        different = ImageChops.difference(a, b).getbbox()
        shades = len(a.getcolors(1 << 24))
        self.check(f"{name}: both monitors show the same", different is None and shades > 20, f"{shades} colours, different: {different}")

    def ended(self, what):
        good = self.says("ended with", 20)
        self.check(what, good and self.terminal() == "tty1", self.vm.run("tail -n 1 /run/demo"))
        if not good:
            self.vm.run("kill -9 $(pidof hale-ui-demo); chvt 1", check=False)


def play(t):
    vm = t.vm
    t.start("--terminal new --layout tr --page 1 --no-pointer")
    t.check("both monitors light up", t.says("display: ", count=2), vm.run("grep display /run/demo").replace("\n", "; "))
    time.sleep(1)
    t.same("1-form")
    vm.press("tab")
    vm.write("hale")
    for _ in range(3):
        vm.press("backspace")
    t.same("2-typed")
    vm.press("f2")
    for _ in range(4):
        vm.press("down")
    t.same("3-lists")
    vm.press("f2")  # this page moves all the time, …
    time.sleep(2)
    vm.press("f3")
    vm.press("f2")  # … and so does this one …
    time.sleep(2)
    vm.press("f2")  # … but not this one
    time.sleep(1)
    t.same("4-after-motion")

    # A second card appears, its monitor goes and comes back, the card disappears.
    vm.run("mount -t configfs none /sys/kernel/config", check=False)
    vm.run(f"mkdir {HERE} {HERE}/planes/p {HERE}/crtcs/c {HERE}/encoders/e {HERE}/connectors/m")
    vm.run(f"ln -s {HERE}/crtcs/c {HERE}/planes/p/possible_crtcs/c; ln -s {HERE}/crtcs/c {HERE}/encoders/e/possible_crtcs/c; "
           f"ln -s {HERE}/encoders/e {HERE}/connectors/m/possible_encoders/e; echo 1 > {HERE}/planes/p/type")
    lit = lambda: vm.run("grep -c display: /run/demo")
    vm.run(f"echo 1 > {HERE}/enabled")
    t.check("a monitor that is plugged in lights up", t.says("display: ", 20, 5), lit())
    t.same("5-three")
    vm.run(f"echo 2 > {HERE}/connectors/m/status")
    t.check("one that is unplugged is left out", t.says("display: ", 20, 7), lit())
    t.same("6-unplugged")
    vm.run(f"echo 1 > {HERE}/connectors/m/status")
    t.check("and comes back", t.says("display: ", 20, 10), lit())
    vm.run(f"echo 0 > {HERE}/enabled")
    t.check("a card that goes away is survived", t.says("display: ", 20, 12), lit())
    t.same("7-card-gone")
    vm.press("esc")
    t.ended("Esc ends it")

    # Saving power.
    t.start("--terminal new --layout tr --page 1 --no-pointer --sleep 3")
    t.says("display: ", count=2)
    power = lambda: vm.run("cat /sys/class/drm/card*-Virtual-*/dpms").split()
    time.sleep(6)
    t.check("the monitors sleep", set(power()) == {"Off"}, str(power()))
    vm.press("a")
    time.sleep(1)
    t.check("a key wakes them", set(power()) == {"On"}, str(power()))
    t.same("8-woken")
    vm.press("shift")  # it may sleep again by now, and then the first key only wakes it
    vm.press("esc")
    t.ended("and Esc ends it")

    # Other terminals.
    t.start("--terminal new --layout tr --page 1 --no-pointer")
    t.says("display: ", count=2)
    own = t.terminal()
    vm.press("ctrl", "alt", "f1")
    time.sleep(1)
    t.check("Ctrl+Alt+F1 leaves it", t.terminal() == "tty1", own)
    vm.write("x")
    vm.press("ctrl", "alt", f"f{own.removeprefix('tty')}")
    time.sleep(2)
    t.check("and it can be reached again", t.terminal() == own)
    t.same("9-back")
    vm.run("kill -TERM $(pidof hale-ui-demo)")
    t.ended("when it is stopped the old terminal is back")

    # Without any terminal, as before the login or in an initramfs.
    t.start("--terminal none --layout tr --page 2 --no-pointer")
    t.check("it works without a terminal", t.says("display: ", count=2))
    vm.press("down")
    t.same("10-without")
    vm.press("esc")
    t.ended("and ends")

    # The picture stays for the next program.
    t.start("--terminal new --layout tr --page 1 --no-pointer --stay 5")
    t.says("display: ", count=2)
    time.sleep(2)
    before = vm.shot(t.out / "11-before.png", settle=0.4).read_bytes()
    own = t.terminal()
    vm.press("esc")
    time.sleep(1.5)
    after = vm.shot(t.out / "11-stays.png").read_bytes()
    t.check("the last picture stays", before == after and t.terminal() == own)
    t.ended("until its program ends")
    t.start("--terminal new --layout tr --page 1 --no-pointer --stay 8")
    t.says("display: ", count=2)
    vm.press("esc")
    time.sleep(1)
    vm.run("chvt 1", 5)
    t.check("another program can switch away from it", t.terminal() == "tty1")
    t.ended("and nothing is left of it")

    # Again and again.
    for _ in range(10):
        t.start("--terminal new --layout tr --page 1 --no-pointer")
        if not (t.says("display: ", count=2) and (vm.press("esc") or t.says("ended with 0", 20))):
            break
    t.check("ten times in a row", t.terminal() == "tty1")
    t.check("the machine is well", "Oops" not in vm.serial() and "WARNING" not in vm.serial() and "BUG" not in vm.serial())


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tree", required=True)
    parser.add_argument("--program", required=True)
    parser.add_argument("--grab", required=True)
    parser.add_argument("--out", default="tests/out/monitors")
    args = parser.parse_args()
    pack = Pack(args.tree)
    pack.base()
    pack.outside(args.program, "usr/bin/hale-ui-demo")
    pack.outside(args.grab, "usr/bin/grab")
    pack.module("virtio_gpu", "vkms")
    out = Path(args.out)
    work = out / "work"
    work.mkdir(parents=True, exist_ok=True)
    initrd = pack.write(work / "initramfs.cpio", "sleep 100000")
    with Machine(pack.vmlinuz, initrd, work, size=(1024, 768)) as vm:
        vm.wait_for("vm: ready", 180)
        vm.shell_ready()
        t = Test(vm, out)
        play(t)
    sys.exit(1 if t.bad else 0)


if __name__ == "__main__":
    main()
