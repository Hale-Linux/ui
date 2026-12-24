# The session of polkit.sh: KWin, a window, hale-auth, and programs that ask polkit.
export WAYLAND_DISPLAY=ui-0 PATH=/run-test/bin:$PATH
[[ ! -e /run-test/udmabuf.so ]] || preload="LD_PRELOAD=/run-test/udmabuf.so"
env $preload KWIN_DISABLE_VULKAN=1 KWIN_WAYLAND_NO_PERMISSION_CHECKS=1 kwin_wayland --virtual --width 1366 --height 768 \
  --no-lockscreen --no-global-shortcuts --socket ui-0 >/run-test/logs/kwin.log 2>&1 & kwin=$!
bad=0
ok() { if "${@:2}"; then echo "ok      $1"; else echo "FAILED  $1"; bad=1; fi; }
until_() { for _ in $(seq 200); do "$@" >/dev/null 2>&1 && return 0; sleep 0.1; done; return 1; }
shot() { QT_QPA_PLATFORM=wayland timeout 60 spectacle -b -n -f -o "/run-test/pics/$1.png" >>/run-test/logs/spectacle.log 2>&1; until_ test -s "/run-test/pics/$1.png"; }
windows() { pgrep -fc -- "hale-auth --window"; }
one() { [[ $(windows) == 1 ]]; }
none() { [[ $(windows) == 0 ]]; }
ended() { ! kill -0 "$1" 2>/dev/null; }
# polkit answers for this process, like it does for a service that is asked by one.
ask() { pkcheck -u --action-id "$1" --process $$ >"/run-test/runtime/$2" 2>&1 & asked=$!; }
result() { until_ ended "$1"; wait "$1"; }
# g i z l i, space, ş i f r e and Enter on a Turkish keyboard, by the numbers of the keys.
right="tap 34 tap 40 tap 44 tap 38 tap 40 tap 57 tap 39 tap 40 tap 33 tap 19 tap 18 wait 300 tap 28"

ok "KWin starts" until_ test -S "$XDG_RUNTIME_DIR/ui-0"
hale-ui-demo window --page 1 --lang tr 2>/run-test/logs/demo.log &
sleep 4
HALE_AUTH_SESSION=1 hale-auth >/run-test/logs/auth.log 2>&1 & agent=$!
ok "hale-auth answers polkit" until_ grep -q "answers polkit" /run-test/logs/auth.log

ask org.freedesktop.NetworkManager.reload network; first=$asked
ok "an action of NetworkManager opens the window" until_ one
sleep 2; shot 1-network
fake-input tap 34 tap 34 wait 300 tap 28; sleep 3
shot 2-wrong
ok "a wrong password allows nothing" kill -0 $first
fake-input $right
ok "the right one allows it" result $first
ok "the window goes" until_ none

ask org.freedesktop.systemd1.reload-daemon behind; second=$asked
until_ one; sleep 1.5
hale-ui-demo window --page 2 --lang tr 2>/run-test/logs/demo2.log & other=$!
sleep 4; shot 2b-a-window-opened-behind
fake-input $right
ok "a window that opens meanwhile does not get the password" result $second
kill $other

ask org.freedesktop.NetworkManager.settings.modify.global-dns escaped; second=$asked
until_ one; sleep 1.5; fake-input tap 1
result $second; rc=$?
ok "Esc refuses" test $rc != 0
echo "        pkcheck ended with $rc and said: $(cat /run-test/runtime/escaped)"

ask org.freedesktop.policykit.exec first; first=$asked; until_ one; sleep 1.5
ask org.freedesktop.systemd1.manage-units second; second=$asked; sleep 1.5
shot 3-two-at-once
ok "two questions have one window" one
fake-input $right
ok "the first one is allowed" result $first
until_ one; sleep 1.5; shot 4-the-second
ok "the second one still waits" kill -0 $second
fake-input $right
ok "and is allowed after its own answer" result $second

hale-askpass "[sudo] password for deniz: " >/run-test/runtime/answer 2>/run-test/logs/askpass.log & asked=$!
sleep 2.5; shot 5-askpass
fake-input $right
ok "askpass ends" result $asked
ok "and gives the password to the one who asked" test "$(cat /run-test/runtime/answer)" = "gizli şifre"
ok "the agent runs on" kill -0 $agent
echo "        it needs $(sed -n 's/^Rss: *//p' /proc/$agent/smaps_rollup 2>/dev/null || true)"
kill $agent $kwin; wait $kwin 2>/dev/null
[[ $bad == 0 ]]
