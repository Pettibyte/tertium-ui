# Tertium architecture: Milestones 1–4

Tertium builds a Web app from A2UI screens and Rust controllers. Rust runs as WebAssembly (WASM) on the browser main thread. The upstream A2UI React renderer shows the screens in the DOM. The app does not need a server to process actions.

Milestone 1 proved the action and update flow. Milestone 2 added `ttm`, source checks, and generated registration. Milestone 3 added page instances, async work, snapshot recovery, lifecycle, and local storage. Milestone 4 adds typed routes, a Web drawer, route access checks, and direct links.

## Parts and responsibilities

| Part | Responsibility | Source |
| --- | --- | --- |
| App sources | A `.t.json` file defines a screen and its bindings. The paired `.t.rs` file defines its model and actions. | [Validation form](samples/validation-form/app), [Approval sample](samples/approval-list/app) |
| CLI and compiler | `ttm` discovers pages. It checks screens against the pinned schemas and Rust contracts, then generates route and page wiring. | [CLI](crates/tertium-cli/src/main.rs), [Templates](crates/tertium-cli/templates/), [Compiler](crates/tertium-compiler/src) |
| Rust authoring API | `PageModel` describes field types. `#[tertium::page]` generates metadata and typed wrappers. `ActionContext` provides page updates, navigation, and calls to the host. | [Page macro](crates/tertium-macros/src/lib.rs), [Action context](crates/tertium/src/context.rs) |
| Runtime | The session matches routes and checks access. It owns the active route, page identity, committed app values, and pending work. | [Routing](crates/tertium-session/src/routing.rs), [Page runtime](crates/tertium-session/src/page.rs) |
| Web host | The WASM bridge carries JSON text. The host owns the event queue, drawer, and browser history. The renderer owns live input, focus, and selection. | [WASM bridge](hosts/web/bridge/src/lib.rs), [React host](hosts/web/src/react/host.tsx), [Web shell](hosts/web/src/react/shell.ts) |

The session contract is version 3. It is separate from the pinned A2UI 1.0 wire protocol. The runtime returns model patches, not A2UI messages. The Web host translates patches to `updateDataModel`.

## From sources to a running page

`ttm new my-app` creates a Cargo project and a starter page. The project can live outside the Tertium checkout, but its dependencies still point there. `ttm check` discovers page pairs and rejects conflicting route patterns. It generates registration and route metadata under `.tertium/`. Cargo runs a local helper to extract the Rust contracts. The check does not build WASM or run Vite.

The [screen checker](crates/tertium-compiler/src/screen.rs) checks the A2UI schema, supported controls, child references, bindings, and action arguments. In a `ChildList`, a relative binding uses the item type. A page can use a JSON seed or opt into `seed = rust`. A Rust seed comes from `Default` and `Serialize`. It must match the model descriptor and cannot coexist with `createSurface.dataModel`.

`ttm build web` runs the same checks. The generated app bundles a checked screen and a Rust factory for each route. The factory registers the page's seed, load hook, and actions. The CLI copies the host and catalog into `.tertium/`, builds WASM with `wasm-pack`, and uses Vite to write `dist/web/`.

The Web host passes the committed page's screen to the A2UI message processor. It applies Rust seed values before it mounts the view. Rust runs `load` after the first view attaches to that page instance.

## Routes, history, and access

The compiler discovers routes from page file paths. It removes URL-neutral groups and treats `index` as the directory route. The generated route table uses Rust to match paths and format URLs. The matcher gives literal segments priority and decodes each path segment once. The generator emits destination structs with named, typed parameters. An action can call `ctx.navigate` without building a URL or matching on all routes.

On startup, an explicit link takes priority over a saved destination and `/`. A direct Web visit to a non-root path supplies an explicit link. An app can set `startup: true` in `tertium.json`. Its `startup` callback can read a saved path through the existing storage API. Tertium does not save routes, sign-in state, or drafts. The Web server needs an `index.html` fallback for client routes, not for assets or APIs.

The host sends navigation through the same session queue as page actions. Rust checks access before it creates the destination page. The host updates browser history and reports the commit. Back and Forward go through the same access check. Rust keeps one active route, not a second stack. A page change invalidates the old page instance. The host then removes the old view and cancels its requests.

The app supplies a synchronous policy for protected pages. The policy can allow entry, request sign-in, or deny entry. The session holds one pending destination during sign-in. The app verifies sign-in, updates its state, and asks Tertium to resume. The session checks access again before it opens the destination. The framework does not check access before each page action or authenticate backend requests. The app and its backend still authorize business actions.

## Events, updates, and recovery

The renderer resolves input into action arguments at the time of the action. It does not send each keystroke to Rust. The runtime checks the page, surface, and action source before a generated wrapper decodes the arguments. Async handlers can wait for host results without blocking input. `ActionContext` copies committed values and publishes explicit patches. It does not lend mutable model state across an `await`.

A batch carries a session ID, sequence number, page-scoped patches, and typed host requests. The host applies patches together before it starts requests. It advances the sequence watermark after it hands off the batch, without waiting for results. Duplicate batches do not start requests again.

On a sequence gap within a page, the host reads a snapshot. It applies committed values without replacing live drafts or remounting surviving controls. The runtime interrupts requests from skipped batches that the host did not start. Requests that already started can finish. The host resumes at the snapshot sequence. If a gap interrupts a route commit, the host closes the session instead of replaying a history change.

Each page opening gets a new instance ID. The route and A2UI surface ID can stay the same. The runtime accepts a result only for the live session, the live page instance, and a matching pending request. Cancellation cannot reverse an operation that already completed.

## Lifecycle and local storage

The host reads `document.visibilityState` at startup and listens for `visibilitychange`. It reports transitions without duplicates. Foreground return keeps the current route and draft. It does not rerun `load` or repeat actions. A recreated React view attaches to the same session and renderer model. The host does not restore focus after a view remount.

A browser reload opens a new session. The framework does not restore unsaved drafts or replay actions. The [approval sample](samples/approval-list/README.md) can save the list as its start page. The list can also save one filter and read it on page load.

Rust controllers use `System::storage()` for typed `get`, `set`, and `remove` calls. The Web adapter uses namespaced `localStorage` on the current origin. The Rust calls are async, but browser storage access blocks the main thread. An absent key is not an error. Storage does not guarantee that data persists, and it is not a secret store.

## Rendering and preview

The [validation form](samples/validation-form) updates `/status` without changing `/reference`. The [approval list](samples/approval-list) uses a timer fixture and a `ChildList` to show loading, populated, empty, and retry states. A refresh copies the filter from the action. Its result updates `/rows` and `/status`, not the current filter, focus, or selection.

The [Tertium catalog](catalogs/tertium/v1/catalog.json) adds `VisibilityContainer` without changing the Basic Catalog. Its Boolean binding can hide the child without changing the surface. If the child holds focus, the [React control](hosts/web/src/react/visibility.tsx) moves focus to the page container. The hidden child takes no space and leaves the accessibility tree. Its bound values remain in the model.

`ttm dev web` serves checked screens on port `3000`. A valid label edit reloads the browser without rebuilding WASM. An invalid edit shows a diagnostic and keeps the last valid screens. Rust edits trigger another contract check and WASM build. A change to compiled wiring can require a preview restart. A preview reload does not keep the live draft. Release builds do not use preview overrides.

## Tests and limits

The [Rust session tests](crates/tertium-session/tests/) cover ordering, recovery, stale results, and route entry. The [generated form test](hosts/web/tests/generated-app.mjs) covers typed actions, conditional sections, `ChildList`, and preview. The [approval sample test](hosts/web/tests/approval-list.mjs) covers routing, access, history, storage, and lifecycle in Chromium and Firefox. It also checks a preview edit on a non-index route in Chromium. The manual screen-reader checks remain open.

Milestone 4 is a Web checkpoint. The native hosts, link declarations, and signed-device link tests remain open. Durable effect replay and offline sync are out of scope. See the [renderer notes](docs/Renderer-Candidates.md) and the [Milestone 4 plan](docs/Plan.md#milestone-4-app-shell-access-checks-and-links). The [v1 release criteria](docs/Tertium-Design.md#release-acceptance-criteria) stay unchanged.
