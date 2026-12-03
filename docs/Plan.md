# Tertium v1 development plan

The [v1 design](Tertium-Design.md) defines scope and release criteria. The [user guides](user/) describe the intended developer experience. Their commands, file formats, and API names are drafts. This plan uses the [session boundary](Multi-Language.md#the-boundary-a-session-contract-not-a-shared-abi), not the proposal for multiple app languages.

The milestones are in dependency order. Work that does not depend on a blocked renderer can proceed, but it does not establish support for that target. Each milestone has an exit check. Record results by target and keep unresolved compatibility gaps in the [renderer notes](Renderer-Candidates.md).

## Milestone 1: Shared validation form

Build the first working slice of Tertium. The runtime and host adapters are product code. Milestone 2 adds tools around that code instead of replacing it.

The Tertium runtime is reusable Rust code. A **Tertium app session** is one instance of that runtime, from the time the host opens it until the host closes it.

### Repository layout

| Path | Responsibility |
| --- | --- |
| `crates/tertium-session/` | Reusable Tertium runtime and its app session interface for typed actions and updates. No form rules or platform dependencies. |
| `hosts/web/` | Reusable React renderer adapter and WASM bindings. Android and iOS hosts are outside this milestone. |
| `samples/validation-form/` | A real example app. Put the screen and plain Rust controller in `app/index.t.json` and `app/index.t.rs`. Keep the wire fixtures for tests. |

The [example form](../samples/validation-form/app/index.t.json) is the same file that the offline checker and Web build use. The example entry point registers the app. The reusable renderer adapter does not know the app fields or actions. Milestone 2 replaces this registration with generated wiring. The CLI, compiler, page macros, and route conventions are outside this milestone.

### Work sequence

1. Run the offline check against the [A2UI pin](../vendor/a2ui/README.md). Keep the Basic Catalog unchanged.
2. Record the AndroidX parser failure in the [renderer notes](Renderer-Candidates.md). Continue on Web only. Do not translate the protocol or add a substitute screen.
3. Add a versioned interface to open a Tertium app session, dispatch a typed action, and close it. Process actions in order. Return updates without callbacks into the host. The host adapter maps renderer events to the session interface and applies the returned updates. Keep focus, selection, and input mechanics in the host.
4. Implement the `check_reference` handler in the example controller. Reject a trimmed value shorter than three characters. Apply the [error update](../samples/validation-form/fixtures/validation-update.json) at `/status` only. For `ABC`, update `/status` to `Code accepted.` Add Rust tests for both outcomes and the patch path.
5. Connect the React DOM adapter to the Tertium app session through WASM. Test the complete action and update in Chromium and Firefox.

### Tertium app session contract

Keep the app session version separate from the A2UI wire version. Use a small interface with these operations. The names are internal, not a public SDK promise:

| Operation | Contract |
| --- | --- |
| Open | Check the session version and return the app's bundled startup surface. Open a separate session for each host instance. |
| Dispatch | Accept a named action with its source surface, source component, and resolved context. Decode the context to the app's Rust input type before calling its handler. Return model patches for the same surface. |
| Close | Release the session. Reject later dispatches without changing renderer state. |

Reject malformed input, unknown actions, and actions for a different surface without applying a patch. Keep the return type independent of the renderer and language bindings. The host adapter converts a model patch to a pinned A2UI `updateDataModel` message. Do not send keystrokes to Rust or keep a second copy of the draft there. Defer recovery snapshots and asynchronous requests to Milestone 3.

### Implementation checkpoints

| Order | Deliverable | Check before proceeding |
| --- | --- | --- |
| 1 | Renderer intake | Run the schema check. Record the AndroidX version tested and whether it accepts the exact bundled message. Before starting Android bindings, also check rendering, binding, action emission, and model updates with the candidate. |
| 2 | Rust runtime and sample | Register the example controller without putting its action name or fields in the runtime. Add workspace tests for invalid and valid input, version mismatch, invalid context, and dispatch after close. Check that the only successful dispatch patch targets `/status`. |
| 3 | Web host and runnable example | Bundle the original A2UI bytes and compile the sample Rust core to WASM. Add a repeatable build and run command for port `3000`. Test the full flow in a browser. |

### Exit check

- **Web is required.** The form uses `Column`, `Text`, `TextField`, and `Button` through the upstream DOM renderer. Submit `AB` and check that the renderer emits the [named action](../samples/validation-form/fixtures/action.json) with the current input. Rust returns the error, and the polite live region announces it. Add `C` without retyping `AB`. Submit again and check that the acceptance message appears. Neither patch resets the field, remounts it, or moves focus by itself.
- **Native follow-up is deferred.** Retry Android with an upstream renderer that accepts A2UI 1.0. Test the SwiftUI host on a Mac with Xcode.

Record the resolved packages, toolchain versions, commands, and results per target. On Web, automate the action, patch, and input checks. Check the error announcement with a screen reader and record it separately. An accessibility tree assertion alone does not prove that the message was announced.

Demonstrate reuse by changing a label in the example screen and rebuilding without editing a host. This exit check does not waive the Android or iOS requirements for v1.

## Milestone 2: Project tools and typed compilation

Source guides: [Getting started](user/getting-started.md), [Pages](user/pages.md), [Routing](user/routing.md), and [Build and deploy](user/build-and-deploy.md).

Build the path from a new app to a checked screen and a Web bundle. Reuse the Milestone 1 runtime, WASM bridge, and React adapter. Use the validation form as the first app to replace manual registration with generated wiring.

### Scope and target gates

Web is the first implementation and test target. The compiler and route manifest must stay independent of the renderer. Android remains blocked at the parser. iOS still needs a SwiftUI host and a Mac test. Record both gaps in the [renderer notes](Renderer-Candidates.md). Do not emit a placeholder native project or report a native build as supported. Complete the Web checkpoint while native work is blocked. Keep the three-target exit check for the full milestone.

### Work sequence

| Order | Deliverable | Check before proceeding |
| --- | --- | --- |
| 1 | Project discovery | Add the Rust CLI and compiler. Implement `tertium new <name>` with `targets: ["web"]`. Read `tertium.json` and discover paired `.t.json` and `.t.rs` files under `app/`. Reject invalid manifests, unpaired files, and existing output directories for `new`. Test the starter outside the Tertium checkout. |
| 2 | Routes and page contracts | Generate deterministic Rust modules and a route manifest from file paths. Cover `index`, URL-neutral groups, literal precedence, and required path parameters. Reject equivalent patterns even if their parameter names differ. Require explicit page access. Use declared Rust model types and action inputs as the source of the contract. |
| 3 | Compiler checks | Implement `tertium check` without a platform build. Validate messages against the pinned local schemas. Then check the component graph, catalog support, binding paths and types, and resolved action arguments. Test relative bindings inside a native A2UI `ChildList` template. |
| 4 | Generated Web project | Generate the module registration, typed dispatch, WASM entry point, and Web build files. Keep generated files outside app sources. Build with `tertium build web` and emit static files under `dist/web/`. Run the validation form through the generated path and remove its manual registration. |
| 5 | Web preview | Implement `tertium dev web` on port `3000`. Check each screen edit against the current compiled Rust contract. Refresh valid JSON edits without rebuilding WASM. For an invalid edit, keep the last valid screen and show the source error. Recheck the contract and rebuild WASM for Rust changes. |

### Compiler and host boundary

Use a small explicit Rust declaration for page metadata. Limit the first page attribute and model derive to the form and list fixtures. Do not infer contracts from method bodies. Derive the compiler contract from the same Rust declarations that the runtime uses. Generate typed calls and use Cargo to check them. Generate route metadata and constructors now. Leave route transitions to Milestone 4.

Replace the sample's hardcoded WASM entry point and Vite project path with generated files. Use the same generated registration for `check`, `build`, and `dev`. In preview, let a checked screen edit replace the startup screen, not the compiled action handlers. If an edit changes the Rust contract, require a Rust rebuild. This milestone does not promise to preserve drafts across a preview reload.

Report errors with the source file and relevant route, component, binding path, or action. Include the target for unsupported controls. Treat schema validity and renderer support as separate checks. Keep the Basic Catalog unchanged and keep renderer versions separate from the schema pin. Limit preview overrides to development builds. Release builds bundle checked screens and do not load new screen definitions at runtime.

### Exit checks

- **Web workflow:** From outside the repository, create a starter, run `tertium check`, and build it. Open the generated Web bundle in Chromium and Firefox. Do not edit the host or generated files.
- **Generated wiring:** Run the `AB` and `ABC` form test through generated dispatch. Check that the `/status` update preserves input and focus. Render a bound `ChildList` fixture with a relative text binding.
- **Diagnostics:** Reject a missing controller, missing access declaration, duplicate route, bad binding, wrong action payload, and unsupported control. Check that the message identifies the source and target where applicable.
- **Preview:** Change a label and check that the browser shows it without a Cargo or WASM build. Try an invalid binding and check that the last valid screen stays visible. Correct the edit and check that preview recovers.
- **Native follow-up:** Build the same starter on Android and iOS once their host gates clear. Use the same checked sources and generated registration. Run the shared form and list checks without app-specific host edits. Until then, record the full milestone as open.

Runtime navigation, protected-route handling, asynchronous page loads, custom controls, and the HTTP server stay in later milestones. Do not add a screen macro or fragment syntax.

## Milestone 3: Page state, asynchronous work, and storage

Source guides: [Pages](user/pages.md), [App lifecycle](user/app-lifecycle.md), and [System API](user/system-api.md).

1. Extend the session contract with snapshots, ordered update batches, and typed host requests. Define version checks, sequence recovery, and correlated results. Keep focus, selection, and drafts in the host. Do not replay effects during recovery.
2. Seed model-backed pages from Rust and call `load` once per page instance. Render a bound list with `ChildList` on all three targets. Exercise loading, populated, empty, and retry states.
3. Give sessions and page instances separate identities. Allow page requests to finish without blocking input. Patch only the changed data and discard late results for closed pages or sessions. Cancel obsolete work where possible.
4. Normalize foreground and background signals across hosts. Keep the route and in-memory draft on foreground return or view recreation. Treat a process restart as a new session. Do not promise a final save callback or replay pending actions.
5. Add typed key-value reads, writes, and deletes through host adapters. Distinguish missing data, invalid keys, encoding errors, quota limits, and unavailable storage. Leave cache, draft persistence, and recovery policy to the app.

**Exit check:** A slow list refresh never replaces a newer draft. A late response cannot update a reopened page. Foreground return does not reload the page or repeat a submission. All targets pass storage tests for read, write, delete, restart, and failure.

## Milestone 4: App shell, access checks, and links

Source guides: [Routing](user/routing.md), [Navigation](user/navigation.md), [Sign in and protect a page](user/auth.md), and [App lifecycle](user/app-lifecycle.md).

1. Match and decode URLs from the generated route manifest. Add typed navigation and a drawer with declared destinations. Reject drawer entries that require parameters. Keep stack and Back behavior in the host. Report committed routes to Rust.
2. Apply the app's Rust access hook for `Allow`, `SignInRequired`, and `Forbidden`. Keep the intended destination through app-owned sign-in. Check the policy again before opening it. Leave business authorization to the app and its backend.
3. Handle Android App Links, iOS Universal Links, and direct browser visits. Generate mobile link declarations and association files. Let the app team provide IDs, signing details, and the HTTPS origin. The app team publishes the files.
4. Give incoming links priority over an app-saved route and the default route. Apply the same access policy to cold starts, warm links, restored routes, and drawer navigation.

**Exit check:** The same record URL works on a cold launch, a warm launch, and in the browser without the app installed. A signed-out user returns to the intended record only if the policy allows it. Test denial, unknown URLs, Back, and destination replacement on each host.

## Milestone 5: Catalog extensions, themes, and localization

Source guides: [Layout](user/layout.md), [Custom controls](user/custom-controls.md), [Themes](user/themes.md), and [Pages](user/pages.md).

1. Generate host registration from one custom catalog declaration. Require an implementation for every selected target. Publish the supported Basic Catalog subset by target. Keep `Row` horizontal and `Column` vertical.
2. Build `DataGrid` as a Tertium control. Declare fields, summary fields, and row actions once. Show a table at wide widths and summary cards with access to the full record at narrow widths. Keep row identity, reading order, and focus across layout changes.
3. Supply a reusable performance chart for the banking workflow. Use standard controls for the date range. Update the chart, text summary, and accessible data view together. Do not add point selection, pan, or zoom.
4. Map shared light and dark theme tokens to the shell and renderer hooks. Honor system appearance, text size, contrast, visible focus, and usable touch targets. Keep platform defaults where controls lack optional typography or density hooks. Do not add per-control theme overrides.
5. Share translation resources and locale-aware formatting for left-to-right languages. Update labels and validation messages without losing input. Test names, roles, reading order, error announcements, and focus return with platform accessibility tools.

**Exit check:** All targets register the same controls without edits to generated projects. Wide and narrow views complete the same tasks. Keyboard and screen-reader checks pass where applicable. Test two left-to-right locales, long labels, large text, and both theme modes.

## Milestone 6: Reference apps and portability

1. Build the approval app from shared A2UI and Rust. Open a pending request, review it, and approve or reject it with a note. Show a correctable error and a success result. Exercise links, sign-in, draft retention, and saved filters.
2. Build the banking app from shared A2UI and Rust. Show balances, transactions, holdings, and cost basis. Open the full holding from a narrow summary card. Change the chart date range with standard controls.
3. Build both apps on all three targets. Add a route, move an action, and bind a field using only shared app sources. Rebuild native apps and check the Web preview for A2UI edits.
4. If a renderer lacks a feature, try a simpler shared flow first. Keep the required task accessible. Record a release blocker if the shared subset still cannot support the task.

**Exit check:** Both apps pass their tasks on all targets without app-specific controls or host edits. Check narrow layouts, keyboard use, screen readers, large text, and two left-to-right locales in both apps.

## Milestone 7: Optional HTTP server

Source guides: [HTTP server](user/http-server.md) and [Return JSON from a route](user/json-api.md). This work can proceed after milestone 2. It does not require a renderer or a running client.

1. Discover Rust handlers in `api/` and map them under `/api` by default. Support an explicit absolute path override. Reject duplicate method and path pairs. Serialize typed JSON responses.
2. Build an opt-in native executable with no renderer or WASM dependency. Keep server handlers and their private dependencies out of all client builds. Allow the server and clients to share data types without sharing secrets or device storage.
3. Call the app's request verifier before protected handlers. Return `401 Unauthorized` without a redirect or handler call if the request has no valid session. Do not use client page state to authenticate a request.

**Exit check:** Run the server separately. Check that `/api/time` returns public JSON. Check that `/api/whoami` returns the verified user and rejects an unverified request. Check the client builds for server-only code and dependencies.

## Milestone 8: Packaging and v1 release

1. Run clean builds from a fresh checkout with pinned toolchains and resolved dependencies. Check the devcontainer build and KVM emulator lane. Use macOS with Xcode for iOS build and signing.
2. Deploy the Web bundle with WASM MIME handling and route fallback. Exclude assets and API paths from that fallback. Install signed Android and iOS builds on devices. Test live HTTPS links and app-owned sign-in against the signed builds.
3. Test the developer guides from a fresh checkout or a generated app, as applicable. Update the draft commands and API examples to match the release. Publish the target and catalog support matrix, known limitations, and deployment instructions.
4. Review the [v1 release criteria](Tertium-Design.md#release-acceptance-criteria) against evidence from every target. Keep test results with the tested revision and renderer versions.

**Exit check:** Release only after every design criterion passes. A schema pass alone does not prove portability. An app-specific host patch does not count as a fix.

## After v1

The plan does not include more app languages or renderer targets, `FlexBox`, general fragment reuse, additional device capabilities, a hosted build service, or framework-owned offline sync. The [design roadmap](Tertium-Design.md#roadmap) tracks those proposals.
