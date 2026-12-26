set shell := ["bash", "-euo", "pipefail", "-c"]

version := `sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml`

# Lists the recipes.
default:
    @just --list

# Installs what a fresh clone needs. Needs Homebrew, Xcode, Rust and Node.
setup:
    brew install xcodegen
    cd raycast && npm ci

# Builds the app and opens it.
dev: app
    open app/build/Build/Products/Release/FrameHarbor.app

# Every check CI runs.
check: rust mhl app-test raycast

# Formatting, lints and tests for the engine and the CLI.
rust:
    cargo fmt --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace

# Tests that mount disk images under /Volumes. Slow, and macOS only.
volumes:
    cargo test -p frameharbor-cli --test volumes -- --ignored --test-threads=1

# Copies 1.5 GB to one and two destinations and compares with cp.
bench:
    cargo run --release -p frameharbor-cli --example bench

# Installs the CLI to ~/.cargo/bin.
install:
    cargo install --path crates/cli --locked

# Generates the Xcode project.
project:
    cd app && xcodegen generate --quiet

# Builds FrameHarbor.app into app/build.
app: project
    xcodebuild -project app/FrameHarbor.xcodeproj -scheme FrameHarbor -configuration Release \
        -derivedDataPath app/build -quiet build
    @echo "app/build/Build/Products/Release/FrameHarbor.app"

# Runs the Mac app tests.
app-test: project
    xcodebuild -project app/FrameHarbor.xcodeproj -scheme FrameHarbor \
        -derivedDataPath app/build -quiet test

# Packs the app and the CLI into dist/, the files a release carries.
dist: app
    rm -rf dist && mkdir dist
    ditto -c -k --norsrc --keepParent app/build/Build/Products/Release/FrameHarbor.app dist/FrameHarbor-{{version}}.zip
    tar -czf dist/frameharbor-{{version}}-macos-arm64.tar.gz -C target/release frameharbor
    cd dist && shasum -a 256 * > SHA256SUMS

# Types, tests, lint and build for the Raycast extension.
raycast:
    cd raycast && npm ci --silent && npx tsc --noEmit && npm test && npm run lint && npm run build

# Runs the Raycast extension in Raycast's development mode.
raycast-dev:
    cd raycast && npm run dev

# Mounts a fake camera card. See the script for options.
card *args:
    swift scripts/make-card.swift {{args}}

# Redraws the app and extension icons.
icon:
    swift scripts/make-icon.swift

# Checks our ASC MHL output with the ASC's reference tool. Needs uv.
mhl:
    cargo build -p frameharbor-cli
    scripts/check-mhl.sh target/debug/frameharbor

# Calls our MCP server with the MCP Inspector. Needs npx and the network.
mcp *args="--method tools/list --strict":
    cargo build -p frameharbor-cli
    npx -y @modelcontextprotocol/inspector@2.20.0 --cli target/debug/frameharbor mcp {{args}}
