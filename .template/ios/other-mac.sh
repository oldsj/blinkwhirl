#!/bin/sh
# For an iPhone or iPad that is plugged into another Mac with Xcode, while this one builds and signs. Run it on the
# other Mac, where HOST is what ssh calls the Mac with this repository:
#   ssh HOST cat path/to/.template/ios/other-mac.sh | sh -s check HOST          shows the device, sends its identifier to HOST
#   ssh HOST cat path/to/.template/ios/other-mac.sh | sh -s install HOST APP    copies the signed APP from HOST, installs it
# The identifier goes over ssh into ~/.config/device-to-register on HOST, which only you can read. It's never shown.
# It changes no settings on this Mac.
set -eu
stop() { echo "STOP: $1" >&2; exit 1; }
action=${1:-} host=${2:-} app=${3:-}
[ -n "$host" ] || stop "usage: check HOST, or install HOST APP"

[ -d "${DEVELOPER_DIR:=/Applications/Xcode.app/Contents/Developer}" ] || stop "Xcode isn't in Applications."
export DEVELOPER_DIR
xcode=$(xcodebuild -version </dev/null | sed -n 's/^Xcode //p')
[ -n "$xcode" ] || stop "Xcode doesn't start. Open it once, then try again."

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
xcrun devicectl list devices --json-output "$work/devices.json" </dev/null >/dev/null 2>&1 || stop "Xcode can't list devices."
# Older versions of Xcode call these fields something else.
jq -r '.result.devices[]
  | (.hardwareProperties // .properties.hardware) as $h | (.connectionProperties // .properties.connection) as $c
  | select(($h.reality // $h.fidelity) != "simulated" and $c.transportType == "wired")
  | select(($h.productType // "") | test("^(iPhone|iPad)"))
  | [$h.udid, $h.marketingName // $h.productType, .deviceProperties.osVersionNumber // .properties.software.osVersionNumber.stringValue // "?",
     .deviceProperties.name // .properties.state.name // "?"] | @tsv' "$work/devices.json" >"$work/found"
case $(grep -c . "$work/found" || true) in
  0) stop "No iPhone or iPad on the cable. Unlock it, tap Trust, and try again." ;;
  1) ;;
  *) stop "More than one iPhone or iPad is plugged in. Leave only the right one." ;;
esac
field() { cut -f "$1" "$work/found"; }
os=$(field 3)
echo "Xcode $xcode here. On the cable: \"$(field 4)\", $(field 2), version $os."
[ "${xcode%%.*}" -ge "${os%%.*}" ] || stop "This Xcode is older than the system on the device."

ask() { printf '%s (y/n) ' "$1"; read -r answer </dev/tty; [ "$answer" = y ] || stop "Nothing was sent or installed."; }
case $action in
  check)
    ask "Is this your own device, and the right one?"
    field 1 | ssh "$host" 'umask 077; mkdir -p ~/.config; cat >~/.config/device-to-register'
    echo "OK. $host has the identifier."
    ;;
  install)
    [ -n "$app" ] || stop "usage: install HOST APP"
    scp -qr "$host:$app" "$work/" </dev/null
    ask "Install $(basename "$app" .app) on it?"
    xcrun devicectl device install app --device "$(field 1)" "$work/$(basename "$app")" </dev/null >"$work/log" 2>&1 ||
      { grep -i error "$work/log" >&2; stop "It wasn't installed."; }
    echo "OK. It's installed."
    ;;
  *) stop "usage: check HOST, or install HOST APP" ;;
esac
