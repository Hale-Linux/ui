"""Which keyboards count for the approval screen: only those with a person's hand behind them, as far as that
can be known. Played by approve.py in the machine it has started."""

import time

CHORD = ("ctrl", "alt", "shift", "esc")
FOUR = "29 56 42 1"
ENTER, ESC = "28", "1"


def closed(t):
    """Nothing has opened the screen."""
    return t.terminal() == "tty1" and not t.screen()


def journal(t, words):
    return t.vm.run(f"journalctl -b -u hale-approve -o cat | grep -c '{words}'", check=False) not in ("", "0")


def leave(t):
    """Ends the screen without an answer."""
    t.vm.run(f"kill -TERM {t.screen()}")
    t.closed(60)


def restart(t, watches=True):
    old = t.keeper()
    t.vm.run("systemctl restart hale-approve")
    if watches:
        return t.watches(old)
    t.until("the service runs again", lambda: t.keeper() not in ("0", old))
    time.sleep(2)


def made_up(t, request):
    """What programs make up does not count, whatever it says about itself. What root makes as the Bluetooth
    service does counts, as long as nobody else can do the same."""
    vm = t.vm
    t.offer(request("made-up", "hold", "Kimse dokunmuyor"))
    for what, kind in ("a made-up keyboard", "usb"), ("one that says Bluetooth", "bluetooth"), ("one of root that says USB", "uhid-usb"):
        vm.run(f"inject {kind} {FOUR}", 60)
        t.check(f"{what} does not open it", closed(t))
    for how, undo in ("chmod 666 /dev/uhid", "chmod 600 /dev/uhid"), ("setfacl -m u:1000:rw /dev/uhid", "setfacl -b /dev/uhid"):
        vm.run(how)
        vm.run(f"inject uhid {FOUR}", 60)
        t.check(f"nor does Bluetooth after {how}", closed(t))
        vm.run(undo)
    t.check("and the journal says why", journal(t, "/dev/uhid is open to others"))
    vm.run("echo show > /run/commands")
    t.opened()
    for kind in "usb", "bluetooth":
        vm.run(f"inject {kind} {ENTER}", 60)
        vm.run(f"inject {kind} {ESC}", 60)
    t.check("none of them approves or refuses", t.heard() == [] and t.terminal() != "tty1")
    leave(t)

    vm.run(f"inject uhid {FOUR}", 60)
    t.check("a Bluetooth keyboard opens it", t.opened())
    vm.run(f"inject uhid {ENTER}", 60)
    t.until("the approval", lambda: vm.run("grep -c approve /run/heard", check=False) != "0")
    t.check("and approves", [o["op"] for o in t.heard()] == ["approve"])
    t.closed(60)


def writable(t, request):
    """Whoever may write to a keyboard can press its keys, even while another program has it for itself."""
    vm = t.vm
    find = "for i in /sys/class/input/event*; do grep -q 'AT Translated' $i/device/name && echo ${i##*/} $(cat $i/dev); done; true"
    name, number = vm.run(find).split()
    node, about = f"/dev/input/{name}", f"/run/udev/data/c{number}"
    t.offer(request("written", "hold", "Klavyeye programlar yazabilir"))
    vm.run(f"setfacl -m u:1000:rw {node}")
    vm.press(*CHORD)
    time.sleep(3)
    t.check("a keyboard that a program may write to opens nothing", closed(t))
    t.check("and the journal says why", journal(t, "does not count any more: others than root may write to it"))
    vm.run("echo show > /run/commands")
    t.opened()
    t.shot("14-no-keyboard")
    vm.down("ret")
    time.sleep(3)
    vm.up("ret")
    vm.press("esc")
    t.check("it answers nothing", t.heard() == [])
    t.check("without a keyboard the desktop comes back", t.closed(90))

    # logind takes the right away while another terminal is in front, but what a program has open stays open.
    vm.run(f"setfacl -b {node}; mkdir -p /run/udev/data; cp {about} /run/before || : > /run/before; echo Q:uaccess >> {about}", check=False)
    restart(t, watches=False)
    vm.press(*CHORD)
    time.sleep(3)
    t.check("nor does one that logind lends", closed(t))
    vm.run(f"cp /run/before {about}")
    restart(t)
    vm.press(*CHORD)
    t.check("without all that it counts again", t.opened())
    vm.press("esc")
    t.closed()
    t.check("and answers", t.heard() == [{"op": "refuse", "id": "written"}])


def late(t, request):
    """A keyboard that comes later counts, too."""
    vm = t.vm
    t.offer(request("late", "hold", "Yeni takılan klavye"))
    vm.ask("device_add", driver="usb-kbd", id="late", bus="usb.0")
    time.sleep(4)
    vm.press(*CHORD)
    t.check("a keyboard that was plugged in later works", t.opened())
    vm.press("esc")
    t.closed()
    t.check("and refuses", t.heard() == [{"op": "refuse", "id": "late"}])
    vm.ask("device_del", id="late")
    time.sleep(2)


def place(t, request):
    """Unless it is told not to, logind has the login screen shown at the last of the four keys, and it may be
    faster. The way back leads to the desktop anyway."""
    vm = t.vm
    t.offer(request("place", "hold", "Dönüş yolu"))
    vm.down("ctrl", "alt", "shift")
    time.sleep(1)
    keeper = t.keeper()
    vm.run(f"kill -STOP {keeper}")
    vm.down("esc")
    vm.run("chvt 2")
    vm.run(f"kill -CONT {keeper}")
    t.until("the screen opens", lambda: t.terminal() not in ("tty1", "tty2"))
    vm.up("ctrl", "alt", "shift", "esc")
    t.opened()
    vm.press("esc")
    t.check("the person is back at the desktop, not at the login screen", t.closed(), t.terminal())
    t.heard()
