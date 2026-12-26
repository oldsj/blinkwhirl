#!/bin/sh
# Builds the app for the simulator, starts it there, and fails unless it's still running after a while. Signs nothing for
# a device and sends nothing. Takes the first simulator of the newest iOS whose name starts with SIMULATOR (README.md),
# and shuts it down at the end.
set -eu
cd "$(dirname "$0")/../.."
# shellcheck source=common.sh
. .template/ios/common.sh

# One simulator at a time, and never one that somebody else is using.
none_running() {
  ! xcrun simctl list devices booted | grep -q '(Booted)' || stop "A simulator is already running. Try again when it's shut down."
}
none_running

generate sim
read_settings Debug
lowest=$(value IPHONEOS_DEPLOYMENT_TARGET) sdk=$(value SDK_VERSION)
[ "$(printf '%s\n' "$lowest" "$sdk" | sort -V | head -1)" = "$lowest" ] ||
  stop "The app needs iOS $lowest, and this Xcode only has $sdk. Use a newer Xcode, or lower deploymentTarget in project.yml."
xcode Debug -quiet build -destination 'generic/platform=iOS Simulator' ARCHS=arm64

app=build/Build/Products/Debug-iphonesimulator/$product
id=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$app/Info.plist")
simulator=$(xcrun simctl list devices available -j | jq -r --arg name "$SIMULATOR" '
  [.devices | to_entries[] | select(.key | test("SimRuntime\\.iOS-"))
    | (.key | [scan("[0-9]+") | tonumber]) as $version | .value[] | select(.name | startswith($name)) | {$version, udid}]
  | (map(.version) | max) as $newest | map(select(.version == $newest))[0].udid // ""')
[ -n "$simulator" ] || stop "There is no simulator whose name starts with $SIMULATOR."

none_running
trap 'xcrun simctl shutdown "$simulator" 2>/dev/null || true' EXIT
xcrun simctl bootstatus "$simulator" -b
xcrun simctl install "$simulator" "$app"
pid=$(xcrun simctl launch "$simulator" "$id" | sed 's/.*: //')
sleep 8
kill -0 "$pid" || stop "The app stopped by itself."
echo "The app started and is still running."
