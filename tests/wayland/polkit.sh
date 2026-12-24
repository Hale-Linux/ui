#!/bin/bash
# The password window in KWin, asked by the real polkitd of an image tree, which checks with the tree's PAM.
#
# usage: polkit.sh -r TREE -o OUT PROGRAMS     PROGRAMS is a folder with hale-auth, hale-ui-demo and fake-input
#
# Needs what kwin.sh needs, and cc. There is no logind: the files that it would write say that deniz sits at the
# computer. polkitd finds the session of a program by its control group, and the build machines have only one group for
# everything, so a small library says for it that everybody is in session 1. How a service of the person's own manager
# is found in a real system is tested by tests/vm/whole.py.
set -euo pipefail
in_root=${IN_ROOT:-/content/src/tooling/colab/in-root.sh} bus=${SESSION_BUS:-/content/session-bus}
udmabuf=${SOFT_UDMABUF:-/usr/local/lib/soft-udmabuf.so} here=$(dirname "$(realpath "$0")")
tree= out=
while getopts r:o: opt; do case $opt in r) tree=${OPTARG%/} ;; o) out=$OPTARG ;; *) exit 64 ;; esac; done
shift $((OPTIND - 1))
[[ -d $tree/usr && -n $out && -d ${1:-} ]] || { sed -n '2,6s/^# \{0,1\}//p' "$0" >&2; exit 64; }
mkdir -p "$out"; run=$(mktemp -d "$(realpath "$out")/run.XXXXXX"); chmod 755 "$run"
mkdir -p "$run"/{pics,bin,run/{dbus,polkit,systemd/{sessions,users,seats,machines}}}; mkdir -m 700 "$run"/{home,runtime,logs,home/.config}
cp "$1"/{hale-auth,hale-ui-demo,fake-input} "$run/bin/"; ln -s hale-auth "$run/bin/hale-askpass"
cp "$here/polkit-session.sh" "$run/session.sh"; [[ ! -e $udmabuf ]] || cp "$udmabuf" "$run/udmabuf.so"
printf '[Layout]\nLayoutList=tr\nUse=true\n' >"$run/home/.config/kxkbrc"
{ cat "$tree/etc/passwd"; echo "deniz:x:1000:1000:Deniz Kaya:/run-test/home:/bin/bash"; } >"$run/passwd"
{ sed 's/^wheel:.*/wheel:x:10:deniz/' "$tree/etc/group"; echo "deniz:x:1000:"; } >"$run/group"
echo "deniz:$(openssl passwd -6 -salt hale 'gizli şifre'):20000:0:99999:7:::" >"$run/shadow"; chmod 600 "$run/shadow"
printf 'UID=1000\nUSER=deniz\nACTIVE=1\nIS_DISPLAY=1\nSTATE=active\nREMOTE=0\nTYPE=wayland\nCLASS=user\nSEAT=seat0\nVTNR=1\nLEADER=1\n' >"$run/run/systemd/sessions/1"
printf 'NAME=deniz\nSTATE=active\nDISPLAY=1\nSESSIONS=1\nACTIVE_SESSIONS=1\nONLINE_SESSIONS=1\nSEATS=seat0\n' >"$run/run/systemd/users/1000"
printf 'IS_SEAT0=1\nACTIVE=1\nACTIVE_UID=1000\nSESSIONS=1\nUIDS=1000\n' >"$run/run/systemd/seats/seat0"
cat >"$run/system.conf" <<'END'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>system</type><listen>unix:path=/run/dbus/system_bus_socket</listen><auth>EXTERNAL</auth>
<policy context="default"><allow user="*"/><allow own="*"/><allow send_type="method_call"/><allow send_requested_reply="true" send_type="method_return"/>
<allow send_requested_reply="true" send_type="error"/><allow send_type="signal"/><allow receive_type="method_call"/><allow receive_type="method_return"/>
<allow receive_type="error"/><allow receive_type="signal"/></policy></busconfig>
END
cat >"$run/session.c" <<'END'
#include <string.h>
int sd_pid_get_session(int pid, char **out) { return (*out = strdup("1")) ? 0 : -12; }
int sd_pidfd_get_session(int fd, char **out) { return (*out = strdup("1")) ? 0 : -12; }
END
cc -shared -fPIC -nostdlib -Wl,--allow-shlib-undefined -o "$run/session.so" "$run/session.c"
cat >"$run/system.sh" <<'END'
dbus-daemon --nofork --nopidfile --config-file=/run-test/system.conf 2>/run-test/dbus.log &
until [[ -S /run/dbus/system_bus_socket ]]; do sleep 0.1; done
systemd-socket-activate --accept --inetd -l /run/polkit/agent-helper.socket /usr/lib/polkit-1/polkit-agent-helper-1 --socket-activated 2>/run-test/helper.log &
until [[ -S /run/polkit/agent-helper.socket ]]; do sleep 0.1; done; chmod 666 /run/polkit/agent-helper.socket
exec setpriv --reuid=polkitd --regid=polkitd --clear-groups env LD_PRELOAD=/run-test/session.so /usr/lib/polkit-1/polkitd --log-level=debug >/run-test/polkitd.log 2>&1
END
chown -R 1000:1000 "$run"/{home,runtime,pics,logs}
inside() {
  exec bash "$in_root" "$tree" -b "$run/run:/run" -b "$run:/run-test" -b "$run/passwd:/etc/passwd" -b "$run/group:/etc/group" -b "$run/shadow:/etc/shadow" \
    -b "$bus/usr/bin/dbus-daemon:/usr/bin/dbus-daemon" -b "$bus/usr/bin/dbus-run-session:/usr/bin/dbus-run-session" "$@"
}
inside bash /run-test/system.sh & system=$!
rc=0
timeout 240 bash -c "$(declare -f inside); in_root='$in_root' tree='$tree' run='$run' bus='$bus'; inside \"\$@\"" - \
  env HOME=/run-test/home USER=deniz XDG_RUNTIME_DIR=/run-test/runtime LANG=tr_TR.UTF-8 XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland \
  LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 \
  setpriv --reuid=1000 --regid=1000 --init-groups dbus-run-session -- bash /run-test/session.sh 2>"$run/session.log" || rc=$?
kill -QUIT $system 2>/dev/null || true  # the only signal with which proot ends all that runs in it
cp "$run"/pics/*.png "$out/" 2>/dev/null || true
if grep -arq "gizli şifre" "$run"/*.log "$run"/logs; then echo "FAILED  the password is in a log"; rc=1; fi
[[ $rc == 0 ]] && rm -rf "$run" || echo "polkit.sh: failed ($rc), the logs are in $run" >&2
exit $rc
