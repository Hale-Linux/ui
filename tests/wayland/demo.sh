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

# The design of the person: the window follows it while it is open, the overlay never does.
look=$HOME/.config/hale/look.json
mkdir -p "${look%/*}"
printf '%s' '{"moods":{"night":{"sky":"#242138","base":"#28243D","sheet":"#2C2843","panel":"#312C4A","text":"#E6E1F7",
  "accent":"#CBA6F7","accentText":"#CBA6F7","ring":"#F5C2E7","action":"#E6E1F7"}},"radius":14,"scale":1.2}' > "$look.new"
mv "$look.new" "$look"; sleep 1
shot window-4-design
echo '{ broken' > "$look"; sleep 1
shot window-5-broken
kill $window; sleep 1
for name in design hale; do                               # the same overlay with a design and without one
  [[ $name == hale ]] && rm "$look" || echo '{"radius":20,"scale":2,"moods":{"night":{"accent":"#FF00FF"}}}' > "$look"
  hale-ui-demo overlay --lang tr & overlay=$!
  sleep 4
  shot overlay-3-$name
  input tap 1 wait 1000
  ok "the overlay is gone" gone $overlay
done
ok "an overlay always looks like Hale" cmp /run-test/pics/overlay-3-design.png /run-test/pics/overlay-3-hale.png
[[ $bad == 0 ]]
