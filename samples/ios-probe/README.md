# iOS renderer probe

`RendererProbe` is the first iOS sample app. It sends the shared validation fixtures to the upstream SwiftUI renderer. A second build mode uses the same form with the Rust session.

The Xcode project also runs UI tests against apps built by `ttm`. These tests drive the generated starter, Approval List, and Portfolio. The probe and tests do not ship in generated apps.

See [iOS test commands](../../hosts/ios/README.md) to run the probe and the generated app tests. See [iOS status](../../docs/iOS-Status.md) for the results.
