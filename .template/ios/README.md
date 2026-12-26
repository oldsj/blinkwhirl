# The iPhone app

This folder comes from the template, and updates change it. The app's project, targets, permissions and code are its own, in
`ios/` unless `iphone.env` says otherwise. No update touches them.

You need a Mac with Xcode, and [XcodeGen](https://github.com/yonaskolb/XcodeGen): `brew install xcodegen`.

```sh
.template/ios/check-start.sh                 # builds the app, starts it in a simulator, and shuts that down
xcodegen generate --spec ios/project.yml     # makes the project for Xcode. Again after each change to project.yml
```

CI is this app's own.

## Put it on your own iPhone or iPad

1. Copy `ios/Config/Local.xcconfig.example` to `ios/Config/Local.xcconfig`, and fill in your team and a bundle ID of your
   own. Git ignores that file.
2. In Xcode's settings, sign in with your Apple account.
3. With the device plugged into this Mac: `DEVICE="<its name>" .template/ios/device.sh install`. Nobody has tried this one on a real
   device yet.

With the device plugged into another Mac that has Xcode, step 3 is this, and it has worked on a real phone. `HOST` is what ssh calls the Mac with the repository.

1. On the other Mac. It sends the device's identifier to `HOST`, and shows it to nobody:

   ```sh
   ssh HOST cat path/to/.template/ios/other-mac.sh | sh -s check HOST
   ```

2. If your team doesn't have the device yet, add it in your Apple account, under Devices.
3. On `HOST`: `.template/ios/device.sh sign`. It says where the signed app is, which is `APP` below.
4. On the other Mac:

   ```sh
   ssh HOST cat path/to/.template/ios/other-mac.sh | sh -s install HOST APP
   ```

The first time, somebody has to be at the screen of the Mac that signs, unlocked, to let `codesign` use the key.

`device.sh archive` builds and checks what TestFlight would get, and sends nothing. **`device.sh testflight` is unproven:** no
app has been installed that way yet. The archive it uploads carries no entitlements, and nobody has checked that Apple's
signing adds them, so an app with a capability may arrive without it.

## What the app decides

In its `project.yml`:

- **iPhone only, or iPad too:** `TARGETED_DEVICE_FAMILY`, `"1"` or `"1,2"`, the same in every target.
- **The lowest iOS version:** `deploymentTarget`.
- **What a target asks permission for:** a setting, such as `INFOPLIST_KEY_NSFaceIDUsageDescription: Unlocks your notes.`
- **A URL scheme, `UIBackgroundModes` and other lists:** in an `Info.plist` in the target's folder, with only those keys, and
  the setting `INFOPLIST_FILE: App/Info.plist`. Xcode adds the rest.

In `Config/App.xcconfig`: the name, the version, the bundle ID and the group. Debug builds have `.dev` after their bundle ID,
so they are another app and can't open the real one's data.

`App/PrivacyInfo.xcprivacy` says that the app collects nothing, and uses nothing that Apple wants a reason for. Change it when
that changes: `UserDefaults` needs a reason.

## Add a target, such as a widget

1. Make a folder for it, `ios/Widget/`, with its code and two files:
   - `Widget.entitlements`, which starts without a capability:

     ```xml
     <?xml version="1.0" encoding="UTF-8"?>
     <plist version="1.0">
     <dict/>
     </plist>
     ```

   - `Info.plist`, which says what kind of extension it is:

     ```xml
     <?xml version="1.0" encoding="UTF-8"?>
     <plist version="1.0">
     <dict>
       <key>NSExtension</key>
       <dict>
         <key>NSExtensionPointIdentifier</key>
         <string>com.apple.widgetkit-extension</string>
       </dict>
     </dict>
     </plist>
     ```

2. Add it to `project.yml`, with a bundle ID below the app's:

   ```yaml
   targets:
     App:
       # what is there, and:
       dependencies:
         - target: Widget
     Widget:
       type: app-extension
       platform: iOS
       sources: [Widget]
       settings:
         base:
           TARGETED_DEVICE_FAMILY: "1"
           PRODUCT_BUNDLE_IDENTIFIER: $(APP_BUNDLE_ID).widget
           CODE_SIGN_ENTITLEMENTS: Widget/Widget.entitlements
           INFOPLIST_FILE: Widget/Info.plist
           INFOPLIST_KEY_CFBundleDisplayName: $(APP_DISPLAY_NAME)
   ```

The version, the team and the way of signing are the same for every target.

## A core in Rust

For rules that have to be right, or that the server or an Android app needs too. The [rules for agents](../agents.md) say when.
The template doesn't make one yet, so the app adds it: a Rust crate without screens or Apple's systems, joined to Swift with
[UniFFI](https://mozilla.github.io/uniffi-rs/), and a script that builds it, named in `BEFORE_BUILD` ([below](#settings)).

## Add a capability

None is on. It takes two steps, for each target that uses it:

1. **The owner, in their Apple account:** under Identifiers, choose the target's bundle ID and switch the capability on. The
   Debug app has a bundle ID of its own. No script does this.
2. **In the target's `.entitlements` file:** its key. For a group that the app shares with its extensions, the value is
   `$(APP_GROUP)`.

## Settings

An app that differs from the template's has a file `iphone.env` in the root of the repository, with a `NAME=value` on each
line:

| Name | Default | |
|---|---|---|
| `IOS_DIR` | `ios` | The folder with `project.yml` and `Config/` |
| `SCHEME` | the `name` in `project.yml` | What to build |
| `BEFORE_BUILD` | nothing | A script of the app's own that runs first, for example to build a core in Rust: `scripts/build-core.sh`. It gets the word `sim` or `device` |
| `INFO_KEYS` | nothing | Keys that `Info.plist` must have in an archive: `"NSBluetoothAlwaysUsageDescription NSFaceIDUsageDescription"` |
| `SIMULATOR` | `iPhone` | How the simulator's name starts, such as `iPad` |

The scripts build in `build/`. Git should ignore that, `*.xcodeproj` and `Local.xcconfig`.
