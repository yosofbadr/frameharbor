#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."

version="${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)}"
sign_identity="${APPLE_SIGN_IDENTITY:--}"
app_path="app/build/Build/Products/Release/FrameHarbor.app"
cli_path="${FRAMEHARBOR_PREBUILT_CLI:-${CARGO_TARGET_DIR:-target}/release/frameharbor}"
app_zip="dist/FrameHarbor-${version}.zip"
app_dmg="dist/FrameHarbor-${version}.dmg"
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

        local sparkle_fw="$target_app/Contents/Frameworks/Sparkle.framework"
        if [[ -d "$sparkle_fw" ]]; then
            # Sign Sparkle 2 nested components in strict inside-out order for hardened runtime.
            local component
            for component in \
                "$sparkle_fw/Versions/B/XPCServices/Installer.xpc" \
                "$sparkle_fw/Versions/B/XPCServices/Downloader.xpc" \
                "$sparkle_fw/Versions/B/Updater.app" \
                "$sparkle_fw/Versions/B/Autoupdate" \
                "$sparkle_fw"; do
                if [[ -e "$component" ]]; then
                    sign_binary "$component"
                fi
            done
        fi

        while IFS= read -r -d '' framework; do
            [[ "$framework" == "$sparkle_fw" ]] && continue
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

dmg_stage="$tmp_dir/dmg"
mkdir -p "$dmg_stage"
ditto "$app_path" "$dmg_stage/FrameHarbor.app"
ln -s /Applications "$dmg_stage/Applications"
hdiutil create -volname "FrameHarbor" -srcfolder "$dmg_stage" -ov -format UDZO "$app_dmg"

if [[ "$sign_identity" != "-" ]]; then
    codesign --force --timestamp --sign "$sign_identity" "$app_dmg"
    codesign --verify --verbose=2 "$app_dmg"
fi

if [[ "$notarize_enabled" -eq 1 ]]; then
    notarize_archive "$app_dmg"
    xcrun stapler staple "$app_dmg"
    xcrun stapler validate "$app_dmg"
fi

sign_update_bin="${SPARKLE_SIGN_UPDATE:-}"
if [[ -z "$sign_update_bin" ]]; then
    sign_update_bin="$(command -v sign_update || true)"
fi

if [[ -n "${SPARKLE_PRIVATE_KEY:-}" && -n "$sign_update_bin" && -x "$sign_update_bin" ]]; then
    sparkle_sig="$(printf '%s' "$SPARKLE_PRIVATE_KEY" | "$sign_update_bin" -p --ed-key-file - "$app_zip")"
    sparkle_sig="${sparkle_sig%$'\r'}"
    if [[ -z "$sparkle_sig" ]]; then
        echo "Failed to generate Sparkle EdDSA signature for $app_zip" >&2
        exit 1
    fi

    build_version="$(/usr/bin/plutil -extract CFBundleVersion raw "$app_path/Contents/Info.plist")"
    zip_len="$(stat -f%z "$app_zip")"
    pub_date="$(LC_ALL=C date -u "+%a, %d %b %Y %H:%M:%S +0000")"

    cat > dist/appcast.xml <<EOF
<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel>
    <title>FrameHarbor</title>
    <link>https://github.com/yosofbadr/frameharbor/releases</link>
    <description>Most recent changes with links to updates.</description>
    <language>en</language>
    <item>
      <title>Version ${version}</title>
      <pubDate>${pub_date}</pubDate>
      <sparkle:version>${build_version}</sparkle:version>
      <sparkle:shortVersionString>${version}</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>26.0</sparkle:minimumSystemVersion>
      <enclosure url="https://github.com/yosofbadr/frameharbor/releases/download/v${version}/FrameHarbor-${version}.zip" sparkle:edSignature="${sparkle_sig}" length="${zip_len}" type="application/octet-stream"/>
    </item>
  </channel>
</rss>
EOF
elif [[ -n "${SPARKLE_PRIVATE_KEY:-}" ]]; then
    echo "Warning: SPARKLE_PRIVATE_KEY is set, but sign_update was not found; skipping appcast.xml generation." >&2
fi

checksum_files=(
    "FrameHarbor-${version}.zip"
    "FrameHarbor-${version}.dmg"
    "frameharbor-${version}-macos-arm64.tar.gz"
)
if [[ -f "dist/appcast.xml" ]]; then
    checksum_files+=("appcast.xml")
fi

(cd dist && shasum -a 256 "${checksum_files[@]}" > SHA256SUMS)
