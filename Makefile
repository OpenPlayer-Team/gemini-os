# GEMINI-OS top-level build orchestration.
# Wraps the existing scripts/ and cargo commands. See docs/BUILD.md.

VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
TARGET := x86_64-unknown-none
ISO := build/gemini-os-$(VERSION)-x86_64.iso

.PHONY: all fmt lint test build iso qemu-bios qemu-uefi desktop-test clean verify

all: build

fmt:
	cargo fmt --all -- --check

lint:
	cargo clippy --workspace --exclude gemini-kernel --all-targets --locked -- -D warnings
	cargo clippy -p gemini-kernel --target $(TARGET) --locked -- -D warnings

test:
	cargo test --workspace --exclude gemini-kernel --locked

build:
	cargo build --locked --release -p gemini-kernel --target $(TARGET)

iso: build
	./scripts/build-iso.sh

qemu-bios: iso
	./tests/boot_qemu.sh

qemu-uefi: iso
	./tests/boot_qemu.sh uefi

desktop-test: iso
	bash ./tests/desktop_qemu.sh

verify:
	@test -f $(ISO) || (echo "missing ISO $(ISO)" && exit 1)
	@sha256sum -c build/gemini-os-$(VERSION)-x86_64.iso.sha256
	@cat build/gemini-os-$(VERSION)-x86_64.manifest.txt

clean:
	rm -rf build target