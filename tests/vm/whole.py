#!/usr/bin/env python3
"""From the login screen to the desktop and back in the whole system: the image tree boots as it is, with its greetd,
PAM, polkit and sudo. Behind the login KWin runs as in Plasma, whose other parts take too long without KVM, and
hale-auth answers polkit. At the end Hale's login screen falls three times, and KDE's takes its place.

    whole.py --tree TREE --installed build/root --demo build/hale-ui-demo --size 1280x800
"""

import sys
import time
from pathlib import Path

import approve
import kwin
from initramfs import Pack
from login import Test, enter
from machine import GPUS, Machine

# The first one is typed on a Turkish keyboard, whose i is where the American one has the apostrophe. The others have
# the same keys on both.
TURKISH, PASSWORD, WRONG = "gizli4711", "parola4711", "bozuk99"
TARGET = """[Unit]
Requires=basic.target
After=basic.target
Wants=systemd-logind.service systemd-user-sessions.service shell.service greetd.service
AllowIsolate=yes
"""
PLASMA = """#!/usr/bin/bash
env >$XDG_RUNTIME_DIR/env
exec /usr/bin/kwin_wayland --drm --no-lockscreen /usr/bin/session
"""
# Starts the units like startplasma does, then runs what the test writes into the pipe.
SESSION = """#!/usr/bin/bash
. /etc/xdg/plasma-workspace/env/zz-hale-askpass.sh
systemctl --user import-environment
systemctl --user start --no-block session.target
/usr/bin/hale-ui-demo window --page 1 --lang tr &
rm -f $XDG_RUNTIME_DIR/asked; mkfifo $XDG_RUNTIME_DIR/asked; exec 3<>$XDG_RUNTIME_DIR/asked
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
    t.vm.run(f"echo '({command}) >/tmp/{name} 2>&1; echo rc=$? >>/tmp/{name}' >/run/user/1000/asked")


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
    t.shot("4-pkexec")
    vm.write(WRONG)
    t.quiet()
    vm.press("ret")
    t.until("PAM refuses it", lambda: "pam_unix(polkit-1:auth): authentication failure" in t.log(), 60)
    time.sleep(4)
    t.quiet()
    t.shot("5-pkexec-wrong")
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
    t.shot("6-network")
    enter(t, PASSWORD)
    said = result(t, "network")
    t.check("an action of NetworkManager is allowed", said[-1:] == ["rc=0"], " ".join(said))

    ask(t, "first", "pkexec id -u")
    t.until("the first window", lambda: windows(t) == 1, 90)
    # Not systemctl: it waits 25 seconds for an answer, and this machine is slow.
    ask(t, "second", "pkcheck -u --action-id org.freedesktop.systemd1.manage-units --process $$")
    time.sleep(3)
    comes(t)
    t.shot("7-two-at-once")
    t.check("two questions have one window", windows(t) == 1)
    enter(t, PASSWORD)
    said = result(t, "first")
    t.check("the first one runs", said == ["0", "rc=0"], str(said))
    comes(t)
    t.shot("8-the-second")
    t.check("the second one still waits", "rc=" not in vm.run("cat /tmp/second; true"))
    enter(t, PASSWORD)
    said = result(t, "second")
    t.check("and runs after its own answer", said[-1:] == ["rc=0"], str(said))

    ask(t, "sudo", "sudo -A id -u")
    comes(t, "hale-askpass")
    t.shot("9-sudo")
    enter(t, PASSWORD)
    said = result(t, "sudo")
    t.check("sudo -A takes the password from the window", said[-2:] == ["0", "rc=0"], str(said[-2:]))


def login(t):
    vm = t.vm
    t.shown(900)
    t.shot("1-login")
    user = vm.run(f"ps -o user= -p {t.screen()}")
    t.check("the login screen runs without rights, as greetd", user == "greetd", user)
    enter(t, WRONG)
    t.until("PAM refuses it", lambda: "pam_unix(greetd:auth): authentication failure" in t.log(), 90)
    time.sleep(3)
    t.quiet()
    t.shot("2-wrong-password")
    t.check("a wrong password opens nothing", not vm.run("pidof kwin_wayland", check=False))
    vm.press("tab")
    vm.press("ret")
    t.quiet()
    enter(t, TURKISH.replace("i", "'"))
    t.until("the desktop comes", lambda: vm.run("pidof hale-ui-demo", check=False), 400)
    t.check("the right one from a Turkish keyboard starts the session", "KDE" in vm.run("cat /run/user/1000/env; true"))
    print(vm.run("loginctl list-sessions --no-legend --no-pager; grep -E '^(XDG|GREETD)' /run/user/1000/env", check=False))
    vm.run(f"echo deniz:{PASSWORD} | chpasswd")


def agent(t):
    vm = t.vm
    t.until("the agent answers", lambda: "answers polkit" in t.log("_COMM=hale-auth"), 200)
    t.check("the unit of hale-auth starts it", service(t, "hale-auth.service") == "active")
    t.check("the agent of KDE stands back", service(t, "plasma-polkit-agent.service") == "inactive")
    all_, own = t.memory(vm.run("pgrep -o -x hale-auth"))
    t.check("it rests in less than 8 MB", all_ < 8 * 1024, f"{all_} KiB resident, {own} KiB of its own")
    t.shot("3-desktop", settle=2)


def nothing_told(t):
    found = t.told(TURKISH, PASSWORD, WRONG)
    t.check("no password in a journal, an argument or an environment", not found, str(found))


def spare_agent(t):
    for _ in range(6):
        t.vm.run("pkill -9 -x hale-auth; sleep 1.5; true")
    t.until("KDE's agent takes over", lambda: service(t, "hale-auth-spare.service") == "active", 60)
    t.check("when hale-auth keeps falling, KDE's agent takes over", "polkit-kde" in t.vm.run("ps -eo args"))


def the_other_screen(t):
    """Logs out, and lets the login screen fall until the one of KDE comes."""
    vm = t.vm
    vm.run("pkill -x kwin_wayland; true")
    t.shown(300)
    t.shot("10-after-logging-out")
    t.check("after logging out the login screen is back", t.screen() != "")
    for i in range(3):
        pid = t.screen()
        vm.run(f"kill -KILL {pid}", check=False)
        if i < 2:
            t.until("the next try", lambda: t.screen() not in ("", pid), 90)
    t.until("KDE's login screen is started", lambda: t.state("plasmalogin.service") == "active", 120)
    t.until("it draws", lambda: vm.run("pgrep -fc plasma-login-greeter; true") != "0", 400)
    time.sleep(20)
    vm.shot(t.out / f"{t.name}-11-login-of-kde.png", settle=5, seconds=200)
    t.check("after three falls KDE's login screen is there", t.state("plasmalogin.service") == "active" and t.state("greetd.service") != "active")


def main():
    args = approve.arguments(__doc__, "tests/out/whole-vm").parse_args()
    bad = 0
    for gpu in args.gpus:
        out, pack = Path(args.out), Pack(args.tree)
        work = out / "work" / gpu
        work.mkdir(parents=True, exist_ok=True)
        pack.base(udev=False)
        pack.whole()
        pack.folder(args.installed, "extra")
        pack.outside(args.demo, "extra/usr/bin/hale-ui-demo")
        approve.PASSWORD = TURKISH
        approve.person(pack, args.tree, "extra/")
        here = "extra/etc/systemd"
        for name, text in {"system/test.target": TARGET, "user/session.target": USER_TARGET,
                           "system/user@.service.d/slow.conf": "[Service]\nTimeoutStartSec=infinity\n"}.items():
            pack.text(f"{here}/{name}", text)
        pack.text("extra/usr/bin/session", SESSION, 0o755)
        pack.text("extra/usr/bin/startplasma-wayland", PLASMA, 0o755)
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
                for part in (login, agent, one_question, more_questions, nothing_told, spare_agent, the_other_screen):
                    part(t)
            finally:
                (work / "journal.log").write_text(t.log("-o short-monotonic"))
            t.check("nothing panicked", "panicked" not in t.log())
            bad += t.bad
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
