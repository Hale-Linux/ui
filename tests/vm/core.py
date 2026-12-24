#!/usr/bin/env python3
"""The approval screen together with the real system service of the `core` repository, over the contract
they share (3.4). A person asks for changes from a session of their own, approves and refuses.

    core.py --core DESTDIR-OF-CORE --tree TREE --installed build/root --demo build/hale-ui-demo
"""

import json
import sys
import time

from approve import CHORD, PASSWORD, arguments, boot, prepare

# A session like the one of the desktop: it belongs to the person and to the screen in front.
SESSION = """[Unit]
After=systemd-logind.service dbus-broker.service
[Service]
User=deniz
PAMName=test-session
Environment=XDG_SEAT=seat0 XDG_VTNR=1 XDG_SESSION_TYPE=wayland XDG_SESSION_CLASS=user
ExecStart=/usr/bin/sleep infinity
"""
SAMPLE = """[Unit]
Description=Something that can be restarted
[Service]
ExecStart=/usr/bin/sleep infinity
"""


def ask(vm, name, what, path="execute"):
    """Sends a request as the person and lets it wait in the background."""
    body = json.dumps(what)
    vm.run(f"(setpriv --reuid 1000 --regid 1000 --clear-groups curl -s --unix-socket /run/hale/sysd.sock "
           f"-H 'Content-Type: application/json' -d '{body}' http://hale/v1/{path} >/run/{name}; echo >>/run/{name}) &")


def play(t):
    vm = t.vm
    answer = lambda name: vm.run(f"cat /run/{name}", check=False)
    sample = lambda: vm.run("systemctl show -P InvocationID sample")
    restart = {"tool": "sys_systemd_manage", "action": "restart", "args": {"unit": "sample.service"}, "reason": "deneme servisini yenile"}
    sessions = lambda: vm.run("loginctl list-sessions --no-legend")
    t.check("there is a session", t.until("the session", lambda: "deniz" in sessions(), 60), sessions())
    running = t.until("the system service", lambda: vm.run("systemctl is-active haled", check=False) == "active", 60)
    t.check("the waiting service has started the system service", running)

    before = sample()
    ask(vm, "first", restart)
    time.sleep(3)
    vm.press(*CHORD)
    t.opened()
    time.sleep(1)
    t.shot("1-restart")
    t.check("nothing has happened yet", sample() == before)
    vm.down("ret")
    time.sleep(3)
    vm.up("ret")
    t.closed(60)
    t.until("an answer", lambda: "status" in answer("first"), 60)
    t.check("it was approved and done", '"ok"' in answer("first") and sample() != before, answer("first"))

    before = sample()
    ask(vm, "second", restart)
    time.sleep(3)
    vm.press(*CHORD)
    t.opened()
    time.sleep(1)
    vm.press("esc")
    t.closed()
    t.until("an answer", lambda: "status" in answer("second"), 60)
    t.check("it was refused and not done", '"denied"' in answer("second") and sample() == before, answer("second"))

    ask(vm, "third", {"mode": "autonomous"}, "mode")
    time.sleep(3)
    vm.press(*CHORD)
    t.opened()
    time.sleep(1)
    t.shot("2-mode")
    vm.write(PASSWORD)
    typed = t.shot("3-typed")
    vm.press("ret")
    t.shot("4-right", settle=1.5, unlike=typed)
    vm.down("ret")
    time.sleep(3)
    vm.up("ret")
    t.closed(60)
    t.until("an answer", lambda: answer("third"), 60)
    t.check("a protected change needs the password", "autonomous" in vm.run("cat /etc/hale/policy.json", check=False), answer("third"))
    t.lawful()
    print(vm.run("journalctl -b -u haled -u hale-approve -o cat --no-pager", check=False))
    print(vm.run("systemctl show haled -p MemoryCurrent,MemoryPeak; cat /proc/$(pidof haled)/smaps_rollup | head -5", check=False))


def main():
    parser = arguments(__doc__, "tests/out/core")
    parser.add_argument("--core", required=True)
    args = parser.parse_args()
    bad = 0
    for gpu in args.gpus:
        pack = prepare(args, gpu, {"session.service": SESSION, "sample.service": SAMPLE, "haled.socket": "", "haled-approve.socket": ""})
        pack.folder(args.core)
        pack.add("usr/bin/curl", "usr/bin/setpriv", "usr/bin/loginctl", "usr/lib64/security/pam_systemd.so",
                 "usr/lib/systemd/system/user@.service", "usr/lib/systemd/system/user-runtime-dir@.service")
        pack.text("etc/pam.d/test-session", "account required pam_permit.so\nsession required pam_systemd.so\n")
        pack.text("etc/pam.d/systemd-user", "account required pam_permit.so\nsession required pam_permit.so\n")
        bad += boot(args, gpu, pack, play)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
