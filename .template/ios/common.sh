# shellcheck shell=sh disable=SC2034
# Read by device.sh and check-start.sh, from the root of the repository. The settings and their defaults are in README.md.
stop() { echo "$1" >&2; exit 1; }

IOS_DIR=ios SCHEME='' BEFORE_BUILD='' INFO_KEYS='' SIMULATOR=iPhone
# shellcheck source=/dev/null
[ ! -f iphone.env ] || . ./iphone.env
[ -f "$IOS_DIR/project.yml" ] || stop "There is no $IOS_DIR/project.yml. Set IOS_DIR in iphone.env."

# Xcode, even where the command line tools are the default.
if [ -z "${DEVELOPER_DIR:-}" ] && ! xcodebuild -version >/dev/null 2>&1; then
  DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
  [ -d "$DEVELOPER_DIR" ] || stop "Xcode isn't in Applications. Set DEVELOPER_DIR."
  export DEVELOPER_DIR
fi

# XcodeGen calls the project what `name` says.
name=$(sed -n 's/^name: *//p' "$IOS_DIR/project.yml" | sed 's/ *#.*//' | tr -d "\"'")
: "${SCHEME:=$name}"

xcode() { # configuration, what xcodebuild should do
  configuration=$1 && shift
  xcodebuild -project "$IOS_DIR/$name.xcodeproj" -scheme "$SCHEME" -configuration "$configuration" \
    -derivedDataPath build -jobs 4 "$@"
}

# What the app needs first, such as a core in Rust, and then the project.
generate() { # sim or device
  [ -z "$BEFORE_BUILD" ] || "$BEFORE_BUILD" "$1"
  PATH="$PATH:/opt/homebrew/bin" xcodegen generate --quiet --spec "$IOS_DIR/project.yml"
}

# The build settings of the iPhone app. The scheme can also hold extensions and a watch app.
read_settings() { # configuration
  settings=$(xcode "$1" -showBuildSettings -json 2>/dev/null | sed -n '/^\[/,$p' |
    jq '[.[].buildSettings | select(.WRAPPER_EXTENSION == "app" and (.SUPPORTED_PLATFORMS | contains("iphone")))][0] // empty')
  [ -n "$settings" ] || {
    # Again, for Xcode's own reason, such as a package that wasn't built first.
    xcode "$1" -showBuildSettings -json 2>&1 >/dev/null | grep -A 3 'error:' >&2 || true
    stop "Xcode finds no iPhone app in the scheme $SCHEME of $IOS_DIR/$name.xcodeproj."
  }
  product=$(value FULL_PRODUCT_NAME)
}
value() { printf '%s' "$settings" | jq -r --arg key "$1" '.[$key] // ""'; }
