#!/bin/sh
# Puts the frameharbor command line tool into the app bundle. Set
# FRAMEHARBOR_PREBUILT_CLI to use an existing binary instead of building one.
set -eu

repository=$(cd "$SRCROOT/.." && pwd)
helpers="$TARGET_BUILD_DIR/$CONTENTS_FOLDER_PATH/Helpers"

if [ -n "${FRAMEHARBOR_PREBUILT_CLI:-}" ]; then
    cli=$FRAMEHARBOR_PREBUILT_CLI
else
    # Xcode's PATH has neither Homebrew nor rustup on it.
    PATH="/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:$PATH"
    cargo build --release -p frameharbor-cli --manifest-path "$repository/Cargo.toml"
    cli="${CARGO_TARGET_DIR:-$repository/target}/release/frameharbor"
fi

mkdir -p "$helpers"
install -m 755 "$cli" "$helpers/frameharbor"
codesign --force --options runtime --sign "${EXPANDED_CODE_SIGN_IDENTITY:--}" "$helpers/frameharbor"
