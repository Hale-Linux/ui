PREFIX ?= /usr
DESTDIR ?=
LIBEXEC = $(DESTDIR)$(PREFIX)/libexec/hale
UNITS = $(DESTDIR)$(PREFIX)/lib/systemd/system
CARGO ?= cargo
BRAND ?= ../brand
export CARGO_TARGET_DIR = $(CURDIR)/build/cargo

PROGRAMS = hale-approve hale-approve-screen hale-auth hale-greeter hale-ui-demo

.PHONY: build check vm vm-monitors vm-approve vm-core vm-kwin vm-login vm-whole desktop install tokens pictures clean

build:
	$(CARGO) build --release --locked $(addprefix --bin ,$(PROGRAMS))
	install -d build
	cd $(CARGO_TARGET_DIR)/release && install -m 755 $(PROGRAMS) $(CURDIR)/build/

check:
	@# Only when the brand lies beside this repository. With old colours a screen no longer fits the rest of Hale.
	@if [ -f $(BRAND)/tokens.json ] && ! cmp -s $(BRAND)/tokens.json crates/hale-ui/tokens.json; then \
		echo "crates/hale-ui/tokens.json is not the file in $(BRAND) any more: run 'make tokens'"; exit 1; fi
	$(CARGO) fmt --all --check
	$(CARGO) clippy --locked --workspace --all-targets --all-features -- -D warnings
	$(CARGO) test --locked --workspace --all-features
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc --locked --workspace --all-features --no-deps

# Shows the demo on a real kernel in QEMU: make vm TREE=/path/to/an/unpacked/image
vm: build
	cd tests/vm && python3 demo.py --tree $(TREE) --program $(CURDIR)/build/hale-ui-demo --out $(CURDIR)/tests/out/vm

# Two monitors, page flips, plugging in and out, saving power, other terminals: make vm-monitors TREE=…
vm-monitors: build
	$(CARGO) build --release --locked -p hale-ui --example grab
	cd tests/vm && python3 monitors.py --tree $(TREE) --program $(CURDIR)/build/hale-ui-demo \
		--grab $(CARGO_TARGET_DIR)/release/examples/grab --out $(CURDIR)/tests/out/monitors

# Runs the installed approval screen on that kernel, with systemd, logind and PAM: make vm-approve TREE=…
vm-approve: build
	$(CARGO) build --release --locked -p hale-approve --examples
	rm -rf build/root && $(MAKE) install DESTDIR=$(CURDIR)/build/root
	cd tests/vm && python3 approve.py --tree $(TREE) --installed $(CURDIR)/build/root \
		--examples $(CARGO_TARGET_DIR)/release/examples --demo $(CURDIR)/build/hale-ui-demo --out $(CURDIR)/tests/out/approve-vm

# Runs the installed login screen with greetd, PAM, logind and polkit: make vm-login TREE=…
vm-login: build
	$(CARGO) build --release --locked -p hale-greeter --examples
	rm -rf build/root && $(MAKE) install DESTDIR=$(CURDIR)/build/root
	cd tests/vm && python3 login.py --tree $(TREE) --installed $(CURDIR)/build/root \
		--examples $(CARGO_TARGET_DIR)/release/examples --out $(CURDIR)/tests/out/login-vm

# Boots the whole tree: from the login screen to KWin, passwords for polkit and sudo, and back: make vm-whole TREE=…
vm-whole: build
	rm -rf build/root && $(MAKE) install DESTDIR=$(CURDIR)/build/root
	cd tests/vm && python3 whole.py --tree $(TREE) --installed $(CURDIR)/build/root --size 1280x800 \
		--demo $(CURDIR)/build/hale-ui-demo --out $(CURDIR)/tests/out/whole-vm

# The same with the real system service: CORE is the DESTDIR of a make install in core.
vm-core: build
	rm -rf build/root && $(MAKE) install DESTDIR=$(CURDIR)/build/root
	cd tests/vm && python3 core.py --core $(CORE) --tree $(TREE) --installed $(CURDIR)/build/root \
		--demo $(CURDIR)/build/hale-ui-demo --out $(CURDIR)/tests/out/core

# Boots the whole tree with KWin in a session and opens the approval screen above it: make vm-kwin TREE=…
vm-kwin: build
	$(CARGO) build --release --locked -p hale-approve --examples
	rm -rf build/root && $(MAKE) install DESTDIR=$(CURDIR)/build/root
	cd tests/vm && python3 kwin.py --tree $(TREE) --installed $(CURDIR)/build/root \
		--examples $(CARGO_TARGET_DIR)/release/examples --demo $(CURDIR)/build/hale-ui-demo --out $(CURDIR)/tests/out/kwin

# Shows it as a window and as an overlay in the KWin of the same image; needs proot, see tests/wayland/kwin.sh
desktop:
	$(CARGO) build --release --locked -p hale-ui -p hale-ui-demo --example fake-input --bin hale-ui-demo
	tests/wayland/kwin.sh -r $(TREE) -o tests/out/wayland -t tests/wayland/demo.sh \
		$(CARGO_TARGET_DIR)/release/hale-ui-demo $(CARGO_TARGET_DIR)/release/examples/fake-input
	tests/wayland/kwin.sh -r $(TREE) -s 2560x1440 -x 1.5 -o tests/out/wayland/scaled -t tests/wayland/demo.sh \
		$(CARGO_TARGET_DIR)/release/hale-ui-demo $(CARGO_TARGET_DIR)/release/examples/fake-input
	tests/wayland/kwin.sh -r $(TREE) -m 2 -s 1280x800 -o tests/out/wayland -t tests/wayland/monitors.sh \
		$(CARGO_TARGET_DIR)/release/hale-ui-demo $(CARGO_TARGET_DIR)/release/examples/fake-input

install:
	install -Dm 755 -t $(LIBEXEC) build/hale-approve build/hale-approve-screen build/hale-greeter build/hale-auth
	ln -sfn hale-auth $(LIBEXEC)/hale-askpass
	install -Dm 644 -t $(UNITS) crates/hale-approve/data/hale-approve.service
	install -Dm 644 crates/hale-approve/data/hale-approve.pam $(DESTDIR)$(PREFIX)/lib/pam.d/hale-approve
	install -Dm 644 crates/hale-greeter/data/config.toml $(DESTDIR)/etc/greetd/config.toml
	install -Dm 644 crates/hale-greeter/data/greetd.conf $(UNITS)/greetd.service.d/hale.conf
	install -Dm 644 crates/hale-greeter/data/plasmalogin.conf $(UNITS)/plasmalogin.service.d/hale.conf
	ln -sfn getty@.service $(UNITS)/autovt@.service
	install -Dm 644 crates/hale-greeter/data/tmpfiles.conf $(DESTDIR)$(PREFIX)/lib/tmpfiles.d/hale-greeter.conf
	install -Dm 644 -t $(DESTDIR)$(PREFIX)/lib/systemd/user crates/hale-auth/data/hale-auth.service crates/hale-auth/data/hale-auth-spare.service
	install -Dm 644 crates/hale-auth/data/plasma-polkit-agent.conf \
		$(DESTDIR)$(PREFIX)/lib/systemd/user/plasma-polkit-agent.service.d/50-hale.conf
	install -Dm 644 crates/hale-auth/data/askpass.sh $(DESTDIR)/etc/xdg/plasma-workspace/env/zz-hale-askpass.sh

# Takes over the brand's tokens.
tokens:
	cp $(BRAND)/tokens.json crates/hale-ui/tokens.json

# Writes the pictures the tests draw to tests/out, for looking at them.
pictures:
	HALE_UI_OUT=$(CURDIR)/tests/out $(CARGO) test --locked --workspace --all-features

clean:
	rm -rf build tests/out
