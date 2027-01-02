#!/bin/bash
set -euo pipefail

cd "$(dirname "$0")/.."

sign_identity="${APPLE_SIGN_IDENTITY:--}"
xcodebuild_args=(
    -project app/FrameHarbor.xcodeproj
    -scheme FrameHarbor
    -configuration Release
    -derivedDataPath app/build
    -quiet
    "CODE_SIGN_IDENTITY=${sign_identity}"
)

if [[ -n "${APPLE_TEAM_ID:-}" ]]; then
    xcodebuild_args+=("DEVELOPMENT_TEAM=${APPLE_TEAM_ID}")
fi

if [[ "$sign_identity" != "-" ]]; then
    xcodebuild_args+=("OTHER_CODE_SIGN_FLAGS=--timestamp")
fi

xcodebuild "${xcodebuild_args[@]}" build
echo "app/build/Build/Products/Release/FrameHarbor.app"
