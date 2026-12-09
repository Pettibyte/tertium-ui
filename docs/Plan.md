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

The Web workflow is implemented. The development CLI creates, checks, builds, and previews a Web app. It reuses the Milestone 1 runtime, WASM bridge, and React adapter. The generated starter uses the validation form with generated registration.

### Scope and target gates

The generated starter runs from a separate app directory and references the local Tertium checkout. Stand-alone packaging is outside this milestone. Android remains blocked at the parser. iOS still needs a SwiftUI host and a Mac test. The [renderer notes](Renderer-Candidates.md) track these gaps. The three-target exit check remains open.

### Web implementation

| Deliverable | What it does |
| --- | --- |
| Project discovery | `ttm new <name>` creates a Web starter. The compiler reads `tertium.json` and finds paired `.t.json` and `.t.rs` files under `app/`. It rejects invalid manifests and unpaired files. |
| Routes and page contracts | The CLI generates Rust modules and route metadata from file paths. Discovery handles `index`, URL-neutral groups, literal precedence, and required path parameters. It rejects equivalent route patterns. Rust declarations define page access, model types, and action inputs. |
| Compiler checks | `ttm check` validates against pinned local schemas without a platform build. It checks component references, supported controls, binding types, action arguments, `ChildList` scopes, and `VisibilityContainer` properties. |
| Generated Web project | `ttm build web` generates registration, typed dispatch, and the WASM entry point. It builds static files under `dist/web/`. The Milestone 1 example remains a separate host regression test. |
| Web preview | `ttm dev web` serves on port `3000`. Valid screen edits refresh without a WASM rebuild if registration stays the same. Invalid edits show a diagnostic and leave the last valid screen available. Rust changes trigger a new contract check and WASM build. |

### Compiler and host boundary

Use a small explicit Rust declaration for page metadata. Limit `#[tertium::page]` and the `PageModel` derive to the form and list fixtures. Do not infer contracts from method bodies. Derive the compiler contract from the same Rust declarations that the runtime uses. Generate typed calls and use Cargo to check them. Generate route metadata and constructors now. Leave route transitions to Milestone 4.

Generate the WASM entry point and Vite project path for new apps. Use the same generated registration for `check`, `build`, and `dev`. In preview, let a checked screen edit replace the startup screen, not the compiled action handlers. If an edit changes the Rust contract, require a Rust rebuild. This milestone does not promise to preserve drafts across a preview reload.

Report errors with the source file and relevant route, component, binding path, or action. Include the target for unsupported controls. Treat schema validity and renderer support as separate checks. Keep the Basic Catalog unchanged and keep renderer versions separate from the schema pin. Limit preview overrides to development builds. Release builds bundle checked screens and do not load new screen definitions at runtime.

### Conditional sections

The feasibility check passed in Chromium and Firefox. `VisibilityContainer` uses a `visible` Boolean binding and a `child` component reference. The [Tertium catalog](../catalogs/tertium/v1/catalog.json) defines this contract. A screen selects it with `@catalogId` alongside the unchanged Basic Catalog.

The [React implementation](../hosts/web/src/react/visibility.tsx) registers the control with the A2UI React renderer. It uses React hooks and is not an implementation for Lit or Angular. Those renderers can share the catalog definition but need a compatible control implementation.

The browser tests changed `visible` with `updateDataModel` on the existing surface. The hidden field took no space and left the accessibility tree. The app container received focus when the hidden field held it. The field showed its previous draft when it returned. Manual screen-reader testing remains open.

### Verification and follow-up

- **Web build passed.** The generated app ran from outside the checkout in Chromium and Firefox without host edits. The browser tests covered generated form dispatch, a bound `ChildList`, and validation for the selected mode.
- **Compiler checks passed.** Rust tests cover missing sources and access declarations, duplicate routes, invalid bindings and action payloads, unsupported controls, and invalid visibility bindings or child references.
- **Web preview passed.** A label edit refreshed preview without a WASM rebuild. An invalid binding kept the last valid screen and showed the source error. The preview recovered after the next valid edit.
- **Native follow-up remains open.** Build the same starter on Android and iOS after their host gates clear. Run the form, conditional section, and list checks without app-specific host edits.

Runtime navigation, protected-route handling, asynchronous page loads, general custom-control support, and the HTTP server stay in later milestones. `VisibilityContainer` is the only custom control in this milestone. Do not add a screen macro or fragment syntax.

## Milestone 3: Page state, asynchronous work, and storage

Source guides: [Pages](user/pages.md), [App lifecycle](user/app-lifecycle.md), and [System API](user/system-api.md).

### Scope and target gates

The first checkpoint is Web in Chromium and Firefox. One generated app opens a public index page. The user guides are drafts, not API commitments. Routing, sign-in, durable effect replay, and offline sync are outside this milestone.

Native verification stays open. AndroidX rejected the pinned A2UI 1.0 wire protocol. iOS still needs a SwiftUI host and a Mac test. Keep both gaps in the [renderer notes](Renderer-Candidates.md). The Web checkpoint does not change the [v1 release criteria](Tertium-Design.md#release-acceptance-criteria).

### 1. Session contract and recovery

**Code and dependencies.** Extend `crates/tertium-session/src/lib.rs`, then `hosts/web/bridge/src/lib.rs` and `hosts/web/src/react/host.tsx`. Start from the Milestone 2 typed dispatch and keep the renderer independent of WASM bindings. Keep the session version separate from A2UI 1.0. Reject version mismatches before opening the surface. Storage is the only host capability in this checkpoint. It does not need a negotiation framework.

One queue per session orders actions, lifecycle events, and request results. The runtime returns batches without synchronous callbacks into the host. A batch contains a session ID, a sequence number, page-scoped patches, and typed requests. Request IDs correlate results with pending requests. The wire format specifies tags, missing versus null fields, and lossless ID and sequence encodings. The checkpoint uses fixed queue limits and one timeout policy with typed errors.

The host applies each contiguous batch as one UI transaction. It then hands all requests to the adapter before it advances the sequence watermark. Handoff does not wait for results or dispatch them back into Rust. An adapter start error becomes a queued result. The host ignores batches at or below the watermark. If the host cannot finish a handoff, it closes the session instead of retrying that batch.

On a gap, the host pauses dispatch and takes a state-only snapshot with the current page ID, app-owned model values, and sequence. It applies those values in place, without overwriting live drafts or remounting surviving controls. The runtime interrupts pending requests with a batch sequence above the watermark and at or below the snapshot sequence. The host did not hand off those requests. Requests already handed off can finish. The host advances the watermark to the snapshot sequence and resumes dispatch without replaying requests.

A snapshot never runs `load` or repeats an action. This prevents repeat starts in the live session. It does not guarantee exactly-once external operations or retry a write with an unknown outcome.

**Tests.** Rust tests cover version rejection, batch order, snapshot state, and interrupted, duplicate, and wrong-type results. A browser test injects a gap and a duplicate through the Web adapter. It checks that a started request finishes once, a skipped request never starts, and recovery keeps the focused field and draft.

### 2. Page instances and async handlers

**Code and dependencies.** Build on step 1 in `tertium-session`, the `tertium` API, `tertium-macros`, `tertium-compiler/src/screen.rs`, and `tertium-cli/src/generate.rs`. Today the macro accepts synchronous `Updates`, and `PageModel` supplies a descriptor only. Generated Web wiring opens the index and registers handlers. Extend it to create a page instance and register its load hook. Keep existing synchronous actions and JSON-seeded forms working.

Each app session has its own ID. Each page open allocates a new instance ID, even for the same route and A2UI surface ID. For a Rust-seeded page, generate the initial model from `Default` and `Serialize`. Check that its serialized shape matches the compiler descriptor. Reject competing JSON seed data for that page. Keep generated registration and the checked preview screen compatible. Release builds still use bundled screens.

Rust runs `load` once after the page model and initial snapshot exist. The runtime starts the hook after the host attaches the initial view for that instance. Async actions and `load` use a typed page-scoped context. The context publishes explicit field updates without lending mutable model state across an `await`. The runtime accepts other events while a future waits. This checkpoint does not add a general task scheduler. The compiler keeps context and hook parameters out of the A2UI action payload.

On page or session close, the runtime invalidates its identity before it cancels tasks and asks adapters to abort pending work where possible. It accepts a result only for a live session, the intended live page, and a pending request with the matching result type. The first valid terminal result consumes the request. Late task updates get the same page identity check. Cancellation cannot undo work that an adapter or server already completed.

**Tests.** Rust tests drive a pending load, dispatch another action, and close and reopen the same startup page before the old load completes. Check fresh IDs, one load per instance, and no old patches. Add compiler tests for bad hook signatures, seed conflicts, and wrong action arguments. In the browser, use a test-only close and reopen of the startup page, not a router.

### 3. Shared approval list

**Code and dependencies.** After step 2, add one shared A2UI screen and Rust controller as a generated-build sample. Reuse the compiler's `ChildList` checks and the generated-app browser harness in `hosts/web/tests/generated-app.mjs`. Keep the Basic Catalog unchanged.

An app-owned test service controls when the list completes and what it returns. The same sample exercises async Rust handlers, WASM, and React without a network dependency. Step 5 exercises the host-request path with storage. A reusable HTTP capability is outside this checkpoint and does not block routing or the optional HTTP server.

The list shows loading, populated, empty, and retry states. Allow one list request per page at a time, but keep the filter editable. Each request uses the filter captured at its start. Its completion patches only `/rows` and `/status`. The host keeps input, focus, and selection outside that update.

**Tests.** Rust tests check all four transitions, retry, one in-flight request, and patch paths. Browser tests hold a refresh, change the filter, and select part of the new text. Release the response and check the rows, field value, focus, and selection range. Check that the next refresh uses the new filter. Check the visible retry message and record a screen-reader check of its announcement separately.

### 4. Foreground return and view recreation

**Code and dependencies.** Build on steps 1 and 2 in `host.tsx` and the bootstrap in `tertium-cli/src/generate.rs`. Split view detach from session close and WASM `free()`. Keep the session and renderer model alive outside the React view. Use initial `document.visibilityState` and deduplicated `visibilitychange` transitions. Keep lifecycle events internal for this checkpoint.

Foreground return keeps the current page and draft. It does not rerun `load`, repeat an action, or cancel all pending requests. A recreated view attaches to the same page and renderer model. There is no separate draft store or focus restoration after remount.

A browser reload or discarded-tab restart opens a new session and page. The framework does not restore drafts, replay actions, or promise a final save callback.

**Tests.** Rust tests check ordered lifecycle events and no automatic loads or requests on return. Browser tests exercise visibility transitions and view detach and reattach. Check the page identity, draft, and load and action counts. Reload and check for a new session and page without the unsaved draft.

### 5. Typed key-value storage

**Code and dependencies.** Use step 1 for typed host requests and step 2 for async controller calls. Add the Rust API in `tertium` and the Web adapter under `hosts/web/src/`. Include the adapter in generated builds. Offer async `get::<T>`, `set`, and `remove` with Serde JSON values. A missing key returns `Ok(None)`. Removing an absent key succeeds. Distinguish invalid keys, encode and decode errors, quota limits, and unavailable storage. A corrupt value is not missing data. A failed write leaves the current draft usable and does not report success.

Use namespaced `localStorage` for small values. The generated host supplies a stable app namespace across reloads. Namespace migration is outside this checkpoint. This backend needs no database setup, but browser calls block the UI thread even though Rust awaits the result. Keep stored values small. Map browser quota and blocked-store errors to the typed API without a silent memory fallback. The browser can clear storage, and the API is not a secret store.

The list example explicitly saves one filter preference and shows it after reload. The app reads this value from storage. The framework does not restore the unsaved draft. After deletion, the next reload shows the default preference.

**Tests.** Rust tests use a fake host for typed round trips, missing values, validation, codec errors, and typed failures. Browser tests check real writes, reads, and deletes across reload on the same origin. Inject quota and unavailable-store failures at the Web adapter and check that both reach Rust without changing the current draft.

### Exit checks

**Web checkpoint.** Run the Rust and compiler tests and the generated app in Chromium and Firefox. Record the results for recovery without repeat effects, stale-result rejection, async list states, input preservation, lifecycle, and storage. Keep the generated form and preview tests as regressions.

**Native verification remains open.** After the renderer gates clear, run the same shared example on Android and iOS without app-specific host edits. Check list rendering, lifecycle and view recreation, late results, and storage read, write, delete, restart, and failure. Record the evidence by target.

## Milestone 4: App shell, access checks, and links

Source guides: [Routing](user/routing.md), [Navigation](user/navigation.md), [Sign in and protect a page](user/auth.md), and [App lifecycle](user/app-lifecycle.md).

1. Match and decode URLs from the generated route manifest. Add typed navigation and a drawer with declared destinations. Reject drawer entries that require parameters. Keep stack and Back behavior in the host. Report committed routes to Rust.
2. Apply the app's Rust access hook for `Allow`, `SignInRequired`, and `Forbidden`. Keep the intended destination through app-owned sign-in. Check the policy again before opening it. Leave business authorization to the app and its backend.
3. Handle Android App Links, iOS Universal Links, and direct browser visits. Generate mobile link declarations and association files. Let the app team provide IDs, signing details, and the HTTPS origin. The app team publishes the files.
4. Give incoming links priority over an app-saved route and the default route. Apply the same access policy to cold starts, warm links, restored routes, and drawer navigation.
5. Move static starter and Web files out of `generate.rs`. Use MiniJinja for text that needs substitutions or branches. Use `quote!` for generated Rust and `serde_json` for JSON. Defer a shared template system until a second host needs it.

**Exit check:** The same record URL works on a cold launch, a warm launch, and in the browser without the app installed. A signed-out user returns to the intended record only if the policy allows it. Test denial, unknown URLs, Back, and destination replacement on each host. Check that `ttm new`, `ttm check`, `ttm build web`, and `ttm dev web` still work after the file extraction.

## Milestone 5: Catalog extensions, themes, and localization

Source guides: [Layout](user/layout.md), [Custom controls](user/custom-controls.md), [Themes](user/themes.md), and [Pages](user/pages.md).

1. Generate host registration from one custom catalog declaration. Require an implementation for every selected target. Replace the compiler's hard-coded control list with a versioned support manifest for each renderer. Key each entry by catalog ID and component name. Test the manifest against renderer registration. Do not infer support from filenames or catalog entries alone. Publish the supported Basic Catalog subset by target. Keep `Row` horizontal and `Column` vertical.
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
