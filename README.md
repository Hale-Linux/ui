# ui

What Hale draws itself, outside of Plasma:

* `crates/hale-ui`: the toolkit behind the installer, the login screen, the password prompt and the
  approval screen. One software renderer, three places to show it: straight on the display (KMS), on a
  Wayland desktop, or in memory for tests. No GPU, no Qt, no GTK.
* `crates/hale-approve`: the root service with the bronze approval screen (contract 3.4 in `core`). When Memo asks for
  another assistant, the screen names both.
* `crates/hale-greeter`: the login screen, for greetd.
* `crates/hale-auth`: the window that asks for the password when a program wants to change the system.
* `crates/hale-told`: what PAM asks and tells, in the words of both.
* `crates/hale-ui-demo`: every component on one screen, for looking at and for tests in a virtual machine.

## Building

    make build      # into build/
    make check      # formatting, lints, tests; needs no root, no display
    make pictures   # the same tests, and keeps what they draw in tests/out
    make vm TREE=…  # the display back end on a real kernel in QEMU, without KVM; TREE is an unpacked image
    make vm-monitors TREE=…  # two monitors, plugging in and out, saving power, other terminals
    make vm-approve TREE=…   # the installed approval screen with systemd, logind and PAM
    make vm-login TREE=…     # the login screen with greetd, logind and PAM: keyboards, crashes, the spare one
    make vm-whole TREE=…     # login screen, KWin and password window in the whole tree: PAM, polkit, sudo
    make vm-core TREE=… CORE=…  # the same with the real haled; CORE is the DESTDIR of its make install
    make vm-kwin TREE=…      # the approval screen above KWin: the whole tree boots, and the desktop comes back
    make desktop TREE=…  # the Wayland back end in that image's own KWin, without a screen
    make install DESTDIR=…

Needs Rust 1.90 and the headers of libinput, libseat, libudev, libxkbcommon and PAM.

Tests compare what they draw with the pictures in `tests/pictures` of each crate. After a wanted change
`HALE_UI_ACCEPT=1 make check` takes over the new ones; look at them before committing.

`tests/vm` can be used for other programs too: `initramfs.py` packs programs from an image tree into an
initramfs with everything they need, with systemd and SELinux if wanted, or boots the whole tree;
`machine.py` starts it, types, moves the mouse, takes pictures and runs commands inside.

## The approval screen and the rest of the system

* `HandleSecureAttentionKey=ignore` in `logind.conf` keeps logind from showing the login screen at the same
  four keys. Without it the screen opens as well, and still leads back to the desktop, but both flash by.
* Only keyboards count that root alone may write to. udev lends some keyboards to the person at the computer
  because they look like a game controller; a rule that takes the tag `uaccess` from everything with
  `ID_INPUT_KEYBOARD` makes them count again.
* Keyboards over Bluetooth count as long as `/dev/uhid` belongs to root alone, as it does unless somebody
  changes it: the Bluetooth service makes them there. What programs make through `/dev/uinput` never counts.
* While the screen is open, terminals cannot be switched. The service lifts that lock whatever becomes of the
  screen, and `ExecStopPost` of its unit when both are gone.
* A program that keeps the monitors to itself is ended, and the screen says which one it was. With
  `/sys/kernel/debug` mounted it is the right one; without it, everybody who has the display device open is
  meant, except the services of the system and the window managers of logind's sessions.

## The login screen

greetd starts `hale-greeter` as its own user, without any rights. One process keeps the screen alive, the
screen itself is a second one: it draws through logind's session, and stays with its last picture until the
desktop has drawn. PAM decides who gets in; the password goes to greetd's socket and nowhere else.

Whoever has a picture sees it inside the ring beside the password: `/var/lib/AccountsService/icons/NAME`,
or `~/.face.icon` where that can be read. Only PNG and JPEG of a sensible size are opened, and what cannot
be read is as good as no picture.

While the desktop starts, the ring and its line become the sign of Hale on an even sky, in the size, place and
colours with which the start screen of the theme begins (`splash/Splash.qml` in `theme`): one takes over from
the other without a jump. Whether that desktop is light is in `/var/lib/hale/mood/NAME` (`night`, `day` or
`auto`), because nobody can look into a home from here; without the file it is taken to be dark.

Nobody may ever be locked out. When the screen falls three times in a row, finds no display or draws nothing
for 90 seconds, greetd ends and systemd starts `plasmalogin.service`, KDE's login screen. When
that one fails as well, the first terminal offers a login in text. `greetd.service.d/hale.conf` and
`plasmalogin.service.d/hale.conf` say so; both programs have to be in the image, and greetd is the one that
`display-manager.service` points to. The next start of the computer begins with Hale's screen again.

## Windows in the design of a person

A window made with `wayland::run` and `Surface::Window` follows `~/.config/hale/look.json`, which `hale-design`
writes, and changes with it while it is open. The program does nothing for that. The kernel tells when the file
changes (inotify), nobody asks for it again and again.

* The colours of night and day, the radius of corners and the times of motion are taken over; all times 0 means
  that nothing moves. `scale` enlarges the whole page, as far as the smallest size of the window still fits.
* The families in `fonts` stand in for the fonts of Hale, once `fc-list` of fontconfig has found them. What a
  font lacks comes from the one it replaces.
* A file that is missing or broken means Hale's own design, and a single value that makes no sense the one of
  the tokens. Numbers are brought into their limits. Colours are moved until words have a contrast of 4.5.
* `Env::palette` has the colours in use. `Mood::palette` and `tokens` always are Hale's own.
* `Stage::follow` gives a test the text of a `look.json`, `Stage::follow_mono` wide letters, and
  `Stage::broken` names the texts whose room is too narrow for a word.

The approval screen, the login screen, the installer and the password window never read the file, and the
colours of an approval never change: programs of the person can write that file, and what asks for a decision
or a password must not look the way they want.

## The password window

`hale-auth.service` runs in every session and answers polkit, in place of KDE's agent, which is skipped as
long as `hale-auth` is there (`plasma-polkit-agent.service.d/50-hale.conf`) and takes over when it keeps
falling (`hale-auth-spare.service`). For each question it starts itself once more to show the window. Only
that short-lived process sees the password and hands it to polkit's own helper, which asks PAM. As
`hale-askpass` the same window answers `sudo -A` and `ssh`.

## Using the toolkit

    [dependencies]
    hale-ui = { git = "https://github.com/Hale-Linux/ui" }

`cargo doc -p hale-ui --open` has the guide and an example. In short: a program is a type with a
`view` that returns a page and an `update` that changes its state.

Every text is written in Turkish and in English. `Lang::detect` decides by the same rule as `internal/text` in
`core`, also about `LANGUAGE`, where KDE's settings write the language that somebody chose: a change to one belongs
in both. A program that speaks more languages hands over a `Tongue`, the English texts with their translations;
texts nobody translated stay English, and tests can ask for them.
`night_sky_around` and `day_sky_around` paint the sky of the wallpapers with its ring where a page needs it.
The feature `portrait` reads pictures that come from people.

Colours, sizes and times are generated from `crates/hale-ui/tokens.json`, a copy of the file in `brand`;
`make tokens` takes over a new version, and `make check` fails while a `brand` beside this repository has another
one. The embedded fonts are subsets of Inter, Schibsted Grotesk and JetBrains Mono (SIL Open Font License, see
`crates/hale-ui/fonts`), made by `scripts/fonts.sh`.

## Licence

GPL-3.0-or-later, see `LICENSE`. The fonts keep their own licence, see `crates/hale-ui/fonts`.
