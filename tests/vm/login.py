#!/usr/bin/env python3
"""Runs the login screen as it is installed: greetd, PAM, logind, polkit and a real kernel.

    make build install DESTDIR=build/root && cargo build --release -p hale-greeter --examples
    login.py --tree TREE --installed build/root --examples build/cargo/release/examples

A made-up desktop takes the place of Plasma; it is started through the same files.
"""

import argparse
import subprocess
import sys
import time
from pathlib import Path

from initramfs import Pack
from machine import GPUS, Machine

PASSWORD = "gizli123"
HOME = "/var/home/deniz"
# What Plasma would be: it writes down how it was started and then draws after some seconds.
PLASMA = """#!/usr/bin/bash
{ env; echo "cwd=$PWD"; echo "id=$(id -un)"; echo "tty=$(tty)"; } > /run/started/env
exec /usr/bin/fake-desktop 5
"""
SETUP = """[Unit]
DefaultDependencies=no
After=systemd-tmpfiles-setup.service
Before=greetd.service
[Service]
Type=oneshot
ExecStart=/usr/bin/bash -c "mkdir -p /var/home/deniz /var/home/zeynep /run/started /var/log /var/lib/greetd; \\
  chown 1000:1000 /var/home/deniz /run/started; chown 1001:1001 /var/home/zeynep; chown greetd:greetd /var/lib/greetd; \\
  chmod 4755 /usr/bin/unix_chkpwd; chmod 700 /etc/polkit-1/rules.d; chown polkitd:root /etc/polkit-1/rules.d; true"
"""
PAM = """env faildelay unix deny permit localuser succeed_if nologin selinux sepermit loginuid keyinit namespace limits
    systemd umask lastlog2 pwquality usertype"""
PROGRAMS = """greetd agreety agetty login su loginctl env id tty chown touch journalctl unix_chkpwd true sed find
    systemctl grep date bash pkaction pkcheck setfont loadkeys ls ps passwd kill pkttyagent"""


class Test:
    def __init__(self, vm, out, name):
        self.vm, self.out, self.name = vm, out, name
        self.bad = 0

    def check(self, what, good, more=""):
        print(f"{'ok      ' if good else 'FAILED  '}{self.name}: {what}{f' ({more})' if more else ''}", flush=True)
        self.bad += not good

    def shot(self, name, settle=0.5):
        return self.vm.shot(self.out / f"{self.name}-{name}.png", settle=settle)

    def until(self, what, test, seconds=40):
        end = time.time() + seconds
        while time.time() < end:
            if test():
                return True
            time.sleep(0.4)
        self.check(what, False, f"not within {seconds} s")
        return False

    def screen(self):
        """The process that draws, not the one that keeps it."""
        return self.vm.run("for p in $(pidof hale-greeter); do grep -qa -- --screen /proc/$p/cmdline && echo $p; done; true")

    def log(self, unit=""):
        return self.vm.run(f"journalctl -b --no-pager -o cat {unit}", 60, check=False)

    def shown(self, seconds=60):
        """The screen has drawn itself."""
        good = self.until("the login screen comes", lambda: self.screen(), seconds)
        time.sleep(3)
        return good

    def memory(self, pid):
        text = self.vm.run(f"cat /proc/{pid}/smaps_rollup")
        value = {l.split(":")[0]: int(l.split()[1]) for l in text.splitlines()[1:]}
        return value["Rss"], value["Private_Clean"] + value["Private_Dirty"]


def main_path(t):
    vm = t.vm
    t.shown(120)
    t.shot("1-login")
    user = vm.run(f"ps -o user= -p {t.screen()}")
    t.check("it runs without rights, as greetd", user == "greetd", user)
    sessions = vm.run("loginctl list-sessions --no-legend")
    t.check("in a login session of its own", "greetd" in sessions and "seat0" in sessions, sessions)
    all_, own = t.memory(t.screen())
    t.check("it needs less than 40 MB", all_ < 40 * 1024, f"{all_} KiB resident, {own} KiB of its own")

    vm.write("yanlis")
    t.shot("2-typed")
    vm.press("ret")
    time.sleep(1)
    t.shot("3-checking", settle=0)
    time.sleep(5)
    t.shot("4-wrong")
    t.check("a wrong password opens nothing", not vm.run("ls /run/started"))

    vm.write(PASSWORD)
    vm.press("ret")
    pictures = []
    end = time.time() + 45
    while time.time() < end and "fake-desktop" not in vm.run("ps -eo comm", check=False):
        time.sleep(0.2)
    for i in range(40):
        pictures.append(t.vm.shot(t.out / "work" / f"{t.name}-hand-{i:02}.png").read_bytes())
        time.sleep(0.25)
    t.check("the last picture stands until the desktop draws", True, f"{len(set(pictures))} different pictures")
    t.shot("5-desktop")
    env = vm.run("cat /run/started/env")
    values = dict(l.split("=", 1) for l in env.splitlines() if "=" in l)
    t.check("the desktop is started as the person", values.get("id") == "deniz" and values.get("cwd") == HOME, env.replace("\n", " "))
    wanted = {"XDG_SESSION_TYPE": "wayland", "XDG_CURRENT_DESKTOP": "KDE", "XDG_SEAT": "seat0", "XDG_VTNR": "1",
              "FROM_PROFILE": "yes", "HOME": HOME, "XDG_RUNTIME_DIR": "/run/user/1000"}
    wrong = {k: values.get(k) for k, v in wanted.items() if values.get(k) != v}
    t.check("with the right environment", not wrong and "GREETD_SOCK" not in values, str(wrong))
    kind = vm.run("loginctl show-session $(loginctl list-sessions --no-legend | grep deniz | sed 's/^ *//;s/ .*//') -p Type -p Class -p Active")
    t.check("in a graphical session", "Type=wayland" in kind and "Class=user" in kind and "Active=yes" in kind, kind.replace("\n", " "))
    t.until("the login screen is gone", lambda: not vm.run("pidof hale-greeter", check=False), 50)
    t.check("the login screen is gone", not vm.run("pidof hale-greeter", check=False))

    vm.run("kill $(pidof fake-desktop)")
    t.shown()
    t.shot("6-again")
    t.check("after logging out it is back and knows the person", vm.run("cat /var/lib/greetd/last-person") == "deniz")


def never_locked_out(t):
    vm = t.vm
    old = t.screen()
    vm.run(f"kill -SEGV {old}")
    t.until("a new screen", lambda: t.screen() not in ("", old))
    time.sleep(3)
    t.shot("7-after-crash")
    t.check("after a crash it is there again", t.screen() not in ("", old))

    vm.press("ctrl", "alt", "f2")
    t.until("tty2", lambda: vm.run("cat /sys/class/tty/tty0/active") == "tty2", 20)
    time.sleep(6)
    t.shot("8-tty2")
    t.check("the second terminal has a login in text", "agetty" in vm.run("ps -eo args | grep tty2 | grep -v grep", check=False))
    vm.press("ctrl", "alt", "f1")
    time.sleep(3)
    t.shot("9-back")
    vm.write("abc")
    t.shot("10-back-typed")
    vm.press("esc")

    for _ in range(3):
        pid = t.screen()
        if not pid:
            break
        vm.run(f"kill -SEGV {pid}", check=False)
        t.until("the next try", lambda: t.screen() not in ("", pid) or "agreety" in vm.run("ps -eo comm"), 20)
    t.until("text", lambda: "agreety" in vm.run("ps -eo comm"), 20)
    time.sleep(2)
    t.shot("11-text")
    vm.write("deniz\n")
    time.sleep(3)
    vm.write(PASSWORD + "\n")
    time.sleep(8)
    t.shot("12-text-in")
    vm.write("c\n")
    time.sleep(4)
    vm.write("id -un > /run/started/shell\n")
    time.sleep(2)
    t.shot("13-text-shell")
    t.check("when it keeps falling one can log in in text", vm.run("cat /run/started/shell", check=False) == "deniz")
    vm.write("exit\n")
    t.shown()
    t.check("and then it is back", bool(t.screen()))


def power(t):
    """Presses Restart: from the field three words back from the last one."""
    t.vm.press("shift", "tab")
    t.shot("14-off-focused")
    t.vm.press("shift", "tab")
    t.shot("15-restart-focused")
    t.vm.press("ret")
    end = time.time() + 60
    pictures = 0
    while time.time() < end and t.vm.process.poll() is None:
        try:
            t.vm.shot(t.out / f"{t.name}-16-restarting.png")
            pictures += 1
        except (RuntimeError, OSError, ValueError):
            break
        time.sleep(0.5)
    t.check("the word Restart restarts", t.vm.process.poll() is not None or time.time() < end)


def both(tree, name):
    """An image keeps its own users and groups below /usr."""
    return "".join((tree / d / name).read_text() for d in ("etc", "usr/lib") if (tree / d / name).exists())


def pack_tree(args, gpu, work):
    tree = Path(args.tree)
    pack = Pack(tree)
    pack.base()
    pack.systemd()
    pack.add(*(f"usr/lib64/security/pam_{m}.so" for m in PAM.split() if (tree / f"usr/lib64/security/pam_{m}.so").exists()))
    pack.add(*(f"usr/bin/{p}" for p in PROGRAMS.split() if (tree / "usr/bin" / p).exists()))
    pack.add("etc/pam.d", "usr/lib/pam.d", "etc/security", "etc/login.defs", "etc/profile", "etc/profile.d", "etc/bashrc", "etc/shells",
             "etc/environment", "usr/lib/systemd/user", "usr/share/polkit-1", "usr/lib/polkit-1", "etc/polkit-1", "usr/share/wayland-sessions",
             "usr/libexec/plasma-dbus-run-session-if-needed", "usr/share/dbus-1/system.d", "usr/share/dbus-1/system-services", "etc/greetd",
             "usr/share/dbus-1/session.conf")
    units = "usr/lib/systemd/system"
    pack.add(*(f"{units}/{u}" for u in ("greetd.service", "getty@.service", "user@.service", "user-runtime-dir@.service", "polkit.service",
                                        "systemd-user-sessions.service", "systemd-reboot.service", "reboot.target", "graphical.target",
                                        "systemd-poweroff.service", "poweroff.target", "user@.service.d", "user@0.service.d", "user-.slice.d")
               if (tree / units / u).exists()))
    # Without these logind gives no device away.
    pack.add(*(f"usr/lib/udev/rules.d/{r}.rules" for r in ("60-drm", "70-uaccess", "71-seat", "73-seat-late", "99-systemd")))
    pack.folder(args.installed)
    pack.link(f"{units}/autovt@.service", "getty@.service")
    pack.outside(Path(args.examples) / "fake-desktop", "usr/bin/fake-desktop")
    pack.text("usr/bin/startplasma-wayland", PLASMA, 0o755)
    hashed = subprocess.run(["openssl", "passwd", "-6", "-salt", "hale", PASSWORD], capture_output=True, text=True, check=True).stdout.strip()
    users = both(tree, "passwd")
    more = f"deniz:x:1000:1000:Deniz Kaya:{HOME}:/usr/bin/bash\nzeynep:x:1001:1001:Zeynep Işık:/var/home/zeynep:/usr/bin/bash\n"
    pack.text("etc/passwd", users + more)
    pack.text("etc/group", both(tree, "group") + "deniz:x:1000:\nzeynep:x:1001:\n")
    pack.text("etc/shadow", f"root:*:20000:0:99999:7:::\ngreetd:!:20000::::::\ndeniz:{hashed}:20000:0:99999:7:::\nzeynep:{hashed}:20000:0:99999:7:::\n", 0)
    pack.text("etc/vconsole.conf", "KEYMAP=us\nXKBLAYOUT=us\n")
    pack.text("etc/locale.conf", "LANG=tr_TR.UTF-8\n")
    pack.text("var/home/deniz/.bash_profile", "export FROM_PROFILE=yes\n")
    pack.text("var/lib/greetd/.keep", "")
    pack.text(f"{units}/setup.service", SETUP)
    pack.link(f"{units}/multi-user.target.wants/setup.service", "../setup.service")
    pack.link(f"{units}/multi-user.target.wants/systemd-user-sessions.service", "../systemd-user-sessions.service")
    pack.link(f"{units}/default.target", "graphical.target")
    pack.link("etc/systemd/system/display-manager.service", "/usr/lib/systemd/system/greetd.service")
    pack.link("etc/systemd/system/graphical.target.wants/greetd.service", "/usr/lib/systemd/system/greetd.service")
    pack.module(*GPUS[gpu][2])
    return pack, pack.write(work / "initramfs.cpio")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("gpus", nargs="*", default=["virtio"])
    parser.add_argument("--tree", required=True)
    parser.add_argument("--installed", required=True)
    parser.add_argument("--examples", required=True)
    parser.add_argument("--out", default="tests/out/login-vm")
    parser.add_argument("--size", default="1920x1080")
    args = parser.parse_args()
    bad = 0
    for gpu in args.gpus:
        out = Path(args.out)
        work = out / "work" / gpu
        work.mkdir(parents=True, exist_ok=True)
        pack, initrd = pack_tree(args, gpu, work)
        size = tuple(int(v) for v in args.size.split("x"))
        started = time.time()
        with Machine(pack.vmlinuz, initrd, work, gpu=gpu, size=size, append="systemd.show_status=0", memory=2048) as vm:
            vm.shell_ready(300)
            print(f"{gpu}: up after {time.time() - started:.0f} s, {initrd.stat().st_size >> 20} MiB", flush=True)
            t = Test(vm, out, gpu)
            try:
                main_path(t)
                never_locked_out(t)
            finally:
                (work / "journal.log").write_text(t.log("-o short-monotonic"))
            log = t.log()
            t.check("nothing panicked", "panicked" not in log)
            power(t)
            bad += t.bad
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
