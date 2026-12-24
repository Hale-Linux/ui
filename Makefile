PREFIX ?= /usr
DESTDIR ?=
LIBEXEC = $(DESTDIR)$(PREFIX)/libexec/hale
UNITS = $(DESTDIR)$(PREFIX)/lib/systemd/system
CARGO ?= cargo
BRAND ?= ../brand
export CARGO_TARGET_DIR = $(CURDIR)/build/cargo

PROGRAMS = hale-approve hale-approve-screen hale-greeter hale-ui-demo

.PHONY: build check vm vm-monitors vm-approve vm-login desktop install tokens pictures clean

build:
	$(CARGO) build --release --locked $(addprefix --bin ,$(PROGRAMS))
	install -d build
	cd $(CARGO_TARGET_DIR)/release && install -m 755 $(PROGRAMS) $(CURDIR)/build/

check:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --locked --workspace --all-targets --all-features -- -D warnings
	$(CARGO) test --locked --workspace --all-features
	@if [ -f $(BRAND)/tokens.json ] && ! cmp -s $(BRAND)/tokens.json crates/hale-ui/tokens.json; then \
		echo "note: $(BRAND)/tokens.json has changed, run 'make tokens'"; fi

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

# Shows it as a window and as an overlay in the KWin of the same image; needs proot, see tests/wayland/kwin.sh
desktop:
	$(CARGO) build --release --locked -p hale-ui -p hale-ui-demo --example fake-input --bin hale-ui-demo
	tests/wayland/kwin.sh -r $(TREE) -o tests/out/wayland -t tests/wayland/demo.sh \
		$(CARGO_TARGET_DIR)/release/hale-ui-demo $(CARGO_TARGET_DIR)/release/examples/fake-input

install:
	install -Dm 755 -t $(LIBEXEC) build/hale-approve build/hale-approve-screen build/hale-greeter
	install -Dm 644 -t $(UNITS) crates/hale-approve/data/hale-approve.service
	install -Dm 644 crates/hale-approve/data/hale-approve.pam $(DESTDIR)$(PREFIX)/lib/pam.d/hale-approve
	install -Dm 644 crates/hale-greeter/data/config.toml $(DESTDIR)/etc/greetd/config.toml
	install -Dm 644 crates/hale-greeter/data/greetd.conf $(UNITS)/greetd.service.d/hale.conf
	ln -sfn getty@.service $(UNITS)/autovt@.service

# Takes over the brand's tokens.
tokens:
	cp $(BRAND)/tokens.json crates/hale-ui/tokens.json

# Writes the pictures the tests draw to tests/out, for looking at them.
pictures:
	HALE_UI_OUT=$(CURDIR)/tests/out $(CARGO) test --locked --workspace --all-features

clean:
	rm -rf build tests/out
