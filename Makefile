PREFIX ?= $(HOME)/.local
PY ?= python3

.PHONY: build test test-rust test-qml lint install run spike-dnd screenshots

build:
	cargo build --release

test: test-rust test-qml

test-rust:
	cargo test --workspace

# Needs PySide6 (pip install PySide6-Essentials); runs headless.
test-qml:
	QT_QPA_PLATFORM=offscreen $(PY) app/tests/run_qml_tests.py

lint:
	cargo fmt --all --check
	cargo clippy --workspace --all-targets -- -D warnings

# Dev install into ~/.local (no auto-update). For daily use install the
# pacman package instead: cd packaging/arch && makepkg -si
install: build
	install -Dm755 target/release/kurad $(PREFIX)/bin/kurad
	install -Dm755 target/release/kura $(PREFIX)/bin/kura
	install -dm755 $(HOME)/.config/systemd/user
	sed 's|^ExecStart=/usr/bin/kurad|ExecStart=$(PREFIX)/bin/kurad|' packaging/systemd/kurad.service > $(HOME)/.config/systemd/user/kurad.service
	install -Dm644 packaging/systemd/kurad.socket $(HOME)/.config/systemd/user/kurad.socket
	@echo "now: systemctl --user daemon-reload && systemctl --user enable --now kurad.socket"

run:
	KURA_QML_DIR=app/kura cargo run -q -p kura-cli -- ui

spike-dnd:
	spike/dnd/run.sh floating

# Re-render docs/screenshots from the real QML on a fake kurad (needs PySide6).
screenshots:
	QT_QPA_PLATFORM=offscreen $(PY) app/tests/screenshot.py docs/screenshots
