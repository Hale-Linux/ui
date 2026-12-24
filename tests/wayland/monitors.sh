# An overlay when its monitor goes away, as it does whenever another terminal was in front; runs through
# kwin.sh with two monitors.
bad=0
ok() { if "${@:2}"; then echo "ok      $1"; else echo "FAILED  $1"; bad=1; fi; }
monitor() { QT_QPA_PLATFORM=wayland timeout 20 kscreen-doctor "output.$1" >>/run-test/kscreen.log 2>&1; }

QT_QPA_PLATFORM=wayland timeout 20 kscreen-doctor -o | sed 's/\x1b\[[0-9;]*m//g' | grep Output:
hale-ui-demo overlay --lang tr & overlay=$!
sleep 3
input tap 35 tap 30 wait 300                              # ha
shot monitors-1-both
for m in Virtual-0 Virtual-1; do
  monitor $m.disable; sleep 2
  ok "the overlay survives when $m goes" kill -0 $overlay
  shot monitors-2-without-$m
  monitor $m.enable; sleep 2
done
input tap 38 tap 18 wait 300                              # le
shot monitors-3-back
input tap 28 wait 1000                                    # Enter
wait $overlay; ok "and still knows what was typed before" test $? = 0
[[ $bad == 0 ]]
