#!/usr/bin/env python3
"""Packs programs from an image tree into an initramfs that boots straight into a test.

Only what is asked for goes in, with the shared libraries it needs, so that a machine without KVM boots
in seconds. The tree is only read.
"""

import os
import re
import stat
import subprocess
from pathlib import Path

LIBRARIES = ("usr/lib64", "usr/lib64/systemd", "usr/lib")

INIT = """#!/usr/bin/bash
export PATH=/usr/bin:/usr/sbin HOME=/root LANG=C.UTF-8
mount -t devtmpfs dev /dev; mount -t proc proc /proc; mount -t sysfs sys /sys; mount -t tmpfs run /run
mkdir -p /dev/pts /run/hale; mount -t devpts pts /dev/pts
exec </dev/ttyS0 >/dev/ttyS0 2>&1
while read -r m; do insmod "$m" || echo "module $m failed"; done </modules
if [ -x /usr/lib/systemd/systemd-udevd ]; then
    mkdir -p /run/udev
    /usr/lib/systemd/systemd-udevd --daemon
    udevadm trigger --type=all --action=add; udevadm settle --timeout=20
fi
echo "vm: ready"
. /test.sh
echo "vm: over"
sync; echo o >/proc/sysrq-trigger; sleep 5
"""


class Pack:
    """Collects files and writes them as a cpio archive, which is all the kernel needs."""

    def __init__(self, tree, kernel=None):
        self.tree = Path(tree)
        self.files = {}
        versions = sorted(p.name for p in (self.tree / "usr/lib/modules").iterdir())
        self.kernel = kernel or versions[-1]
        self.modules = []
        for name in ("dev", "proc", "sys", "run", "tmp", "root", "etc", "var"):
            self.files[name] = (stat.S_IFDIR | 0o755, b"")
        for name, to in (("bin", "usr/bin"), ("sbin", "usr/bin"), ("lib", "usr/lib"), ("lib64", "usr/lib64")):
            self.link(name, to)

    @property
    def vmlinuz(self):
        return self.tree / "usr/lib/modules" / self.kernel / "vmlinuz"

    def link(self, name, to):
        self._folders(name)
        self.files[name] = (stat.S_IFLNK | 0o777, os.fsencode(to))

    def text(self, name, text, mode=0o644):
        self._folders(name)
        self.files[name] = (stat.S_IFREG | mode, text.encode())

    def _folders(self, name):
        for parent in Path(name).parents:
            if str(parent) != ".":
                self.files.setdefault(str(parent), (stat.S_IFDIR | 0o755, b""))

    def outside(self, source, name, mode=0o755):
        """A file from outside of the tree, with the libraries it needs from the tree."""
        self._folders(name)
        data = Path(source).read_bytes()
        self.files[name] = (stat.S_IFREG | mode, data)
        if data[:4] == b"\x7fELF":
            self._libraries(source)

    def add(self, *names):
        """Files or folders from the tree, by their path in it. Links are followed and kept."""
        for name in names:
            name = self._real(name.strip("/"))
            if name in self.files and not stat.S_ISDIR(self.files[name][0]):
                continue
            path = self.tree / name
            self._folders(name)
            if path.is_symlink():
                to = os.readlink(path)
                self.files[name] = (stat.S_IFLNK | 0o777, os.fsencode(to))
                target = to.lstrip("/") if to.startswith("/") else os.path.normpath(Path(name).parent / to)
                self.add(str(target))
            elif path.is_dir():
                self.files[name] = (stat.S_IFDIR | 0o755, b"")
                self.add(*(f"{name}/{child}" for child in sorted(os.listdir(path))))
            elif path.exists():
                data = path.read_bytes()
                self.files[name] = (stat.S_IFREG | stat.S_IMODE(path.stat().st_mode), data)
                if data[:4] == b"\x7fELF":
                    self._libraries(path)
            else:
                raise FileNotFoundError(f"{name} is not in {self.tree}")

    def _real(self, name):
        for short, full in (("bin/", "usr/bin/"), ("sbin/", "usr/bin/"), ("usr/sbin/", "usr/bin/"), ("lib64/", "usr/lib64/"), ("lib/", "usr/lib/")):
            if name.startswith(short):
                return full + name[len(short):]
        return name

    def _libraries(self, path):
        out = subprocess.run(["readelf", "-dl", path], capture_output=True, text=True).stdout
        wanted = re.findall(r"\(NEEDED\).*\[(.+)\]", out) + re.findall(r"interpreter: .*/([^/\]]+)\]", out)
        for library in wanted:
            for folder in LIBRARIES:
                if (self.tree / folder / library).exists():
                    self.add(f"{folder}/{library}")
                    break
            else:
                raise FileNotFoundError(f"{path} needs {library}, which the tree does not have")

    def module(self, *names):
        """Kernel modules by name, after those they depend on."""
        base = self.tree / "usr/lib/modules" / self.kernel
        known = {}
        for line in (base / "modules.dep").read_text().splitlines():
            path, _, needs = line.partition(":")
            known[Path(path).name.split(".")[0].replace("-", "_")] = (path, needs.split())
        for name in names:
            if name.replace("-", "_") not in known:
                continue  # built into the kernel
            path, needs = known[name.replace("-", "_")]
            for item in [*reversed(needs), path]:
                if item not in self.modules:
                    self.modules.append(item)
                    self._module(base / item, item)

    def _module(self, source, item):
        data = subprocess.run(["xz", "-dc", source], capture_output=True, check=True).stdout if source.suffix == ".xz" else source.read_bytes()
        name = "modules.d/" + Path(item).name.removesuffix(".xz")
        self._folders(name)
        self.files[name] = (stat.S_IFREG | 0o644, data)

    def base(self, udev=True):
        """What every test machine needs: a shell, a few tools, keyboard layouts and, if wanted, udev."""
        tools = "bash mount insmod sleep cat ls mkdir sync chvt fgconsole ps kill grep head tail stat ln rm env setsid id"
        self.add(*(f"usr/bin/{t}" for t in tools.split() if (self.tree / "usr/bin" / t).exists()))
        self.link("usr/bin/sh", "bash")
        self.add("usr/share/X11/xkb", "etc/passwd", "etc/group", "etc/nsswitch.conf", "etc/ld.so.cache")
        for name in ("compose.dir", "locale.alias", "locale.dir", "tr_TR.UTF-8/Compose", "en_US.UTF-8/Compose"):
            if (self.tree / "usr/share/X11/locale" / name).exists():
                self.add(f"usr/share/X11/locale/{name}")
        self.add("usr/lib/locale/C.utf8")
        if udev:
            self.add("usr/bin/udevadm", "usr/lib/systemd/systemd-udevd", "usr/share/libinput")
            for rule in ("50-udev-default", "60-input-id", "60-evdev", "70-touchpad"):
                self.add(f"usr/lib/udev/rules.d/{rule}.rules")
            if (self.tree / "etc/udev/hwdb.bin").exists():
                self.add("etc/udev/hwdb.bin")
            elif (self.tree / "usr/lib/udev/hwdb.bin").exists():
                self.add("usr/lib/udev/hwdb.bin")

    def write(self, target, test):
        """Writes the archive. `test` is the shell script that runs once the devices are there."""
        self.text("init", INIT, 0o755)
        self.text("test.sh", test)
        self.text("modules", "".join(f"/modules.d/{Path(m).name.removesuffix('.xz')}\n" for m in self.modules))
        with open(target, "wb") as out:
            for number, name in enumerate(sorted(self.files), 1):
                mode, data = self.files[name]
                self._entry(out, number, name, mode, data)
            self._entry(out, 0, "TRAILER!!!", 0, b"")
        return target

    @staticmethod
    def _entry(out, number, name, mode, data):
        raw = os.fsencode(name) + b"\0"
        fields = (number, mode, 0, 0, 1, 0, len(data), 0, 0, 0, 0, len(raw), 0)
        head = b"070701" + b"".join(b"%08X" % f for f in fields) + raw
        out.write(head + b"\0" * (-len(head) % 4))
        out.write(data + b"\0" * (-len(data) % 4))
