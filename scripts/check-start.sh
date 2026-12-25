#!/bin/sh
# Starts the app that `make app` built in an iPad simulator, and fails unless it's still running after a while.
# For CI. It uses the first iPad there is.
set -eu
cd "$(dirname "$0")/.."

app=build/Build/Products/Debug-iphonesimulator/Blinkwhirl.app
id=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$app/Info.plist")
ipad=$(xcrun simctl list devices available | sed -n 's/^ *iPad.*(\([0-9A-F-]\{36\}\)).*/\1/p' | head -1)

xcrun simctl bootstatus "$ipad" -b
xcrun simctl install "$ipad" "$app"
pid=$(xcrun simctl launch "$ipad" "$id" | sed 's/.*: //')
sleep 8
kill -0 "$pid" || { echo "The app stopped by itself." >&2; exit 1; }
echo "The app started and is still running."
