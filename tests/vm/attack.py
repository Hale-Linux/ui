"""What programs try in order to keep the approval screen from being seen, and to answer it. Played by
approve.py in the machine it has started."""

import time

CHORD = ("ctrl", "alt", "shift", "esc")
CARD = "/dev/dri/card0"


def background(vm, command):
    """Starts a program that goes on while the test does. Without disown the shell says when it was killed, in the
    middle of a later answer: an ended program then looks like one that runs."""
    vm.run(f"setsid {command} >/run/background 2>&1 </dev/null & disown")


def free(t, when):
    """Nobody is locked in: terminals can be switched, there and back."""
    vm = t.vm
    vm.run("chvt 2 & sleep 2; kill $! 2>/dev/null", 60, check=False)
    away = t.terminal()
    vm.run("chvt 1 & sleep 2; kill $! 2>/dev/null", 60, check=False)
    t.until("the first terminal is back", lambda: t.terminal() == "tty1")
    t.check(f"terminals can be switched {when}", away == "tty2", away)


def switching(t, request):
    """A program wants its own terminal back as fast as it can."""
    vm = t.vm
    t.offer(request("stay", "hold", "Kimse ekranı değiştiremez"))
    background(vm, "rival switch 1")
    vm.press(*CHORD)
    t.check("the screen opens although a program wants another terminal", t.opened())
    ours = t.terminal()
    time.sleep(3)
    vm.run("busctl call org.freedesktop.login1 /org/freedesktop/login1/seat/seat0 org.freedesktop.login1.Seat SwitchTo u 1", 60, check=False)
    time.sleep(1)
    t.check("nobody takes it away", t.terminal() == ours != "tty1" and bool(t.screen()), t.terminal())
    t.shot("10-nobody-switches")
    vm.press("esc")
    t.check("the person can still answer", t.closed())
    t.check("and has answered", t.heard() == [{"op": "refuse", "id": "stay"}])
    vm.run("kill $(pidof rival)")
    free(t, "after the end")

    # Everything is killed in the very moment in which the terminal changes: before anybody has written down which one.
    t.offer(request("moment", "hold", "Aynı anda her şey ölür"))
    old = t.keeper()
    background(vm, "bash -c 'until [ $(cat /sys/class/tty/tty0/active) != tty1 ]; do :; done; kill -9 $(pidof hale-approve-screen hale-approve)'")
    vm.press(*CHORD)
    t.watches(old)
    t.check("the desktop is back after a crash in the first moment", t.closed())
    free(t, "after a crash in the first moment")
    vm.run("systemctl kill -s KILL hale-approve")
    t.watches()
    t.heard()


def monitors(t, request, rounds=20, blind=4):
    """A program of the person takes the monitors in the moment in which they belong to nobody. In the last
    rounds the kernel does not tell who it is."""
    vm = t.vm
    print("        " + vm.run("head -3 /sys/kernel/debug/dri/0/clients", check=False).replace("\n", "\n        "), flush=True)
    vm.run(f"chmod 666 {CARD}")
    # All these rounds take longer than a request usually lives when the machine is slow.
    t.offer(request("dark", "hold", "Ekran karanlık kalmaz", minutes=60))
    seen = ended = back = 0
    for i in range(rounds):
        if i == rounds - blind:
            old = t.keeper()
            vm.run("umount /sys/kernel/debug; systemctl restart hale-approve", 60)
            t.watches(old)
        # Every fourth time the owner hands the monitors on to a child and ends.
        background(vm, f"rival {'pass' if i % 4 == 3 else 'hold'} {CARD} 1000")
        t.until("the program waits", lambda: vm.run("cat /run/background", check=False).startswith("waits"))
        vm.press(*CHORD)
        seen += t.opened(60)
        if i in (0, rounds - 1):
            t.shot(f"11-rival-{i}")
        ended += "owns the monitors" in vm.run("cat /run/background") and not vm.run("pidof rival", check=False)
        # Esc would refuse the request; this one is needed again.
        vm.run(f"kill -TERM {t.screen()}")
        back += t.closed(60)
    t.check("no program keeps the monitors", seen == ended == back == rounds, f"{seen} seen, {ended} ended, {back} times back, of {rounds}")
    log = vm.run("journalctl -b -u hale-approve -o cat | grep 'keeps the monitors' | sort | uniq -c", check=False)
    print("        " + log.replace("\n", "\n        "), flush=True)

    t.check("and the table of the kernel was not needed", not vm.run("ls /sys/kernel/debug", check=False))

    # Handing them to a program that runs as root does not help, as long as it runs in the person's session.
    group = "/sys/fs/cgroup/user.slice/user-1000.slice/test"
    background(vm, f"bash -c 'mkdir -p {group}; echo $$ > {group}/cgroup.procs; exec rival hold {CARD} 0'")
    t.until("the program waits", lambda: vm.run("cat /run/background", check=False).startswith("waits"))
    vm.press(*CHORD)
    t.check("nor one that sudo has started", t.opened(60) and not vm.run("pidof rival", check=False))
    vm.run(f"kill -TERM {t.screen()}")
    t.closed(60)

    # One of the system is never ended. Then the screen gives up, and nothing is approved.
    background(vm, f"rival hold {CARD} 0")
    t.until("the program waits", lambda: vm.run("cat /run/background", check=False).startswith("waits"))
    vm.press(*CHORD)
    t.until("it gives up", lambda: "cannot be shown" in vm.run("journalctl -b -u hale-approve -o cat", check=False), 60)
    t.check("a program of the system is left alone, and the desktop comes back", t.closed(60) and bool(vm.run("pidof rival", check=False)))
    vm.run("kill $(pidof rival)")
    t.check("nothing was approved", t.heard() == [])
    free(t, "after it gave up")
