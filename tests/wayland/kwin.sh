#!/bin/bash
# Runs a test inside KWin without a screen, from an unpacked image tree, as an ordinary user.
#
# usage: kwin.sh -r TREE [-s WIDTHxHEIGHT] [-x SCALE] [-m MONITORS] [-l LAYOUT] -o OUT -t TEST FILE...
#   -s  the size of every monitor in real pixels, -x its scale such as 1.5
#   -t  bash script for the session. It has WAYLAND_DISPLAY and the session bus, and can call:
#         shot NAME         saves the screen as OUT/NAME.png
#         input WORDS...    types and moves the mouse, see crates/hale-ui/examples/fake-input.rs
#   FILE...  programs of this machine for the test; they and fake-input are in its PATH
# Needs proot, through IN_ROOT (default /content/src/tooling/colab/in-root.sh), and on a machine without a GPU the
# library SOFT_UDMABUF (default /usr/local/lib/soft-udmabuf.so). Both come from colab/ in Hale's repository tooling,
# and so does the folder SESSION_BUS (default /content/session-bus): shot.sh fetches it when it first runs.
set -euo pipefail
die() { echo "kwin.sh: $*" >&2; exit 64; }
in_root=${IN_ROOT:-/content/src/tooling/colab/in-root.sh} bus=${SESSION_BUS:-/content/session-bus}
udmabuf=${SOFT_UDMABUF:-/usr/local/lib/soft-udmabuf.so}
tree= size=1920x1080 scale=1 monitors=1 layout=tr out= test=
while getopts r:s:x:m:l:o:t: opt; do case $opt in
  r) tree=${OPTARG%/} ;; s) [[ $OPTARG =~ ^[0-9]+x[0-9]+$ ]] || die "-s WIDTHxHEIGHT"; size=$OPTARG ;;
  x) scale=$OPTARG ;; m) monitors=$OPTARG ;; l) layout=$OPTARG ;; o) out=$OPTARG ;; t) test=$(realpath "$OPTARG") ;; *) exit 64 ;;
esac; done
shift $((OPTIND - 1))
[[ -d $tree/usr && -n $out && -f $test ]] || { sed -n '4,12s/^# \{0,1\}//p' "$0"; exit 64; }
mkdir -p "$out"; run=$(mktemp -d "$(realpath "$out")/run.XXXXXX")
mkdir -m 700 "$run/home" "$run/runtime"; mkdir -p "$run/pics" "$run/bin" "$run/home/.config"
cp "$test" "$run/test.sh"; cp "$@" "$run/bin/"; [[ ! -e $udmabuf ]] || cp "$udmabuf" "$run/udmabuf.so"
printf '[Layout]\nLayoutList=%s\nUse=true\n' "$layout" > "$run/home/.config/kxkbrc"
{ cat "$tree/etc/passwd"; echo "deniz:x:1000:1000:Deniz:/run-test/home:/bin/bash"; } > "$run/passwd"
{ cat "$tree/etc/group"; echo "deniz:x:1000:"; } > "$run/group"
cat > "$run/session.sh" <<'END'
export WAYLAND_DISPLAY=ui-0 PATH=/run-test/bin:$PATH
[[ ! -e /run-test/udmabuf.so ]] || preload="LD_PRELOAD=/run-test/udmabuf.so"
env $preload KWIN_DISABLE_VULKAN=1 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 kwin_wayland --virtual --width "$W" --height "$H" --output-count "$MONITORS" \
  --no-lockscreen --no-global-shortcuts --socket ui-0 >/run-test/kwin.log 2>&1 &
kwin=$!
for _ in $(seq 120); do [[ -S $XDG_RUNTIME_DIR/ui-0 ]] && break; sleep 0.25; done
[[ -S $XDG_RUNTIME_DIR/ui-0 ]] || { echo "KWin did not start"; tail -20 /run-test/kwin.log; exit 1; }
# KWin chooses the scale by itself when it starts, whatever it is told.
for ((i = 0; i < MONITORS; i++)); do
  [[ $SCALE == 1 ]] || QT_QPA_PLATFORM=wayland timeout 30 kscreen-doctor "output.Virtual-$i.scale.$SCALE" >>/run-test/kscreen.log 2>&1
done
shot() {
  rm -f "/run-test/pics/$1.png"
  QT_QPA_PLATFORM=wayland timeout 60 spectacle -b -n -f -o "/run-test/pics/$1.png" >>/run-test/spectacle.log 2>&1
  for _ in $(seq 60); do [[ -s /run-test/pics/$1.png ]] && return 0; sleep 0.25; done
  echo "no picture: $1"; tail -5 /run-test/spectacle.log; return 1
}
input() { fake-input "$@"; }
. /run-test/test.sh 2>&1; rc=$?
kill -0 $kwin 2>/dev/null || { echo "KWin stopped"; tail -20 /run-test/kwin.log; rc=1; }
kill $kwin; exit $rc
END
chown -R 1000:1000 "$run"
rc=0
timeout 200 bash "$in_root" "$tree" -b "$run:/run-test" -b "$run/passwd:/etc/passwd" -b "$run/group:/etc/group" \
  -b "$bus/usr/bin/dbus-daemon:/usr/bin/dbus-daemon" -b "$bus/usr/bin/dbus-run-session:/usr/bin/dbus-run-session" \
  env W="${size%x*}" H="${size#*x}" SCALE="$scale" MONITORS="$monitors" HOME=/run-test/home USER=deniz XDG_RUNTIME_DIR=/run-test/runtime LANG=tr_TR.UTF-8 \
  XDG_CURRENT_DESKTOP=KDE XDG_SESSION_TYPE=wayland LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1 \
  setpriv --reuid=1000 --regid=1000 --clear-groups dbus-run-session -- bash /run-test/session.sh 2>"$run/session.log" || rc=$?
cp "$run"/pics/*.png "$out/" 2>/dev/null || true
[[ $rc == 0 ]] && rm -rf "$run" || echo "kwin.sh: failed ($rc), the logs are in $run" >&2
exit $rc
