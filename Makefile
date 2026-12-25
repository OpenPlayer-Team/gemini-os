.PHONY: fmt check build clean

fmt:
	cargo fmt --all -- --check

check:
	cargo check --target x86_64-unknown-none

build:
	./scripts/build-kernel.sh

clean:
	cargo clean
