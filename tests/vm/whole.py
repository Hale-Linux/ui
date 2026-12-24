#!/usr/bin/env python3
"""Runs the login screen and the password window in the whole system: the real Plasma, polkit, NetworkManager, sudo,
and the login screen of KDE that takes over when ours keeps falling.

    make build install DESTDIR=build/root && mksquashfs TREE system.sqfs -comp lz4
    whole.py --tree TREE --system system.sqfs --installed build/root --out DIR [--language en]

The system is read from the archive and written to memory, so every run begins with a fresh one. Without KVM the desktop
needs some minutes to come.
"""

import argparse
import subprocess
import sys
import time
from pathlib import Path

from initramfs import SHELL, Pack
from login import Test, enter
from machine import Machine

# These have the same keys in an American and a Turkish layout.
PASSWORD, WRONG = "parola4711", "bozuk99"

INIT = """#!/usr/bin/bash
export PATH=/usr/bin:/usr/sbin
mount -t devtmpfs dev /dev; mount -t proc proc /proc; mount -t sysfs sys /sys
exec </dev/ttyS0 >/dev/ttyS0 2>&1
while read -r m; do insmod "$m" || echo "module $m failed"; done </modules
mkdir -p /ro /rw /new; mount -t squashfs -o ro /dev/vda /ro; mount -t tmpfs -o size=2g rw /rw; mkdir /rw/up /rw/work
mount -t overlay -o lowerdir=/ro,upperdir=/rw/up,workdir=/rw/work system /new
cp -a /put/. /new/
cat /passwd >>/new/etc/passwd; cat /shadow >>/new/etc/shadow; cat /group >>/new/etc/group
sed -i 's/^wheel:x:10:.*/wheel:x:10:deniz/' /new/etc/group; chmod 0 /new/etc/shadow
mkdir -p /new/var/home /new/var/lib /new/etc/skel/.config; printf '[Daemon]\\nAutolock=false\\n' >/new/etc/skel/.config/kscreenlockerrc
for p in deniz:1000 zeynep:1001; do cp -a /new/etc/skel /new/var/home/${p%:*}; chown -R ${p#*:}:${p#*:} /new/var/home/${p%:*}; done
chmod 4755 /new/usr/bin/{sudo,pkexec,unix_chkpwd}; chown 970:970 /new/var/lib/greetd; chown 973:973 /new/var/lib/plasmalogin
ln -sfn /usr/lib/systemd/system/greetd.service /new/etc/systemd/system/display-manager.service
ln -sfn /usr/lib/systemd/user/hale-auth.service /new/etc/systemd/user/graphical-session.target.wants/hale-auth.service
ln -sfn /usr/lib/systemd/system/shell.service /new/etc/systemd/system/multi-user.target.wants/shell.service
umount /proc /sys; mount --move /dev /new/dev
exec switch_root /new /usr/lib/systemd/systemd
"""
UNIT = """[Unit]
DefaultDependencies=no
After=basic.target
[Service]
ExecStart=/usr/bin/bash --norc /shell.sh
StandardInput=tty-force
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyS1
Restart=always
"""
AS = "setpriv --reuid=1000 --regid=1000 --init-groups env XDG_RUNTIME_DIR=/run/user/1000 systemd-run --user --quiet --collect "


def pack_all(args, work):
    pack = Pack(args.tree)
    pack.base(udev=False)
    pack.add("usr/bin/cp", "usr/bin/chmod", "usr/bin/chown", "usr/bin/umount", "usr/bin/switch_root")
    pack.module("virtio_blk", "virtio_pci", "squashfs", "overlay")
    pack.folder(args.installed, "put")
    hashed = subprocess.run(["openssl", "passwd", "-6", "-salt", "hale", PASSWORD], capture_output=True, text=True, check=True).stdout.strip()
    pack.text("passwd", "deniz:x:1000:1000:Deniz Kaya:/var/home/deniz:/usr/bin/fish\nzeynep:x:1001:1001:Zeynep Işık:/var/home/zeynep:/usr/bin/fish\n")
    pack.text("group", "deniz:x:1000:\nzeynep:x:1001:\n")
    pack.text("shadow", "".join(f"{p}:{hashed}:20000:0:99999:7:::\n" for p in ("deniz", "zeynep")))
    pack.text("put/etc/vconsole.conf", "KEYMAP=us\nXKBLAYOUT=us\n")
    pack.text("put/etc/locale.conf", f"LANG={'tr_TR' if args.language == 'tr' else 'en_US'}.UTF-8\n")
    pack.text("put/etc/machine-id", "0123456789abcdef0123456789abcdef\n")
    pack.text("put/shell.sh", SHELL)
    pack.text("put/usr/lib/systemd/system/shell.service", UNIT)
    pack.write(work / "initramfs.cpio")
    # Pack writes an init for its own machines; this one only finds the real system.
    pack.text("init", INIT, 0o755)
    return pack


def write(pack, target):
    """Like Pack.write, but with the init that is in it already."""
    files = {**pack.files}
    files["modules"] = (0o100644, "".join(f"/modules.d/{Path(m).name.removesuffix('.xz')}\n" for m in pack.modules).encode())
    with open(target, "wb") as out:
        for number, name in enumerate(sorted(files), 1):
            pack._entry(out, number, name, *files[name])
        pack._entry(out, 0, "TRAILER!!!", 0, b"")
    return target


def windows(vm):
    return int(vm.run("pgrep -fc -- 'hale-auth --window'; true") or 0)


def window_comes(t):
    good = t.until("the password window comes", lambda: windows(t.vm) == 1, 120)
    time.sleep(6)
    t.quiet()
    return good


def desktop(t):
    vm = t.vm
    t.shown(900)
    t.shot("20-login")
    enter(t, PASSWORD)
    t.until("the desktop is there", lambda: vm.run("pgrep -c plasmashell; true") != "0", 600)
    t.until("the agent runs", lambda: "answers polkit" in t.log("_COMM=hale-auth"), 400)
    time.sleep(30)
    t.quiet()
    t.shot("21-desktop")
    t.check("the desktop runs", vm.run("pgrep -c plasmashell; true") != "0")
    t.check("hale-auth answers polkit", "answers polkit" in t.log("_COMM=hale-auth"))
    t.check("the agent of KDE does not run", vm.run("pgrep -fc polkit-kde-auth; true") == "0")
    all_, own = t.memory(vm.run("pgrep -o -x hale-auth"))
    t.check("at rest it needs less than 8 MB", all_ < 8 * 1024, f"{all_} KiB resident, {own} KiB of its own")


def questions(t):
    vm = t.vm
    vm.run(f"{AS} --unit=one sh -c 'pkexec id -u > /tmp/one 2>&1; echo rc=$? >> /tmp/one'")
    window_comes(t)
    t.shot("22-pkexec")
    vm.write(WRONG)
    t.quiet()
    vm.press("ret")
    time.sleep(8)
    t.quiet()
    t.shot("23-pkexec-wrong")
    t.check("a wrong password runs nothing", not vm.run("cat /tmp/one; true") and windows(vm) == 1)
    enter(t, PASSWORD)
    t.until("pkexec runs", lambda: "rc=" in vm.run("cat /tmp/one; true"), 60)
    t.check("the right password runs it as root", vm.run("cat /tmp/one").split() == ["0", "rc=0"], vm.run("cat /tmp/one"))
    t.until("the window goes", lambda: windows(vm) == 0, 20)

    vm.run(f"{AS} --unit=two sh -c 'pkexec id -u > /tmp/two 2>&1; echo rc=$? >> /tmp/two'")
    window_comes(t)
    vm.press("esc")
    t.until("Esc ends it", lambda: "rc=" in vm.run("cat /tmp/two; true"), 60)
    t.check("Esc refuses", "rc=126" in vm.run("cat /tmp/two"), vm.run("cat /tmp/two"))

    # Settings of NetworkManager for everybody: the rule of the image asks programs without rights of their own.
    add = "nmcli connection add type dummy ifname dummy7 con-name deneme"
    vm.run(f"{AS} --unit=net -p NoNewPrivileges=yes sh -c '{add} > /tmp/net 2>&1; echo rc=$? >> /tmp/net'")
    window_comes(t)
    t.shot("24-network")
    enter(t, PASSWORD)
    t.until("nmcli ends", lambda: "rc=" in vm.run("cat /tmp/net; true"), 60)
    t.check("NetworkManager takes the change", "rc=0" in vm.run("cat /tmp/net") and "deneme" in vm.run("nmcli -t -f NAME connection"), vm.run("cat /tmp/net"))

    for name in ("three", "four"):
        vm.run(f"{AS} --unit={name} sh -c 'pkexec sh -c \"id -u; echo {name}\" > /tmp/{name} 2>&1; echo rc=$? >> /tmp/{name}'")
        time.sleep(4)
    window_comes(t)
    t.shot("25-two-at-once")
    t.check("two questions have one window", windows(vm) == 1)
    enter(t, PASSWORD)
    t.until("the first one runs", lambda: "rc=0" in vm.run("cat /tmp/three; true"), 60)
    window_comes(t)
    t.check("the second one still waits", "rc=" not in vm.run("cat /tmp/four; true"))
    enter(t, PASSWORD)
    t.until("the second one runs", lambda: "rc=0" in vm.run("cat /tmp/four; true"), 60)
    t.check("both ran as root", all(vm.run(f"cat /tmp/{n}").split() == ["0", n, "rc=0"] for n in ("three", "four")))

    vm.run(f"{AS} --unit=five sh -c 'sudo -A id -u > /tmp/five 2>&1; echo rc=$? >> /tmp/five'")
    t.until("sudo asks", lambda: vm.run("pgrep -c hale-askpass; true") != "0", 60)
    time.sleep(6)
    t.quiet()
    t.shot("26-sudo")
    enter(t, PASSWORD)
    t.until("sudo runs", lambda: "rc=" in vm.run("cat /tmp/five; true"), 60)
    t.check("sudo -A takes the password from the window", vm.run("cat /tmp/five").split() == ["0", "rc=0"], vm.run("cat /tmp/five"))
    everything = t.log() + vm.run("cat /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null | tr '\\0' ' '; true", 120)
    found = [p for p in (PASSWORD, WRONG) if p in everything]
    t.check("no password in a journal, an argument or an environment", not found, str(found))


def the_real_spare_one(t):
    """Back to the login screen, which then falls three times."""
    vm = t.vm
    vm.run("loginctl terminate-user deniz")
    t.shown(300)
    for i in range(3):
        pid = t.screen()
        vm.run(f"kill -SEGV {pid}", check=False)
        if i < 2:
            t.until("the next try", lambda: t.screen() not in ("", pid), 120)
    t.until("KDE's login screen is started", lambda: t.state("plasmalogin.service") == "active", 60)
    t.until("KDE's login screen draws", lambda: vm.run("pgrep -fc plasma-login-greeter; true") != "0", 400)
    time.sleep(60)
    t.quiet()
    t.shot("27-login-of-kde")
    t.check("after three falls the login screen of KDE is there", t.state("plasmalogin.service") == "active" and t.state("greetd.service") == "failed")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tree", required=True)
    parser.add_argument("--system", required=True)
    parser.add_argument("--installed", required=True)
    parser.add_argument("--out", default="tests/out/whole-vm")
    parser.add_argument("--language", default="tr", choices=("tr", "en"))
    parser.add_argument("--size", default="1280x800")
    args = parser.parse_args()
    out = Path(args.out)
    work = out / "work"
    work.mkdir(parents=True, exist_ok=True)
    pack = pack_all(args, work)
    initrd = write(pack, work / "initramfs.cpio")
    size = tuple(int(v) for v in args.size.split("x"))
    drive = ("-drive", f"file={args.system},format=raw,if=virtio,readonly=on", "-smp", "6")
    with Machine(pack.vmlinuz, initrd, work, size=size, append="selinux=0 systemd.show_status=0", memory=5120, extra=drive) as vm:
        started = time.time()
        vm.shell_ready(600)
        print(f"up after {time.time() - started:.0f} s", flush=True)
        t = Test(vm, out, args.language)
        try:
            desktop(t)
            questions(t)
            the_real_spare_one(t)
        finally:
            (work / "journal.log").write_text(t.log("-o short-monotonic"))
        t.check("nothing panicked", "panicked" not in t.log())
    sys.exit(1 if t.bad else 0)


if __name__ == "__main__":
    main()
