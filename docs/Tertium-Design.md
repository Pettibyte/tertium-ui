# Tertium v1 design

This document records the v1 scope and release criteria from the requirements interview. [Framework.md](Framework.md) describes the broader direction. Where the documents differ, this document defines v1 scope.

## Goal

Build text- and image-heavy line-of-business apps from one set of A2UI screens and one Rust app. Web uses real DOM and Rust compiled to WASM. Android and iOS use platform controls, not a WebView. Users must be able to complete the same tasks, but the layouts and gestures can differ.

Hypothetical workflow approval and banking reference apps define the first test of coverage. They must not need app-specific controls or platform screen code. An 80% coverage estimate is a hypothesis, not a release target.

## Tenets

These tenets define our priorities - an either/or so that we can resolve tension in requirements. 

1. Write once, run anywhere. Define each screen once in A2UI, and its supporting code in Rust. Use familiar terms like "index" and patterns for defining parameter passing.
2. Convention over config. Solution layout defines app routes and where custom controls live.
3. Platform-native UI, not pixel perfect. Tertium describes reflowable app layouts that work reliably on every supported platform, but they do not look identical. Rather: they look platform native and *behave* identically.
4. Global and accessible. Localization and accessibility are first-class concepts for meeting all of your user's needs.
5. Suitable for many apps, but not all apps. Tertium does not support every possible thing every app can do, it is intentionally constrained.
6. Keep the A2UI Basic Catalog unchanged. `Row` stays horizontal and `Column` stays vertical. Tertium adds adaptive layout behavior through custom catalog controls, not by changing standard controls.
7. Strongly type everywhere practicable. Compiler errors are always better than runtime errors.

## V1 scope

### Screens, components, and layout

- **Bundled screens.** Authors define screens once in A2UI JSON. The build checks component support, binding paths and types, and action payloads against the app contract. Rust can update data and drive declared conditions and templates. Changes to screen definitions require a new build.
- **Standard controls.** Use the A2UI catalog and upstream renderers. Pin renderer versions and document the common subset that Tertium supports. If a renderer lacks a feature, simplify the workflow across all targets first. The simpler workflow must still be accessible and meet the reference app requirements.
- **Conditional sections.** Tertium supplies `VisibilityContainer` in a separate A2UI catalog. A Boolean in the page model controls whether the renderer shows its child. The compiler checks the binding and child reference at build time. Rust updates the Boolean without changing the component tree or replacing the surface. The Basic Catalog stays unchanged. `@accessibility.hidden` does not control visual layout.
- **Section state.** A hidden section takes no space and cannot receive keyboard or screen-reader focus. If the section held focus, the host moves focus to a predictable control outside it. Hiding a section does not clear its bound values. The app decides when to clear those values and what to accept on submit.
- **Reuse.** Authors compose standard controls in A2UI JSON. Native A2UI `ChildList` templates add or remove repeated children as the bound list changes. V1 does not require a macro expander or a cross-screen fragment syntax.
- **Custom controls.** A custom control has one shared declaration and an implementation for every target the app selects. Platform UI code belongs only in custom control renderers, not app screens. An unsupported control fails the build with its screen, control, and target.
- **Layout.** The A2UI Basic Catalog stays unchanged. `Row` stays horizontal and `Column` stays vertical. Adaptive layout belongs inside custom catalog controls such as `DataGrid`.
- **`DataGrid`.** Tertium supplies this control. The screen declares fields, summary fields, and row actions once. A wide layout can use a table. A narrow layout can show summary cards that open the full record. Narrow layouts do not need to support comparisons across rows.
- **Theme.** Support light and dark themes with a small set of app-wide tokens for brand colors, typography, and density. Do not expose per-control styling. Theme choices must respect user text size, visible focus, contrast, and usable touch targets.
- **Localization and accessibility.** Share translations and locale-aware formatting. V1 supports left-to-right languages. Use platform semantics to expose labels, errors, and focus. Validate the UI with keyboard and screen-reader tests, not schema checks alone.

### Navigation and sign-in

- **Routes.** Use file-based route conventions with typed parameters. Authors declare menu destinations once for a drawer-based shell. Detail routes can remain outside the menu.
- **Links.** One HTTPS URL opens the record in the installed app where association is in place. Web is the fallback. Tertium supplies route handling and generates association configuration. The app team supplies the domain, app IDs, and signing details, and publishes the association files.
- **Protected routes.** A route can require a session and name an access policy. The app's Rust hook returns `Allow`, `SignInRequired`, or `Forbidden`. Tertium keeps the intended route and checks it again after the app reports successful sign-in. The hook can use verified token claims or consult the app's backend. Tertium does not require a specific identity provider, token format, or Web session service. The business API still enforces access to records and actions.

### Rust, storage, and builds

- **Session boundary.** Keep the renderer independent of Rust bindings. Rust handles typed actions and returns state updates through a versioned session contract. The host owns input mechanics, focus, rendering, and platform integration. See [Multi-Language.md](Multi-Language.md) for the boundary, not for v1 language support.
- **Storage.** Provide a portable key-value API for reading, writing, and deleting values. Define quota and unavailable-storage errors. The Web storage implementation is not fixed. The framework does not guarantee that a browser keeps local data indefinitely.
- **Builds.** Tertium generates platform projects at build time. Generated output is available for inspection, but editing it is not a supported workflow. Use the devcontainer for shared tooling. The app team supplies a Mac or macOS CI runner with Xcode and signing credentials for iOS.
- **Preview.** A change to A2UI JSON can refresh the Web preview without a full app build. Authors rebuild native apps to check native layout and behavior.

### Optional HTTP server

V1 includes an opt-in HTTP server target. Tertium builds it as a separate native Rust executable. It does not use WASM or an A2UI renderer. Server handlers and their private dependencies stay out of client builds. Apps that do not use Tertium endpoints do not need this server.

Tertium discovers Rust handlers in `api/` and maps them under `/api` by default. An endpoint attribute can override the URL. Tertium checks for duplicate method and path pairs, enforces the declared access policy, and serializes typed JSON responses.

The app owns identity, sessions, and business authorization. For an authenticated endpoint, Tertium calls the app’s request verifier before it invokes the handler. Without a valid session, it returns `401 Unauthorized` instead of redirecting to sign-in. A client page’s current user does not authenticate an HTTP request. See [Run an optional HTTP server](user/http-server.md) and [Return JSON from a route](user/json-api.md).

## What app authors own

Authors own the Rust business logic, backend APIs, and domain authorization. They decide which data to cache and whether to save drafts. They write any offline, sync, conflict resolution, and resume logic. Tertium provides primitives, not those policies.

App teams own sign-in, session handling, and any identity provider or session service they use. They also own server deployment, link association hosting, and release credentials. They do not maintain generated React, Compose, or SwiftUI screens.

## Release acceptance criteria

| Area | Required evidence |
| --- | --- |
| Write once | Build the two reference apps on Web, Android, and iOS without app-specific controls or host edits. Add a route, move an action, and bind a field using only shared app sources. Show the change on all three targets. |
| Compiler and templates | Use an A2UI `ChildList` template to render a bound list on all three targets. Check that a bad binding, wrong action payload, or unsupported control fails the build at its source. |
| Conditional sections | On all three targets, switch between Business and Personal to add and remove a tax ID field. Check that the name and tax ID values survive the change. Check that the absent field takes no space and that focus moves predictably if the field held focus. Check that Rust validates the submission for the selected mode. |
| Approval workflow | Open a pending request, review it, and approve or reject it with a note. Show an error the user can correct and confirm the successful outcome. |
| Links and protected routes | Open the same request URL in a browser, on a cold mobile launch, and while the mobile app is open. Complete app-owned sign-in from a signed-out link and return to the request if the Rust hook allows access. Deny access when the hook returns `Forbidden`. Verify the browser fallback without the app installed. |
| Banking workflow | View balances, transactions, holdings, and cost basis. Show the same holdings as a table in a wide layout and summary cards in a narrow layout. Open a card to inspect its full record. |
| Performance chart | Change the date range with standard controls. Update the chart, its text summary, and its accessible data view together. The chart does not need point selection, pan, or zoom. |
| Accessibility and localization | Complete both workflows with keyboard and screen-reader checks where applicable. Check names, reading order, error announcements, and focus return. Test narrow layouts, large text, and long translations in two left-to-right locales. |
| Storage, preview, and packaging | Read, write, and delete local values on every target and test storage failure. Refresh an A2UI-only change in the browser preview. Build from a clean checkout, install signed mobile builds on devices, and deploy the Web app with its app-owned sign-in integration. |
| Optional HTTP server | Build and run the server separately. Check that `/api/time` returns JSON without sign-in. Check that `/api/whoami` returns the app-verified user and rejects requests without a valid session with `401`. Confirm that client builds exclude server handlers. |

**Release gate:** A schema pass alone does not prove portability. If the common A2UI subset cannot support a required task accessibly, v1 does not pass. An app-specific host patch does not count as a fix.

## Out of scope

- Editable platform screen files or per-platform screen overrides. Custom control renderers are the only exception for app-authored platform UI.
- Per-control theme overrides, pixel-perfect cross-platform UI, and apps that need many controls outside the A2UI catalog.
- Runtime delivery of new screen definitions. This does not limit data updates in bundled screens.
- Framework-owned business APIs, offline queues, synchronization, or conflict resolution.
- A Tertium-operated build service or a Linux-only iOS release build.
- Games and apps that require camera or microphone access.

## Roadmap

These items are deferred or worth evaluating. They are not v1 commitments.

- **Sign-in backlog:** Consider built-in OpenID Connect as an optional integration behind the same protected-route contract.
- **Cross-screen reuse (open question):** If the reference apps expose enough repetition, compare the [upstream Python macro expander](https://a2ui.org/guides/macros/) with a small Tertium JSON fragment syntax. Both options expand to standard A2UI JSON at build time.
- **Storage:** Evaluate IndexedDB for queryable Web storage. Compare native SQLite and other implementations before defining a portable database API.
- **Platform features:** V1 has no notification API. Revisit notifications after v1. Location, IMU, and file upload remain candidates.
- **UI:** Evaluate bottom navigation, right-to-left release support, and live preview on native targets.
- **`FlexBox`:** Consider a custom container if a reference app needs it. It places sections side by side when they fit and stacks them otherwise. It preserves reading order. Full-width sections stay outside `FlexBox` in the enclosing `Column`. See [FlexBox](https://developer.android.com/develop/adaptive-apps/guides/flexbox).
- **Data display:** Revisit chart point inspection, comparison and zoom, and cross-row comparison on narrow screens if reference workflows require them.
- **Reference apps:** Revisit RSS, text chat, and synced notes as separate tests of catalog coverage.
- **Platforms and languages:** Evaluate macOS, Windows, and Linux separately. Reuse the session boundary before adding a Kotlin app SDK.
- **WinUI 3 render:** Prototype a native Windows renderer with a separate A2UI v1.0 runtime for bindings, validation, and actions. Start with one form that uses native WinUI controls for text input and submission. Run the [upstream conformance suite](https://github.com/a2ui-project/a2ui/tree/fdf652cb8/conformance) in Windows CI to check control behavior, accessibility, and outbound messages.
