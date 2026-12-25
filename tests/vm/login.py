#!/usr/bin/env python3
"""Runs the login screen as it is installed: greetd, PAM, logind, polkit, SELinux and a real kernel.

    make build install DESTDIR=build/root && cargo build --release -p hale-greeter --examples
    login.py --tree TREE --installed build/root --examples build/cargo/release/examples

A made-up desktop takes the place of Plasma; it is started through the same files. So does a made-up spare login
screen: what matters here is when it comes and that nothing stands in its way.
"""

import argparse
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image

from initramfs import Pack
from machine import GPUS, Machine

# Typed on a Turkish keyboard, whose i is where the American one has the apostrophe.
PASSWORD = "gizli123"
TYPED = PASSWORD.replace("i", "'")
# As hale-firstboot writes it for Turkish Q.
CONSOLE = "KEYMAP=tr\nFONT=eurlatgr\nXKBLAYOUT=tr\nXKBMODEL=pc105\n"
ORANGE = (0xD3, 0xA8, 0x69)
HOME = "/var/home/deniz"
# What Plasma would be: it writes down how it was started and then draws after some seconds.
PLASMA = """#!/usr/bin/bash
{ env; echo "cwd=$PWD"; echo "id=$(id -un)"; echo "tty=$(tty)"; } > /run/started/env
exec /usr/bin/fake-desktop 5
"""
# The spare login screen writes on the first terminal: that is only seen when nobody holds the display any more.
SPARE = """[Unit]
Description=The spare login screen
After=systemd-user-sessions.service getty@tty1.service systemd-logind.service
Conflicts=getty@tty1.service
StartLimitIntervalSec=30
StartLimitBurst=2
[Service]
ExecStart=/usr/bin/bash -c "chvt 1; printf '\\\\033[2J\\\\033[HThe spare login screen\\\\n' > /dev/tty1; exec sleep infinity"
Restart=always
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
PROGRAMS = """greetd chvt mv cp sleep agetty login su loginctl env id tty chown touch journalctl unix_chkpwd true sed find
    systemctl grep basename head date bash pkaction pkcheck setfont loadkeys ls ps passwd kill pkttyagent
    pkla-check-authorization pkla-admin-identities"""


class Test:
    def __init__(self, vm, out, name):
        self.vm, self.out, self.name = vm, out, name
        self.bad = self.pictures = 0

    def check(self, what, good, more=""):
        print(f"{'ok      ' if good else 'FAILED  '}{self.name}: {what}{f' ({more})' if more else ''}", flush=True)
        self.bad += not good

    def shot(self, name, settle=0.5):
        return self.vm.shot(self.out / f"{self.name}-{name}.png", settle=settle)

    def warns(self, name):
        """Whether the sign of Caps Lock is there: nothing else on this screen is orange."""
        picture = Image.open(self.shot(name)).convert("RGB")
        return sum(n for n, c in picture.getcolors(1 << 24) if max(abs(a - b) for a, b in zip(c, ORANGE)) < 12) > 60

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

    def shown(self, seconds=300):
        """The login screen has a picture, once more than the last time."""
        count = lambda: self.log("-t hale-greeter").count("the login screen is shown")
        good = self.until("the login screen comes", lambda: count() > self.pictures, seconds)
        self.pictures = count()
        self.quiet()
        return good

    def quiet(self):
        """Nothing moves any more."""
        self.vm.shot(self.out / "work" / "quiet.png", settle=1.5)

    def state(self, unit):
        return self.vm.run(f"systemctl is-active {unit}; true")

    def told(self, *words):
        """Which of these words can be read in the journal, or where the argument or environment of a program has one."""
        found = [w for w in words if w in self.log()]
        # Searched over there: all of it is too much for the line to the machine. By a file, or grep would find itself.
        self.vm.run(f"printf '%s\\n' {' '.join(words)} >/run/words")
        return found + self.vm.run("grep -alFf /run/words /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null; rm /run/words").split()

    def lawful(self):
        """What SELinux had against the login screen."""
        denied = [l for l in self.vm.run("journalctl -b -k -o cat --no-pager", 60).splitlines() if "avc:  denied" in l]
        ours = sorted({l.partition("denied")[2] for l in denied if any(w in l for w in ("hale", "greet", "xdm_t"))})
        self.check("SELinux had nothing against it", not ours, "; ".join(ours[:8]))
        if len(denied) > len(ours):
            print(f"        {len(denied)} denials in all, the last one: {denied[-1]}")

    def memory(self, pid):
        text = self.vm.run(f"cat /proc/{pid}/smaps_rollup")
        value = {l.split(":")[0]: int(l.split()[1]) for l in text.splitlines()[1:]}
        return value["Rss"], value["Private_Clean"] + value["Private_Dirty"]


def enter(t, text):
    """Writes a password and presses Enter as soon as all of it has arrived."""
    t.vm.write(text)
    t.quiet()
    t.vm.press("ret")


def console(picture):
    """Whether this is the text console, or nothing at all: no picture of ours is mostly black."""
    image = Image.open(picture).convert("RGB")
    return image.histogram()[0] > image.width * image.height / 2


def main_path(t):
    vm = t.vm
    t.shown(600)
    t.shot("1-login")
    user = vm.run(f"ps -o user= -p {t.screen()}")
    t.check("it runs without rights, as greetd", user == "greetd", user)
    t.check("SELinux watches", vm.run("getenforce") == "Enforcing", vm.run(f"tr -d '\\000' </proc/{t.screen()}/attr/current; echo"))
    sessions = vm.run("loginctl list-sessions --no-legend")
    t.check("in a login session of its own", "greetd" in sessions and "seat0" in sessions, sessions)
    all_, own = t.memory(t.screen())
    t.check("it needs less than 40 MB", all_ < 40 * 1024, f"{all_} KiB resident, {own} KiB of its own")

    # Two people, and nobody was here before: the list comes first.
    vm.press("ret")
    t.quiet()
    t.shot("1a-password")
    # With Caps Lock on, a wrong password has a reason, and the screen says so.
    t.check("nothing is said about Caps Lock while it is off", not t.warns("1a-password"))
    vm.press("caps_lock")
    t.quiet()
    t.check("Caps Lock is told", t.warns("1b-caps"))
    vm.write("yanlis")
    t.shot("2-typed")
    vm.press("ret")
    time.sleep(0.6)
    t.shot("3-checking", settle=0)
    t.until("PAM refuses it", lambda: "pam_unix(greetd:auth): authentication failure" in t.log(), 60)
    time.sleep(4)
    t.quiet()
    t.shot("4-wrong")
    t.check("a wrong password opens nothing", not vm.run("ls /run/started"))
    t.check("and Caps Lock is still told beside it", t.warns("4-wrong"))
    vm.press("caps_lock")
    t.quiet()
    t.check("until it is off", not t.warns("4b-caps-off"))
    # Another program switches the lamp, the way display servers do. Not through /sys/class/leds: there the kernel
    # tells nobody before the next key.
    board = vm.run("basename $(ls -d /sys/class/leds/*::capslock/device/event* | head -1)")
    for lit in (1, 0):
        event = "\\0" * 16 + f"\\x11\\0\\x1\\0\\x{lit}\\0\\0\\0" + "\\0" * 24
        vm.run(f"printf '{event}' >/dev/input/{board}")
        t.quiet()
        t.check(f"the screen follows the lamp: {lit}", t.warns(f"4c-lamp-{lit}") == bool(lit), vm.run("cat /sys/class/leds/*::capslock/brightness"))

    enter(t, TYPED)
    pictures = []
    drawn = lambda: "display:" in t.log("-t hale-desktop")
    end = time.time() + 120
    while time.time() < end:
        for _ in range(8):
            pictures.append(console(vm.shot(t.out / "work" / f"{t.name}-hand-{len(pictures):03}.png")))
            time.sleep(0.2)
        if drawn():
            break
    t.check("the desktop draws", drawn())
    t.quiet()
    t.shot("5-desktop")
    t.check("the last picture stands until the desktop draws", not any(pictures), f"{sum(pictures)} of {len(pictures)} pictures are the console")
    env = vm.run("cat /run/started/env")
    values = dict(l.split("=", 1) for l in env.splitlines() if "=" in l)
    t.check("the desktop is started as the person", values.get("id") == "deniz" and values.get("cwd") == HOME, env.replace("\n", " "))
    wanted = {"XDG_SESSION_TYPE": "wayland", "XDG_CURRENT_DESKTOP": "KDE", "XDG_SEAT": "seat0", "XDG_VTNR": "1",
              "FROM_PROFILE": "yes", "HOME": HOME, "XDG_RUNTIME_DIR": "/run/user/1000"}
    wrong = {k: values.get(k) for k, v in wanted.items() if values.get(k) != v}
    t.check("with the right environment", not wrong and "GREETD_SOCK" not in values, str(wrong))
    kind = vm.run("loginctl show-session $(loginctl list-sessions --no-legend | grep deniz | sed 's/^ *//;s/ .*//' | head -1) -p Type -p Class -p Active")
    t.check("in a graphical session", "Type=wayland" in kind and "Class=user" in kind and "Active=yes" in kind, kind.replace("\n", " "))
    t.until("the login screen is gone", lambda: not vm.run("pidof hale-greeter", check=False), 60)
    t.check("the login screen is gone", not vm.run("pidof hale-greeter", check=False))

    vm.run("rm /run/started/env; kill $(pidof fake-desktop)")
    t.shown()
    t.shot("6-again")
    t.check("after logging out it is back and knows the person", vm.run("cat /var/lib/greetd/last-person") == "deniz")

    # The digits of the password from the number pad, while Num Lock is off as after every start.
    lamps = vm.run("cat /sys/class/leds/*::numlock/brightness").split()
    t.check("Num Lock is off", bool(lamps) and set(lamps) == {"0"}, str(lamps))
    vm.write("g'zl'")
    for digit in "123":
        vm.press(f"kp_{digit}")
    t.quiet()
    vm.press("ret")
    t.until("the desktop is started again", lambda: vm.run("cat /run/started/env", check=False).count("id=deniz"), 120)
    t.quiet()
    t.shot("7-number-pad")
    t.check("a password with digits from the number pad opens the desktop", "fake-desktop" in vm.run("ps -eo comm", check=False))
    found = t.told(PASSWORD, "yanlis")
    t.check("no password in a journal, an argument or an environment", not found, str(found))
    vm.run("kill $(pidof fake-desktop)")
    t.shown()


def never_locked_out(t):
    vm = t.vm
    old = t.screen()
    vm.press("caps_lock")
    t.quiet()
    vm.run(f"kill -KILL {old}")
    t.shown()
    t.check("after a crash it is there again", t.screen() not in ("", old))
    t.check("and tells Caps Lock, which was on before it came", t.warns("8-after-crash"))
    vm.press("caps_lock")

    vm.press("ctrl", "alt", "f2")
    t.until("tty2", lambda: vm.run("cat /sys/class/tty/tty0/active") == "tty2", 30)
    t.until("a login on tty2", lambda: "agetty" in vm.run("ps -eo tty,args | grep '^tty2'", check=False), 60)
    t.quiet()
    t.shot("9-tty2")
    t.check("the second terminal has a login in text", "agetty" in vm.run("ps -eo tty,args | grep '^tty2'", check=False))
    vm.press("ctrl", "alt", "f1")
    t.until("tty1", lambda: vm.run("cat /sys/class/tty/tty0/active") == "tty1", 30)
    vm.write("abc")
    t.quiet()
    t.shot("10-back-typed")
    vm.press("esc")

    pid = vm.run("systemctl show -p MainPID --value greetd.service")
    vm.run(f"kill -KILL {pid}")
    t.shown()
    t.check("when greetd itself falls once, it comes back", t.state("greetd.service") == "active", t.state("plasmalogin.service"))


def by_itself(t):
    """The computer that opens without a password: hale-firstboot adds this to the settings of greetd."""
    vm = t.vm
    command = ("/usr/bin/env XDG_SESSION_TYPE=wayland XDG_SESSION_DESKTOP=KDE XDG_CURRENT_DESKTOP=KDE "
               "/usr/libexec/plasma-dbus-run-session-if-needed /usr/bin/startplasma-wayland")
    section = f'\\n[initial_session]\\ncommand = "{command}"\\nuser = "deniz"\\n'
    # As after a start of the computer: greetd remembers in this file that the first session is over.
    vm.run("systemctl stop greetd.service; rm -f /run/greetd.run /run/started/env; cp /etc/greetd/config.toml /run/config.toml")
    vm.run(f"printf '{section}' >> /etc/greetd/config.toml; systemctl start greetd.service")
    t.until("the desktop comes by itself", lambda: "id=deniz" in vm.run("cat /run/started/env; true"), 200)
    t.check("with automatic login the desktop comes by itself", "id=deniz" in vm.run("cat /run/started/env; true"))
    t.check("without the login screen", not t.screen())
    t.until("it draws", lambda: "fake-desktop" in vm.run("ps -eo comm", check=False), 60)
    vm.run("kill $(pidof fake-desktop)")
    t.shown()
    t.check("after logging out it asks for the password", bool(t.screen()))
    vm.run("cp /run/config.toml /etc/greetd/config.toml")


def the_spare_one(t):
    """The screen falls three times in a row, or cannot even be started."""
    vm = t.vm
    for i in range(3):
        pid = t.screen()
        vm.run(f"kill -KILL {pid}", check=False)
        if i < 2:
            t.until("the next try", lambda: t.screen() not in ("", pid), 60)
    t.until("the spare login screen comes", lambda: t.state("plasmalogin.service") == "active", 60)
    t.quiet()
    t.shot("11-spare")
    t.check("after three falls the spare login screen comes", t.state("plasmalogin.service") == "active")
    t.check("and greetd is gone", t.state("greetd.service") in ("inactive", "failed"), t.state("greetd.service"))

    # It may have started twice within 30 seconds already, on a quick machine; that is as often as it may.
    vm.run("systemctl reset-failed plasmalogin.service; systemctl kill -s KILL plasmalogin.service")
    time.sleep(3)
    t.check("when the spare one falls, it is tried again", t.state("plasmalogin.service") == "active")
    for _ in range(3):
        vm.run("systemctl kill -s KILL plasmalogin.service", check=False)
        time.sleep(3)
    t.until("text", lambda: t.state("getty@tty1.service") == "active", 60)
    t.quiet()
    t.shot("12-text")
    t.check("and when it keeps falling, there is a login in text", t.state("getty@tty1.service") == "active")

    vm.run("systemctl stop getty@tty1.service; systemctl reset-failed; mv /usr/libexec/hale/hale-greeter /usr/libexec/hale/away; systemctl start greetd.service")
    t.until("the spare login screen comes", lambda: t.state("plasmalogin.service") == "active", 60)
    t.check("without the program the spare login screen comes", t.state("plasmalogin.service") == "active")
    vm.run("mv /usr/libexec/hale/away /usr/libexec/hale/hale-greeter; systemctl reset-failed; systemctl start greetd.service")
    t.shown()
    t.check("a repaired one takes its place back", t.state("greetd.service") == "active" and t.state("plasmalogin.service") != "active")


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
    pack.selinux()
    pack.add(*(f"usr/lib64/security/pam_{m}.so" for m in PAM.split() if (tree / f"usr/lib64/security/pam_{m}.so").exists()))
    pack.add(*(f"usr/bin/{p}" for p in PROGRAMS.split() if (tree / "usr/bin" / p).exists()))
    pack.add("etc/pam.d", "usr/lib/pam.d", "etc/security", "etc/login.defs", "etc/profile", "etc/profile.d", "etc/bashrc", "etc/shells",
             "etc/environment", "usr/lib/systemd/user", "usr/share/polkit-1", "usr/lib/polkit-1", "etc/polkit-1", "usr/share/wayland-sessions",
             "usr/libexec/plasma-dbus-run-session-if-needed", "usr/share/dbus-1/system.d", "usr/share/dbus-1/system-services", "etc/greetd",
             "usr/share/dbus-1/session.conf", "etc/systemd/user/dbus.service", "etc/systemd/user/sockets.target.wants/dbus.socket")
    units = "usr/lib/systemd/system"
    pack.add(*(f"{units}/{u}" for u in ("greetd.service", "getty@.service", "user@.service", "user-runtime-dir@.service", "polkit.service",
                                        "systemd-user-sessions.service", "systemd-reboot.service", "reboot.target", "graphical.target",
                                        "systemd-poweroff.service", "poweroff.target", "user@.service.d", "user@0.service.d", "user-.slice.d")
               if (tree / units / u).exists()))
    # Without these logind gives no device away.
    pack.add(*(f"usr/lib/udev/rules.d/{r}.rules" for r in ("60-drm", "70-uaccess", "71-seat", "73-seat-late", "99-systemd")))
    pack.link("usr/sbin", "bin")
    pack.folder(args.installed)
    pack.outside(Path(args.examples) / "fake-desktop", "usr/bin/fake-desktop")
    pack.text("usr/bin/startplasma-wayland", PLASMA, 0o755)
    hashed = subprocess.run(["openssl", "passwd", "-6", "-salt", "hale", PASSWORD], capture_output=True, text=True, check=True).stdout.strip()
    users = both(tree, "passwd")
    more = f"deniz:x:1000:1000:Deniz Kaya:{HOME}:/usr/bin/bash\nzeynep:x:1001:1001:Zeynep Işık:/var/home/zeynep:/usr/bin/bash\n"
    pack.text("etc/passwd", users + more)
    pack.text("etc/group", both(tree, "group") + "deniz:x:1000:\nzeynep:x:1001:\n")
    pack.text("etc/shadow", f"root:*:20000:0:99999:7:::\ngreetd:!:20000::::::\ndeniz:{hashed}:20000:0:99999:7:::\nzeynep:{hashed}:20000:0:99999:7:::\n", 0)
    pack.text("etc/vconsole.conf", CONSOLE)
    pack.text("etc/locale.conf", "LANG=tr_TR.UTF-8\n")
    pack.text("var/home/deniz/.bash_profile", "export FROM_PROFILE=yes\n")
    pack.text("var/lib/greetd/.keep", "")
    pack.text(f"{units}/setup.service", SETUP)
    pack.text(f"{units}/plasmalogin.service", SPARE)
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
                by_itself(t)
                the_spare_one(t)
            finally:
                (work / "journal.log").write_text(t.log("-o short-monotonic"))
            log = t.log()
            t.check("nothing panicked", "panicked" not in log)
            t.lawful()
            power(t)
            bad += t.bad
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
