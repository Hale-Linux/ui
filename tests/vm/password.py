#!/usr/bin/env python3
"""The password window with the real polkit, PAM and sudo: the image tree boots as it is, KWin runs in a session of
logind and hale-auth is started by its unit, as in Plasma. At the end KDE's login screen takes over from Hale's.

    password.py --tree TREE --installed build/root --demo build/hale-ui-demo
"""

import sys
import time
from pathlib import Path

import approve
import kwin
from initramfs import Pack
from login import Test, enter
from machine import GPUS, Machine

# These have the same keys on an American and a Turkish keyboard.
PASSWORD, WRONG = "parola4711", "bozuk99"
TARGET = """[Unit]
Requires=basic.target
After=basic.target
Wants=systemd-logind.service shell.service desktop.service
AllowIsolate=yes
"""
DESKTOP = kwin.DESKTOP.partition("ExecStart=")[0] + """ExecStartPre=+/usr/bin/mkfifo -m 666 /run/asked
ExecStart=/usr/bin/kwin_wayland --drm --no-lockscreen /usr/bin/session
"""
# Starts the units like startplasma does, then runs what the test writes into the pipe.
SESSION = """#!/usr/bin/bash
. /etc/xdg/plasma-workspace/env/zz-hale-askpass.sh
systemctl --user import-environment
systemctl --user start --no-block session.target
/usr/bin/hale-ui-demo window --page 1 --lang tr &
exec 3<>/run/asked
while read -r line <&3; do bash -c "$line" 3<&- & done
"""
# Plasma wants its own agent, which has to stand back.
USER_TARGET = """[Unit]
BindsTo=graphical-session.target
Before=graphical-session.target
Wants=plasma-polkit-agent.service
"""


def ask(t, name, command):
    """Runs a command in the session and writes down what became of it."""
    t.vm.run(f"echo '({command}) >/tmp/{name} 2>&1; echo rc=$? >>/tmp/{name}' >/run/asked")


def result(t, name, seconds=90):
    t.until(f"{name} ends", lambda: "rc=" in t.vm.run(f"cat /tmp/{name}; true"), seconds)
    return t.vm.run(f"cat /tmp/{name}; true").split()


def windows(t):
    return int(t.vm.run("pgrep -fc -- 'hale-auth --window'; true"))


def comes(t, what="hale-auth --window"):
    """Waits for a window that has drawn itself and stands still."""
    good = t.until("the window comes", lambda: t.vm.run(f"pgrep -fc -- '{what}'; true") != "0", 90)
    time.sleep(4)
    t.quiet()
    return good


def service(t, name):
    return t.vm.run(f"setpriv --reuid=1000 --regid=1000 --init-groups env XDG_RUNTIME_DIR=/run/user/1000 systemctl --user is-active {name}; true")


def one_question(t):
    vm = t.vm
    ask(t, "one", "pkexec id -u")
    t.check("pkexec opens the window", comes(t))
    t.shot("1-pkexec")
    vm.write(WRONG)
    t.quiet()
    vm.press("ret")
    t.until("PAM refuses it", lambda: "authentication failure" in t.log(), 60)
    time.sleep(4)
    t.quiet()
    t.shot("2-wrong")
    t.check("a wrong password runs nothing", not vm.run("cat /tmp/one; true") and windows(t) == 1)
    enter(t, PASSWORD)
    said = result(t, "one")
    t.check("the right one runs it as root", said == ["0", "rc=0"], str(said))
    t.until("the window goes", lambda: windows(t) == 0, 20)

    ask(t, "two", "pkexec id -u")
    comes(t)
    vm.press("esc")
    said = result(t, "two")
    t.check("Esc refuses", "rc=126" in said and "0" not in said, " ".join(said))


def more_questions(t):
    vm = t.vm
    # From here on systemd starts polkit's helper; until now it was the program with rights of its own.
    vm.run("systemctl start polkit-agent-helper.socket")
    ask(t, "network", "pkcheck -u --action-id org.freedesktop.NetworkManager.reload --process $$")
    comes(t)
    t.shot("3-network")
    enter(t, PASSWORD)
    said = result(t, "network")
    t.check("an action of NetworkManager is allowed", said[-1:] == ["rc=0"], " ".join(said))

    ask(t, "first", "pkexec id -u")
    t.until("the first window", lambda: windows(t) == 1, 90)
    ask(t, "second", "systemctl start systemd-tmpfiles-clean.service")
    time.sleep(3)
    comes(t)
    t.shot("4-two-at-once")
    t.check("two questions have one window", windows(t) == 1)
    enter(t, PASSWORD)
    said = result(t, "first")
    t.check("the first one runs", said == ["0", "rc=0"], str(said))
    comes(t)
    t.shot("5-the-second")
    t.check("the second one still waits", "rc=" not in vm.run("cat /tmp/second; true"))
    enter(t, PASSWORD)
    said = result(t, "second")
    t.check("and runs after its own answer", said == ["rc=0"], str(said))

    ask(t, "sudo", "sudo -A id -u")
    comes(t, "hale-askpass")
    t.shot("6-sudo")
    enter(t, PASSWORD)
    said = result(t, "sudo")
    t.check("sudo -A takes the password from the window", said == ["0", "rc=0"], str(said))


def play(t):
    vm = t.vm
    t.until("the desktop is there", lambda: vm.run("pidof hale-ui-demo", check=False), 600)
    t.until("the agent answers", lambda: "answers polkit" in t.log("_COMM=hale-auth"), 200)
    t.check("its unit starts it", service(t, "hale-auth.service") == "active")
    t.check("the agent of KDE stands back", service(t, "plasma-polkit-agent.service") == "inactive")
    all_, own = t.memory(vm.run("pgrep -o -x hale-auth"))
    t.check("it rests in less than 8 MB", all_ < 8 * 1024, f"{all_} KiB resident, {own} KiB of its own")
    t.shot("0-desktop", settle=2)
    one_question(t)
    more_questions(t)
    everything = t.log() + vm.run("cat /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null | tr '\\0' ' '; true", 90)
    found = [p for p in (PASSWORD, WRONG) if p in everything]
    t.check("no password in a journal, an argument or an environment", not found, str(found))

    for _ in range(6):
        vm.run("pkill -9 -x hale-auth; sleep 1.5; true")
    t.until("KDE's agent takes over", lambda: service(t, "hale-auth-spare.service") == "active", 60)
    t.check("when it keeps falling, KDE's agent takes over", "polkit-kde" in vm.run("ps -eo args"))


def the_other_screen(t):
    """The login screen of the tree itself, for when Hale's cannot start."""
    vm = t.vm
    vm.run("systemctl stop desktop.service", 60)
    vm.run("mv /usr/libexec/hale/hale-greeter /usr/libexec/hale/away; systemctl start --no-block greetd.service")
    t.until("KDE's login screen is started", lambda: t.state("plasmalogin.service") == "active", 120)
    t.until("it draws", lambda: vm.run("pgrep -fc plasma-login-greeter; true") != "0", 400)
    time.sleep(20)
    vm.shot(t.out / f"{t.name}-7-login-of-kde.png", settle=5, seconds=200)
    t.check("KDE's login screen takes over", t.state("plasmalogin.service") == "active" and t.state("greetd.service") == "failed")


def main():
    args = approve.arguments(__doc__, "tests/out/password-vm").parse_args()
    bad = 0
    for gpu in args.gpus:
        out, pack = Path(args.out), Pack(args.tree)
        work = out / "work" / gpu
        work.mkdir(parents=True, exist_ok=True)
        pack.base(udev=False)
        pack.whole()
        pack.folder(args.installed, "extra")
        pack.outside(args.demo, "extra/usr/bin/hale-ui-demo")
        approve.PASSWORD = PASSWORD
        approve.person(pack, args.tree, "extra/")
        here = "extra/etc/systemd"
        for name, text in {"system/test.target": TARGET, "system/desktop.service": DESKTOP, "user/session.target": USER_TARGET,
                           "system/user@.service.d/slow.conf": "[Service]\nTimeoutStartSec=infinity\n"}.items():
            pack.text(f"{here}/{name}", text)
        pack.text("extra/usr/bin/session", SESSION, 0o755)
        pack.text("extra/var/home/deniz/.keep", "")
        pack.link(f"{here}/user/graphical-session.target.wants/hale-auth.service", "/usr/lib/systemd/user/hale-auth.service")
        pack.link(f"{here}/user/hale-session.service", "/dev/null")
        pack.module(*GPUS[gpu][2])
        initrd = pack.write(work / "initramfs.cpio")
        size = tuple(int(v) for v in args.size.split("x"))
        append = ("selinux=0 systemd.show_status=0 systemd.unit=test.target systemd.condition_needs_update=0 systemd.firstboot=no "
                  + " ".join(f"systemd.mask={u}.service" for u in kwin.NOT_NOW))
        started = time.time()
        with Machine(pack.vmlinuz, initrd, work, gpu=gpu, size=size, append=append, memory=3072, cpus=4, extra=pack.share()) as vm:
            vm.shell_ready(600)
            print(f"{gpu}: up after {time.time() - started:.0f} s", flush=True)
            t = Test(vm, out, gpu)
            try:
                play(t)
                the_other_screen(t)
            finally:
                (work / "journal.log").write_text(t.log("-o short-monotonic"))
            t.check("nothing panicked", "panicked" not in t.log())
            bad += t.bad
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
