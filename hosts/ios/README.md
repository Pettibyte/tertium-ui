# iOS renderer checks

See [iOS status](../../docs/iOS-Status.md) for test results and screenshots. The [Simulator probe and UI tests](../../samples/ios-probe/) live under `samples/ios-probe/`. By default, the probe checks the upstream renderer with the shared validation fixtures, without the Rust app.

## Run the renderer core tests

From the repository root on a Mac with Xcode, run:

```sh
swift test --package-path hosts/ios --force-resolved-versions
```

## Run the Simulator probe

List the available Simulator devices with `xcrun simctl list devices available`. Set `SIMULATOR_UDID` to the ID of an iPhone with an installed iOS runtime. Set `RESULT_PATH` to a new path ending in `.xcresult`.

From the repository root on the Mac, run:

```sh
xcodebuild \
  -project samples/ios-probe/RendererProbe.xcodeproj \
  -scheme RendererProbe \
  -destination "platform=iOS Simulator,id=$SIMULATOR_UDID" \
  -resultBundlePath "$RESULT_PATH" \
  -parallel-testing-enabled NO \
  -onlyUsePackageVersionsFromResolvedFile test
```

Xcode can prompt for trust for the pinned dependencies' build plugin or macro. Review the dependency pins before granting trust. On a small VM, limit build concurrency with `-jobs 2`.

Use `xcrun xcresulttool export attachments --path "$RESULT_PATH" --output-path screenshots` to extract test screenshots. The probe checks the field value and visible validation message. It does not check VoiceOver speech.

## Run the Rust-backed form

Use `x86_64-apple-ios` on an Intel Mac and `aarch64-apple-ios-sim` on Apple silicon. With Rust installed, set `RUST_TARGET` to the target for your Mac. Run these commands from the repository root:

```sh
rustup target add "$RUST_TARGET"
cargo rustc --locked -p tertium-validation-form --lib --release \
  --target "$RUST_TARGET" --crate-type staticlib
```

Use a new `RESULT_PATH`. Run the Simulator command with these additional settings before `test`:

```sh
TERTIUM_TEST_MODE=TERTIUM_RUST \
TERTIUM_BRIDGE_HEADER="$PWD/hosts/ios/bridge/tertium_ios.h" \
TERTIUM_RUST_ARCHIVE="$PWD/target/$RUST_TARGET/release/libtertium_validation_form.a"
```

The test uses the same Rust controller as the Web example. It submits `AB`, adds `C` without refocusing the field, and checks the error and acceptance messages.

## Run the generated iOS tests

Install the Rust target for your Mac as shown above. Boot an iPhone Simulator and run this command from the repository root:

```sh
bash samples/ios-probe/run-generated-tests.sh "$SIMULATOR_UDID" /tmp/tertium-ios-results
```

The script builds an external starter, `samples/approval-list`, and `samples/portfolio`. It installs their Simulator bundles and tests them with XCUITest. It exports screenshots from `GeneratedIOS.xcresult`. The approval test writes and deletes filter preferences in its demo app.

To build one sample, install `ttm` from this checkout. From the sample directory, run `ttm check` and `ttm build ios`. The app is `dist/ios/TertiumApp.app`. The build uses the Simulator architecture of the Mac and does not sign for physical devices.

If `links.origin` is present, set `TERTIUM_APPLE_APPLICATION_IDENTIFIER` to the Apple application identifier, including its prefix. The CLI writes `TertiumApp.entitlements` under `.tertium/hosts/ios/`. It writes `apple-app-site-association` under `dist/ios/.well-known/`. These files do not establish OS association. That check requires a signed app on a physical device and a published association file.
