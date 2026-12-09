PREFIX ?= $(HOME)/.local
PY ?= python3

.PHONY: build test test-rust test-qml lint install run spike-dnd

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

install: build
	install -Dm755 target/release/kurad $(PREFIX)/bin/kurad
	install -Dm755 target/release/kura $(PREFIX)/bin/kura
	install -Dm644 packaging/systemd/kurad.service $(HOME)/.config/systemd/user/kurad.service
	@echo "now: systemctl --user daemon-reload && systemctl --user enable --now kurad"

run:
	quickshell -p app/kura/shell.qml

spike-dnd:
	spike/dnd/run.sh floating
