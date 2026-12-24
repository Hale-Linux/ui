PREFIX ?= /usr
DESTDIR ?=
LIBEXEC = $(DESTDIR)$(PREFIX)/libexec/hale
CARGO ?= cargo
BRAND ?= ../brand
export CARGO_TARGET_DIR = $(CURDIR)/build/cargo

PROGRAMS = hale-approve hale-approve-screen hale-ui-demo

.PHONY: build check vm desktop install tokens pictures clean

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

# Shows it as a window and as an overlay in the KWin of the same image; needs proot, see tests/wayland/kwin.sh
desktop:
	$(CARGO) build --release --locked -p hale-ui -p hale-ui-demo --example fake-input --bin hale-ui-demo
	tests/wayland/kwin.sh -r $(TREE) -o tests/out/wayland -t tests/wayland/demo.sh \
		$(CARGO_TARGET_DIR)/release/hale-ui-demo $(CARGO_TARGET_DIR)/release/examples/fake-input

install:
	install -Dm 755 -t $(LIBEXEC) build/hale-approve build/hale-approve-screen
	install -Dm 644 -t $(DESTDIR)$(PREFIX)/lib/systemd/system crates/hale-approve/data/hale-approve.service
	install -Dm 644 crates/hale-approve/data/hale-approve.pam $(DESTDIR)$(PREFIX)/lib/pam.d/hale-approve

# Takes over the brand's tokens.
tokens:
	cp $(BRAND)/tokens.json crates/hale-ui/tokens.json

# Writes the pictures the tests draw to tests/out, for looking at them.
pictures:
	HALE_UI_OUT=$(CURDIR)/tests/out $(CARGO) test --locked --workspace --all-features

clean:
	rm -rf build tests/out
