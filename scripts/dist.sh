#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."

version="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)}"
sign_identity="${APPLE_SIGN_IDENTITY:--}"
app_path="app/build/Build/Products/Release/FrameHarbor.app"
cli_path="${FRAMEHARBOR_PREBUILT_CLI:-${CARGO_TARGET_DIR:-target}/release/frameharbor}"
app_zip="dist/FrameHarbor-${version}.zip"
cli_tar="dist/frameharbor-${version}-macos-arm64.tar.gz"

[[ -d "$app_path" ]] || { echo "Missing app bundle at $app_path" >&2; exit 1; }
[[ -f "$cli_path" ]] || { echo "Missing CLI binary at $cli_path" >&2; exit 1; }

tmp_dir=$(mktemp -d)
trap 'rm -rf "$tmp_dir"' EXIT

sign_binary() {
    codesign --force --options runtime --timestamp --sign "$sign_identity" "$1"
}

sign_app_bundle() {
    local target_app="$1"

    # Sign nested binaries before the outer app bundle rather than relying on --deep.
    if [[ -d "$target_app/Contents/Helpers" ]]; then
        while IFS= read -r -d '' helper; do
            sign_binary "$helper"
        done < <(find "$target_app/Contents/Helpers" -type f -perm +111 -print0 | sort -z)
    fi

    if [[ -d "$target_app/Contents/Frameworks" ]]; then
        while IFS= read -r -d '' dylib; do
            sign_binary "$dylib"
        done < <(find "$target_app/Contents/Frameworks" -type f -name "*.dylib" -print0 | sort -z)

        while IFS= read -r -d '' framework; do
            sign_binary "$framework"
        done < <(find "$target_app/Contents/Frameworks" -maxdepth 2 -name "*.framework" -print0 | sort -z)
    fi

    if [[ -d "$target_app/Contents/XPCServices" ]]; then
        while IFS= read -r -d '' xpc; do
            sign_binary "$xpc"
        done < <(find "$target_app/Contents/XPCServices" -maxdepth 1 -name "*.xpc" -print0 | sort -z)
    fi

    sign_binary "$target_app"
    codesign --verify --deep --strict --verbose=2 "$target_app"
}

notarize_archive() {
    local archive="$1"
    local output status submission_id

    output=$(xcrun notarytool submit "$archive" \
        --key "$APPLE_NOTARY_KEY_PATH" \
        --key-id "$APPLE_NOTARY_KEY_ID" \
        --issuer "$APPLE_NOTARY_ISSUER_ID" \
        --output-format json \
        --wait)
    printf '%s\n' "$output"

    # notarytool submit --wait exits 0 even when Apple rejects the archive.
    status=$(printf '%s' "$output" | /usr/bin/plutil -extract status raw -o - - 2>/dev/null || true)
    if [[ "$status" != "Accepted" ]]; then
        submission_id=$(printf '%s' "$output" | /usr/bin/plutil -extract id raw -o - - 2>/dev/null || true)
        echo "Notarization failed for $archive (status: ${status:-unknown}, id: ${submission_id:-unknown})" >&2
        if [[ -n "$submission_id" ]]; then
            xcrun notarytool log "$submission_id" \
                --key "$APPLE_NOTARY_KEY_PATH" \
                --key-id "$APPLE_NOTARY_KEY_ID" \
                --issuer "$APPLE_NOTARY_ISSUER_ID" >&2 || true
        fi
        return 1
    fi
}

notarize_enabled=0
if [[ "$sign_identity" != "-" ]]; then
    if [[ -n "${APPLE_NOTARY_KEY_PATH:-}" && -n "${APPLE_NOTARY_KEY_ID:-}" && -n "${APPLE_NOTARY_ISSUER_ID:-}" ]]; then
        [[ -f "$APPLE_NOTARY_KEY_PATH" ]] || { echo "Notary key file not found: $APPLE_NOTARY_KEY_PATH" >&2; exit 1; }
        notarize_enabled=1
    elif [[ -n "${APPLE_NOTARY_KEY_PATH:-}${APPLE_NOTARY_KEY_ID:-}${APPLE_NOTARY_ISSUER_ID:-}" ]]; then
        echo "Warning: partial notary credentials provided; set APPLE_NOTARY_KEY_PATH, APPLE_NOTARY_KEY_ID, and APPLE_NOTARY_ISSUER_ID to enable notarization." >&2
    fi
fi

rm -rf dist && mkdir -p dist

staged_cli_dir="$tmp_dir/cli"
mkdir -p "$staged_cli_dir"
install -m 755 "$cli_path" "$staged_cli_dir/frameharbor"

if [[ "$sign_identity" != "-" ]]; then
    sign_app_bundle "$app_path"
    sign_binary "$staged_cli_dir/frameharbor"
    codesign --verify --strict --verbose=2 "$staged_cli_dir/frameharbor"
fi

ditto -c -k --norsrc --keepParent "$app_path" "$app_zip"

if [[ "$notarize_enabled" -eq 1 ]]; then
    notarize_archive "$app_zip"
    xcrun stapler staple "$app_path"
    xcrun stapler validate "$app_path"
    rm -f "$app_zip"
    ditto -c -k --norsrc --keepParent "$app_path" "$app_zip"

    # notarytool accepts zip/dmg/pkg, not tar.gz; standalone Mach-O binaries
    # cannot be stapled, so submitting the zip registers their CDHash with Apple.
    cli_zip="$tmp_dir/frameharbor-cli.zip"
    ditto -c -k --norsrc "$staged_cli_dir" "$cli_zip"
    notarize_archive "$cli_zip"
fi

tar -czf "$cli_tar" -C "$staged_cli_dir" frameharbor

(cd dist && shasum -a 256 "FrameHarbor-${version}.zip" "frameharbor-${version}-macos-arm64.tar.gz" > SHA256SUMS)
