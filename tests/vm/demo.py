#!/usr/bin/env python3
"""Runs hale-ui-demo on a real kernel without a desktop: draws, types, moves the mouse, switches terminals.

    demo.py --tree /path/to/image/root --program build/hale-ui-demo --out tests/out/vm [virtio firmware bochs]
"""

import argparse
import sys
import time
from pathlib import Path

from initramfs import Pack
from machine import GPUS, Machine

TEST = """
echo "terminal $(cat /sys/class/tty/tty0/active)"
hale-ui-demo kms --terminal new --layout tr --lang tr --page 1; echo "ended with $?"
echo "terminal $(cat /sys/class/tty/tty0/active)"
hale-ui-demo kms --terminal new --layout tr --lang tr --page 5 --grab & P=$!
sleep 1; read -r _ </dev/ttyS0 || sleep 20
"""


def check(what, good):
    print(("ok      " if good else "FAILED  ") + what, flush=True)
    check.bad += not good


check.bad = 0


def play(gpu, pack, args):
    out = Path(args.out)
    work = out / "work" / gpu
    work.mkdir(parents=True, exist_ok=True)
    pack.module(*GPUS[gpu][2])
    initrd = pack.write(work / "initramfs.cpio", TEST)
    size = tuple(int(v) for v in args.size.split("x"))
    started = time.time()
    with Machine(pack.vmlinuz, initrd, work, gpu=gpu, size=size) as vm:
        vm.wait_for("vm: ready", 180)
        at = vm.wait_for("display: ", 60)
        vm.wait_for("\n", 10, at)
        print(f"{gpu}: up after {time.time() - started:.0f} s")
        check(f"{gpu}: {vm.serial()[at:].splitlines()[0]}", True)
        time.sleep(1.5)
        vm.shot(out / f"{gpu}-1-form.png", settle=0.4)
        vm.press("tab")
        vm.press("ctrl", "a")
        # These keys are ş ı i ğ ü ö ç on a Turkish keyboard.
        vm.write("Hale ;i'[],.")
        vm.shot(out / f"{gpu}-2-typed.png", settle=0.4)
        vm.press("tab")
        vm.press("caps_lock")
        vm.write("abc")
        vm.shot(out / f"{gpu}-3-password.png", settle=0.4)
        vm.press("caps_lock")
        vm.move(-300, 120)
        vm.shot(out / f"{gpu}-4-pointer.png", settle=0.4)
        vm.press("f2")
        vm.press("down")
        vm.shot(out / f"{gpu}-5-lists.png", settle=0.4)
        vm.press("f2")
        time.sleep(1.0)
        vm.shot(out / f"{gpu}-6-work.png")
        vm.press("esc")
        at = vm.wait_for("ended with 0", 20)
        vm.wait_for("terminal tty1", 5, at)
        check(f"{gpu}: Esc ends it and the old terminal is back", True)
        vm.wait_for("display: ", 60, at)
        time.sleep(1.0)
        vm.down("ret")
        time.sleep(1.0)
        vm.shot(out / f"{gpu}-7-held.png")
        time.sleep(2.0)
        vm.up("ret")
        vm.shot(out / f"{gpu}-8-done.png", settle=0.4)
        check(f"{gpu}: no panic, no error", "panicked" not in vm.serial() and "does not work" not in vm.serial())


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("gpus", nargs="*", default=["virtio", "firmware"])
    parser.add_argument("--tree", required=True)
    parser.add_argument("--program", required=True)
    parser.add_argument("--out", default="tests/out/vm")
    parser.add_argument("--size", default="1920x1080")
    args = parser.parse_args()
    for gpu in args.gpus:
        pack = Pack(args.tree)
        pack.base()
        pack.outside(args.program, "usr/bin/hale-ui-demo")
        play(gpu, pack, args)
    sys.exit(1 if check.bad else 0)


if __name__ == "__main__":
    main()
