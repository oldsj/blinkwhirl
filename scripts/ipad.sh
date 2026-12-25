#!/bin/sh
# Builds the app for a real iPad.
#   scripts/ipad.sh archive     build and check an unsigned archive. Sends nothing
#   scripts/ipad.sh testflight  the same, then let Apple sign it and upload it to TestFlight
#   scripts/ipad.sh install     build, sign and install on the iPad that is plugged in
#
# The team and the bundle ID come from ios/Config/Local.xcconfig. `testflight` also needs an App Store Connect API
# key: ASC_KEY_ID and ASC_ISSUER_ID in the environment, and AuthKey_<ID>.p8 in ~/.appstoreconnect/private_keys. The
# bundle ID and the app must exist at Apple first. `install` registers the iPad and the bundle ID with the team.
set -eu
cd "$(dirname "$0")/.."
# The export copies with rsync, and Homebrew's breaks it.
PATH=/usr/bin:/bin:$PATH
export PATH
stop() { echo "$1" >&2; exit 1; }

action=${1:-}
case $action in archive | testflight | install) ;; *) stop "usage: scripts/ipad.sh archive|testflight|install" ;; esac
set -- -project ios/Blinkwhirl.xcodeproj -scheme Blinkwhirl -configuration Release -derivedDataPath build -jobs 4

scripts/build-core.sh
PATH="$PATH:/opt/homebrew/bin" xcodegen generate --quiet --spec ios/project.yml

setting() { xcodebuild "$@" -showBuildSettings 2>/dev/null; }
settings=$(setting "$@")
value() { echo "$settings" | sed -n "s/^ *$1 = //p" | head -1; }
team=$(value DEVELOPMENT_TEAM)
id=$(value PRODUCT_BUNDLE_IDENTIFIER)
if [ "$action" != archive ]; then
  [ -n "$team" ] || stop "DEVELOPMENT_TEAM is missing in ios/Config/Local.xcconfig."
  case $id in "" | org.example.*) stop "BUNDLE_ID is missing in ios/Config/Local.xcconfig." ;; esac
fi

# The time in UTC, so that it always goes up.
build=$(date -u +%Y%m%d%H%M)

if [ "$action" = install ]; then
  xcodebuild -quiet build "$@" -destination 'generic/platform=iOS' -allowProvisioningUpdates \
    -allowProvisioningDeviceRegistration CURRENT_PROJECT_VERSION="$build"
  xcrun devicectl device install app --device "${IPAD:?Set IPAD to the name that xcrun devicectl list devices shows}" \
    build/Build/Products/Release-iphoneos/Blinkwhirl.app
  exit
fi

archive=build/Blinkwhirl.xcarchive
app=$archive/Products/Applications/Blinkwhirl.app
rm -rf "$archive"
# Unsigned, because signing an archive needs a registered iPad. The export signs it for the App Store.
xcodebuild -quiet archive "$@" -destination 'generic/platform=iOS' -archivePath "$archive" \
  CURRENT_PROJECT_VERSION="$build" CODE_SIGN_STYLE=Manual CODE_SIGNING_ALLOWED=NO
key() { plutil -extract "$1" raw "$app/Info.plist" 2>/dev/null || true; }
[ "$(key CFBundleVersion)" = "$build" ] || stop "The build number is wrong."
[ "$(key ITSAppUsesNonExemptEncryption)" = false ] || stop "The encryption question isn't answered."
[ -n "$(key NSBluetoothAlwaysUsageDescription)" ] || stop "It doesn't say why it uses Bluetooth."
plutil -p "$app/Info.plist" | grep -q AppIcon || stop "There is no icon."
[ -f "$app/PrivacyInfo.xcprivacy" ] || stop "There is no privacy manifest."
codesign --force --sign - "$app"
echo "ok    build $build in $archive"
[ "$action" = testflight ] || exit 0

[ -z "$(git status --porcelain)" ] || stop "There are uncommitted changes."
git fetch --quiet origin main
git merge-base --is-ancestor HEAD origin/main || stop "This commit isn't on main."
file=$HOME/.appstoreconnect/private_keys/AuthKey_${ASC_KEY_ID:?}.p8
[ -f "$file" ] || stop "The key file for ASC_KEY_ID isn't there."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
plutil -create xml1 "$work/options.plist"
option() { plutil -insert "$1" "$2" "$3" "$work/options.plist"; }
option method -string app-store-connect
option destination -string upload
option signingStyle -string automatic
option teamID -string "$team"
# This build can never go to outside testers or the store.
option testFlightInternalTestingOnly -bool YES
option manageAppVersionAndBuildNumber -bool NO
xcodebuild -quiet -exportArchive -archivePath "$archive" -exportPath "$work/export" \
  -exportOptionsPlist "$work/options.plist" -allowProvisioningUpdates -authenticationKeyPath "$file" \
  -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "${ASC_ISSUER_ID:?}"
echo "ok    uploaded build $build. Apple sends an email when it's ready."
