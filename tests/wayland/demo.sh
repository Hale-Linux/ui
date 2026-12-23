# The demo as a window and as an overlay in a KWin; runs through kwin.sh.
bad=0
ok() { if "${@:2}"; then echo "ok      $1"; else echo "FAILED  $1"; bad=1; fi; }
gone() { ! kill -0 "$1" 2>/dev/null; }

hale-ui-demo window --page 1 --lang tr & window=$!
sleep 4
shot window-1-open
input tap 15 wait 200                                     # Tab: the first field
input down 29 tap 30 up 29 wait 100                       # Ctrl+A
input down 42 tap 35 up 42 tap 30 tap 38 tap 18 wait 100  # Hale
input tap 57 tap 39 tap 23 tap 40 wait 500                # space and ş ı i
input move 700 500 wait 300
shot window-2-typed
ok "the window stays" kill -0 $window

hale-ui-demo overlay --lang tr & overlay=$!
sleep 4
shot overlay-1-open
input tap 35 tap 30 tap 38 wait 200 tap 58 wait 400       # hal, caps lock
shot overlay-2-typed
input tap 58 tap 1 wait 1000                              # Esc
ok "Esc ends the overlay" gone $overlay
wait $overlay; ok "the overlay ended with 1" test $? = 1
hale-ui-demo overlay --lang tr & overlay=$!
sleep 3
input tap 35 tap 30 tap 38 tap 18 tap 28 wait 1000        # hale and Enter, all at once
ok "Enter ends the overlay" gone $overlay
wait $overlay; ok "every key arrived" test $? = 0

ok "the window is still there" kill -0 $window
input move 640 400 click wait 200 tap 62 wait 600         # F4: the other language
shot window-3-english
kill $window
[[ $bad == 0 ]]
