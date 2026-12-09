# Tertium architecture: Milestones 1–3

Tertium builds a Web app from A2UI screens and Rust controllers. Rust runs as WebAssembly (WASM) on the browser main thread, not in a worker. The upstream A2UI React renderer shows the screens in the DOM. The app does not need a server to process actions.

Milestone 1 proved the action and update flow with manual registration. Milestone 2 added `ttm`, source checks, and generated registration. Milestone 3 added page instances, asynchronous work, snapshot recovery, lifecycle handling, and local storage to the Web host.

## Parts and responsibilities

| Part | Responsibility | Source |
| --- | --- | --- |
| App sources | A `.t.json` file defines a screen and its bindings. The paired `.t.rs` file defines its model and actions. | [Validation form](samples/validation-form/app), [Approval list](samples/approval-list/app) |
| CLI and compiler | `ttm` creates projects and coordinates checks, builds, and preview. The compiler discovers pages and checks screens against the pinned schemas and Rust contracts. | [CLI](crates/tertium-cli/src/main.rs), [Compiler](crates/tertium-compiler/src) |
| Rust authoring API | `PageModel` describes field types. `#[tertium::page]` generates compiler metadata and typed wrappers. `ActionContext` gives async handlers page-scoped updates and access to host requests. | [Page macro](crates/tertium-macros/src/lib.rs), [Action context](crates/tertium/src/context.rs) |
| Runtime | The app session owns page identity, committed app values, and pending work. It returns ordered batches and state-only snapshots. | [Session](crates/tertium-session/src/lib.rs), [Page runtime](crates/tertium-session/src/page.rs) |
| Web host | The WASM bridge carries JSON text. The React adapter owns the event queue and renderer. The renderer owns live input, focus, and selection. | [WASM bridge](hosts/web/bridge/src/lib.rs), [React adapter](hosts/web/src/react/host.tsx), [Host requests](hosts/web/src/requests.ts) |

The session contract is version 2. It is separate from the pinned A2UI 1.0 wire protocol. The runtime returns model patches, not A2UI messages. The Web host translates them to `updateDataModel`, so the runtime does not depend on the renderer or WASM bindings.

## From sources to a running page

`ttm new my-app` creates a Cargo project and a starter page. The project can live outside the Tertium checkout, but its dependencies still point there. `ttm check` discovers page pairs and rejects conflicting route patterns. It writes registration and route metadata under `.tertium/`. Cargo runs a local helper to extract the access declaration, model types, action inputs, and any Rust seed. The check does not build WASM or run Vite. See the [generator](crates/tertium-cli/src/generate.rs).

The [screen checker](crates/tertium-compiler/src/screen.rs) checks the A2UI schema, supported controls, child references, bindings, and action arguments. A relative binding inside a `ChildList` uses the item type. A diagnostic identifies the screen and the component or binding that failed. A page can keep its JSON seed or opt into `seed = rust`. A Rust seed comes from `Default` and `Serialize`, must match the model descriptor, and cannot coexist with `createSurface.dataModel`.

`ttm build web` runs the same checks. The generated entry point bundles the public index screen and registers its seed, load hook, and actions as applicable. Other pages contribute route metadata, but the Web host does not open them. The CLI copies the host and catalog into `.tertium/`, builds WASM with `wasm-pack`, and uses Vite to write `dist/web/`.

The browser opens a session and reads its startup snapshot. The React adapter passes the bundled screen to the A2UI message processor and applies Rust seed values before it mounts the view. If the page declares `load`, Rust runs it after the first view attaches to that page instance.

## Events, updates, and recovery

The renderer resolves input into action arguments at the time of the action. It does not send each keystroke to Rust. The host puts actions, lifecycle events, and host results in one queue per session. The runtime checks the page, surface, and action source before a generated wrapper decodes the arguments. Async handlers can wait for host results without blocking input or other events. `ActionContext` copies committed values and publishes explicit patches. It does not lend mutable model state across an `await`.

A batch carries a session ID, sequence number, page-scoped patches, and typed host requests. The host applies patches together before it starts requests. It advances its sequence watermark after it hands off the entire batch, without waiting for results. Duplicate batches do not start requests again.

On a sequence gap, the host pauses dispatch and reads a snapshot. The snapshot contains the current page identity, committed app values, and sequence. The host applies those values without overwriting live drafts or remounting surviving controls. The runtime interrupts requests from skipped batches that the host never started. Requests that already started can finish. The host advances the watermark to the snapshot sequence and resumes without replaying actions or requests.

A session ID identifies the running app. Each page opening gets a new page instance ID. The screen and surface ID can stay the same. The runtime accepts a result only for the live session, the live page instance, and a matching pending request. Closing or reopening invalidates the old page before the host cancels obsolete work. Cancellation cannot reverse an operation that already completed.

## View lifecycle and local storage

The host reads `document.visibilityState` at startup and listens for `visibilitychange`. It reports transitions without duplicates. Foreground return keeps the current page and draft. It does not rerun `load` or repeat actions. A recreated React view attaches to the same session and renderer model. The host does not restore focus after a remount.

A browser reload opens a new session and page. The framework does not restore unsaved drafts or replay pending actions. The app decides which values to save and read back. The [approval list](samples/approval-list/README.md) explicitly saves one filter preference and reads it on startup.

Rust controllers use `System::storage()` for typed `get`, `set`, and `remove` calls. The Web adapter uses `localStorage` under an app namespace on the current origin. The Rust calls are async, but browser storage access is synchronous on the main thread. An absent key is not an error, and removing an absent key succeeds. Invalid keys, JSON encoding or decoding errors, quota limits, and unavailable storage remain distinct. Browser data can disappear, and the store is not for secrets.

## Rendering and preview

The [validation form](samples/validation-form) returns a patch to `/status` without changing `/reference`. The [approval list](samples/approval-list) uses a timer fixture and a `ChildList` to show loading, populated, empty, and retry states. A refresh uses a copy of the filter from the action. Its result updates `/rows` and `/status`, not the current filter, focus, or selection.

The [Tertium catalog](catalogs/tertium/v1/catalog.json) adds `VisibilityContainer` without changing the Basic Catalog. A patch changes its `visible` binding without replacing the surface. If the child holds focus, the [React control](hosts/web/src/react/visibility.tsx) moves focus to the app container before it hides the child. The child takes no space and leaves the accessibility tree. Its bound values remain in the model. Other renderers need their own compatible implementation.

`ttm dev web` serves a checked screen on port `3000`. A valid label edit reloads the browser without rebuilding WASM. An invalid edit shows a diagnostic and keeps the last valid screen. Rust edits trigger another contract check and WASM build. Changes to the surface ID or action sources alone require a preview restart. A preview reload does not keep the live draft.

## Tests and limits

The [Rust session tests](crates/tertium-session/tests/page_session.rs) cover ordering, recovery, and stale results. The [generated form test](hosts/web/tests/generated-app.mjs) covers typed actions, conditional sections, `ChildList`, and preview. The [approval list test](hosts/web/tests/approval-list.mjs) covers slow refresh, view recreation, recovery, and storage in Chromium and Firefox. The [offline check](scripts/check-a2ui.py) checks the upstream hashes and Milestone 1 wire fixtures. The manual screen-reader announcement check remains open.

Milestone 3 is a Web checkpoint. Android and iOS verification remains open. Runtime routing, sign-in, durable effect replay, and offline sync are outside this checkpoint. See the [renderer notes](docs/Renderer-Candidates.md) and the [development plan](docs/Plan.md#milestone-3-page-state-asynchronous-work-and-storage). The [v1 release criteria](docs/Tertium-Design.md#release-acceptance-criteria) stay unchanged.
