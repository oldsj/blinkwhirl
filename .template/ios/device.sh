#!/bin/sh
# Builds the app for a real iPhone or iPad.
#   .template/ios/device.sh sign        build and sign for the team's registered devices, to install from another Mac
#                                       with .template/ios/other-mac.sh
#   .template/ios/device.sh install     build, sign and install on the device that is plugged in. Not tried on a real one yet
#   .template/ios/device.sh archive     build and check an unsigned archive. Sends nothing
#   .template/ios/device.sh testflight  UNPROVEN: the same, then let Apple sign it and upload it to TestFlight. No app has
#                                       been installed that way yet
#
# The team and the bundle ID come from Config/Local.xcconfig. `testflight` also needs an App Store Connect API
# key: ASC_KEY_ID and ASC_ISSUER_ID in the environment, and AuthKey_<ID>.p8 in ~/.appstoreconnect/private_keys. The
# bundle ID and the app must exist at Apple first. `install` and `sign` register the bundle ID with the team, and
# `install` the device too. Both need an Apple account in Xcode, and the first time someone at the screen, unlocked, to
# let codesign use the key: until then they wait.
#
# Only the owner of the Apple account runs `sign`, `install` and `testflight`, or says when to.
set -eu
cd "$(dirname "$0")/../.."
# The export copies with rsync, and Homebrew's breaks it.
PATH=/usr/bin:/bin:$PATH
export PATH
# shellcheck source=common.sh
. .template/ios/common.sh

action=${1:-}
case $action in archive | testflight | install | sign) ;; *) stop "usage: .template/ios/device.sh sign|install|archive|testflight (testflight is unproven)" ;; esac

generate device
read_settings Release
team=$(value DEVELOPMENT_TEAM)
id=$(value PRODUCT_BUNDLE_IDENTIFIER)
if [ "$action" != archive ]; then
  case $team in "" | TEAMID) stop "DEVELOPMENT_TEAM is missing in $IOS_DIR/Config/Local.xcconfig." ;; esac
  case $id in "" | com.example.* | org.example.*) stop "The bundle ID in $IOS_DIR/Config/Local.xcconfig is missing or still the example." ;; esac
fi
if [ "$action" = testflight ]; then
  [ -z "$(git status --porcelain)" ] || stop "There are uncommitted changes."
  git fetch --quiet origin main
  git merge-base --is-ancestor HEAD origin/main || stop "This commit isn't on main."
  file=$HOME/.appstoreconnect/private_keys/AuthKey_${ASC_KEY_ID:?}.p8
  : "${ASC_ISSUER_ID:?}"
  [ -f "$file" ] || stop "The key file for ASC_KEY_ID isn't there."
fi

# The time in UTC, so that it always goes up.
build=$(date -u +%Y%m%d%H%M)

signed=build/Build/Products/Release-iphoneos/$product
if [ "$action" = install ]; then
  : "${DEVICE:?Set DEVICE to the name that xcrun devicectl list devices shows}"
  xcode Release -quiet build -destination "platform=iOS,name=$DEVICE" -allowProvisioningUpdates \
    -allowProvisioningDeviceRegistration CURRENT_PROJECT_VERSION="$build"
  xcrun devicectl device install app --device "$DEVICE" "$signed"
  exit
fi
if [ "$action" = sign ]; then
  rm -rf "$signed"
  xcode Release -quiet build -destination 'generic/platform=iOS' -allowProvisioningUpdates \
    CURRENT_PROJECT_VERSION="$build"
  codesign --verify --strict "$signed"
  # other-mac.sh leaves the identifier of the device here. Never print it, or what is in the profile.
  device=$HOME/.config/device-to-register
  if [ -f "$device" ]; then
    security cms -D -i "$signed/embedded.mobileprovision" 2>/dev/null | grep -qF "<string>$(cat "$device")</string>" ||
      stop "It's signed, but not for that device. Is the device registered with the team?"
  fi
  echo "ok    build $build of $id, signed, in $PWD/$signed"
  exit
fi

archive=build/$name.xcarchive
app=$archive/Products/Applications/$product
rm -rf "$archive"
# Unsigned, because signing an archive needs a registered device. The export signs it for the App Store.
xcode Release -quiet archive -destination 'generic/platform=iOS' -archivePath "$archive" \
  CURRENT_PROJECT_VERSION="$build" CODE_SIGN_STYLE=Manual CODE_SIGNING_ALLOWED=NO
key() { plutil -extract "$1" raw "${2:-$app}/Info.plist" 2>/dev/null || true; }
[ "$(key CFBundleVersion)" = "$build" ] || stop "The build number is wrong."
# Apple refuses an extension whose version differs from its app's.
for extension in "$app"/PlugIns/*.appex; do
  [ -d "$extension" ] || continue
  for version in CFBundleVersion CFBundleShortVersionString; do
    [ "$(key "$version" "$extension")" = "$(key "$version")" ] || stop "$(basename "$extension") has another $version than the app."
  done
done
[ "$(key ITSAppUsesNonExemptEncryption)" = false ] || stop "The encryption question isn't answered."
for needed in $INFO_KEYS; do
  [ -n "$(key "$needed")" ] || stop "Info.plist lacks $needed."
done
plutil -p "$app/Info.plist" | grep -q AppIcon || stop "There is no icon."
[ -f "$app/PrivacyInfo.xcprivacy" ] || stop "There is no privacy manifest."
# --deep: also the extensions inside it. This signature names nobody and holds no entitlements.
codesign --force --deep --sign - "$app"
echo "ok    build $build in $archive"
[ "$action" = testflight ] || exit 0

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
  -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID"
echo "ok    uploaded build $build. Apple sends an email when it's ready."
