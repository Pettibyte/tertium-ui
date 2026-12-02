# Renderer candidates

These versions are for the [first milestone](Plan.md#milestone-1-shared-validation-form), not Tertium dependencies. The [A2UI schema pin](../vendor/a2ui/README.md) does not select package versions. Status as of December 2, 2026:

| Target | Upstream candidate | Decision and evidence |
| --- | --- | --- |
| Web (DOM) | [`@a2ui/react@0.17.0`](https://www.npmjs.com/package/@a2ui/react/v/0.17.0) and [`@a2ui/web_core@0.17.0`](https://www.npmjs.com/package/@a2ui/web_core/v/0.17.0) | React is the first choice. The [upstream SDK list](https://a2ui.org/concepts/sdks/) lists A2UI 1.0 support. The form, action, update, and live region still need a browser test. |
| Android (Jetpack Compose) | [`androidx.a2ui:a2ui-model` and `a2ui-engine`](https://developer.android.com/jetpack/androidx/releases/a2ui), plus `androidx.compose.material3:material3-a2ui`, all `1.0.0-alpha03` | **Blocked at the parser.** In the [published model source](https://dl.google.com/dl/android/maven2/androidx/a2ui/a2ui-model/1.0.0-alpha03/a2ui-model-1.0.0-alpha03-sources.jar), `A2uiJsonMessageParser` accepts only `v0.9` and `v0.9.1`. The pinned form declares `1.0`. The Maven artifact version is not the wire version. No emulator result yet. |
| iOS (SwiftUI) | [`v0.13.0+swift`](https://github.com/a2ui-project/a2ui/tree/v0.13.0%2Bswift), products `A2UISwiftCore`, `A2UISwiftUI`, and `BasicCatalogSwiftUI` | SwiftUI is the first choice. The package requires Swift 6.1 or later and iOS 17 or later. A Mac build and a simulator run must establish support for the exact form and update. |

React and SwiftUI are provisional choices. For Android, select an upstream Compose release only after its parser accepts the pinned form and its renderer passes the same behavior checks. Do not downgrade the shared form or substitute a native screen to pass the milestone.
