# Xcode, even where the command line tools are the default.
export DEVELOPER_DIR ?= $(firstword $(wildcard /Applications/Xcode.app /Applications/Xcode_27.3.app))/Contents/Developer
# rustup's cargo, which has the targets for iOS, before Homebrew's.
export PATH := $(HOME)/.cargo/bin:/opt/homebrew/opt/rustup/bin:$(PATH)

.PHONY: check fix core project app

check: ## Format, lint and tests of the Rust core
	cargo fmt --check
	cargo clippy --quiet --all-targets --locked
	cargo test --quiet --package circuits-core --locked

fix:
	cargo fmt

core: ## The Rust core for devices and the simulator
	scripts/build-core.sh

project: core
	cd ios && xcodegen generate --quiet

app: ## Builds the app for the simulator
	scripts/build-core.sh sim
	cd ios && xcodegen generate --quiet
	xcodebuild -quiet -project ios/Circuits.xcodeproj -scheme Circuits -configuration Debug \
		-destination 'generic/platform=iOS Simulator' -derivedDataPath build ARCHS=arm64 build
