# Tertium architecture: Milestones 1–5

Tertium builds a Web app from A2UI screens and Rust controllers. Rust runs as WebAssembly (WASM) on the browser main thread. The upstream A2UI React renderer shows the screens in the DOM. The app does not need a server to process actions.

Milestone 1 proved the action and update flow. Milestone 2 added `ttm`, source checks, and generated registration. Milestone 3 added page instances, async work, snapshot recovery, lifecycle, and local storage. Milestone 4 added typed routes, a Web drawer, route access checks, and direct links. Milestone 5 adds catalog extensions, a shared Web theme, and a localized portfolio sample.

## Parts and responsibilities

| Part | Responsibility | Source |
| --- | --- | --- |
| App sources | A `.t.json` file defines a screen and its bindings. The paired `.t.rs` file defines its model and actions. | [Validation form](samples/validation-form/app), [Approval sample](samples/approval-list/app), [Portfolio sample](samples/portfolio/) |
| CLI and compiler | `ttm` discovers pages. It checks screens against the pinned schemas and Rust contracts, then generates route and page wiring. | [CLI](crates/tertium-cli/src/main.rs), [Templates](crates/tertium-cli/templates/), [Compiler](crates/tertium-compiler/src) |
| Rust authoring API | `PageModel` describes field types. `#[tertium::page]` generates metadata and typed wrappers. `ActionContext` provides page updates, navigation, and calls to the host. | [Page macro](crates/tertium-macros/src/lib.rs), [Action context](crates/tertium/src/context.rs) |
| Runtime | The session matches routes and checks access. It owns the active route, page identity, committed app values, and pending work. | [Routing](crates/tertium-session/src/routing.rs), [Page runtime](crates/tertium-session/src/page.rs) |
| Web host | The WASM bridge carries JSON text. The host owns the event queue, drawer, and browser history. The renderer owns live input, focus, and selection. | [WASM bridge](hosts/web/bridge/src/lib.rs), [React host](hosts/web/src/react/host.tsx), [Web shell](hosts/web/src/react/shell.ts) |
| Web styles | One stylesheet defines shared tokens and styles for the shell and Tertium controls. The generated theme stylesheet supplies app token values. | [Shared CSS](hosts/web/src/react/tertium.css), [Theme template](crates/tertium-cli/templates/web/theme.css.j2) |

The session contract is version 3. It is separate from the pinned A2UI 1.0 wire protocol. The runtime returns model patches, not A2UI messages. The Web host translates patches to `updateDataModel`.

## From sources to a running page

`ttm new my-app` creates a Cargo project and a starter page. The project can live outside the Tertium checkout, but its dependencies still point there. `ttm check` discovers page pairs and rejects conflicting route patterns. It generates registration and route metadata under `.tertium/`. Cargo runs a local helper to extract the Rust contracts. The check does not build WASM or run Vite.

The [screen checker](crates/tertium-compiler/src/screen.rs) checks the A2UI schema, supported controls, child references, bindings, and action arguments. In a `ChildList`, a relative binding uses the item type. A page can use a JSON seed or opt into `seed = rust`. A Rust seed comes from `Default` and `Serialize`. It must match the model descriptor and cannot coexist with `createSurface.dataModel`.

`ttm build web` runs the same checks. The generated app bundles a checked screen and a Rust factory for each route. The factory registers the page's seed, load hook, and actions. The CLI copies the host and catalog into `.tertium/`, builds WASM with `wasm-pack`, and uses Vite to write `dist/web/`.

The Web host passes the committed page's screen to the A2UI message processor. It applies Rust seed values before it mounts the view. Rust runs `load` after the first view attaches to that page instance.

## Catalog extensions and Web styles

The [renderer support manifest](crates/tertium-compiler/support/renderers.json) lists the checked subset by target, renderer version, catalog ID, and component name. The compiler checks the wire schema separately from control support and Rust types. A component can exist in the upstream catalog without belonging to the checked subset.

An app lists local catalog files and their implementation entry points in `tertium.json`. The same list supplies the compiler with Rust binding types. An app control needs an entry point for each selected target. An entry point alone does not prove renderer support.

The compiler resolves schemas locally. An app's Web module exports one React implementation as its default export. The generated app checks that the registry contains the required Web support entries. It does not edit or replace the upstream Basic Catalog. `Row` stays horizontal and `Column` stays vertical.

The optional `theme` object in `tertium.json` supplies appearance, brand colors, text scale, and density. The [theme reader](crates/tertium-compiler/src/theme.rs) checks the token values before generation. The generated app imports a stylesheet with those values. The [shared stylesheet](hosts/web/src/react/tertium.css) defines shell and control styles. The host sets mode and density attributes on the app container. The browser applies the system palette with a media query, without changing the page or session.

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

The [Tertium catalog](catalogs/tertium/v1/catalog.json) adds `VisibilityContainer`, `DataGrid`, and `PerformancePlot`. The [visibility control](hosts/web/src/react/visibility.tsx) hides its child without changing the surface or clearing data. The hidden child takes no space and leaves the accessibility tree. If the child holds focus, the control moves focus to the page container.

The [grid](hosts/web/src/react/data-grid.tsx) binds one model with ordered fields, summary flags, and stable row IDs. At wide widths it uses an HTML table with a caption, column headers, and row headers. At narrow widths it uses a list of summary cards. Both use the same row actions and send the same `row_id` to Rust. When the layout changes, the control restores focus by row ID and action name. If the focused row disappears, the grid takes focus.

The [plot](hosts/web/src/react/performance-plot.tsx) draws a read-only line in SVG. The portfolio page supplies the accessible data list and summary with Basic Catalog controls. Rust selects one range and updates the SVG series, the list, and the summary in one batch.

The portfolio sample keeps messages, formatting, and the active locale in Rust. The language action updates bound labels, formatted values, and the current error without writing to draft fields. The Web host reads the committed `/languageTag` and sets the page wrapper language. This changes pronunciation metadata without a second locale in the host or a new session event.

`ttm dev web` serves checked screens on port `3000`. A valid label edit reloads the browser without rebuilding WASM. An invalid edit shows a diagnostic and keeps the last valid screens. Rust edits trigger another contract check and WASM build. A change to compiled wiring, a local catalog, or `tertium.json` can require a preview restart. A preview reload does not keep the live draft. Release builds do not use preview overrides.

## Tests and limits

The [Rust session tests](crates/tertium-session/tests/) cover ordering, recovery, stale results, and route entry. The [generated form test](hosts/web/tests/generated-app.mjs) covers app control registration, typed actions, conditional sections, `ChildList`, and preview. The [approval sample test](hosts/web/tests/approval-list.mjs) covers routing, access, history, storage, and lifecycle. The [portfolio test](hosts/web/tests/portfolio.mjs) covers grid reflow, row action dispatch, plot updates, themes, and a language change with live input.

Milestone 5 is a Web checkpoint. The native hosts, link declarations, and signed-device tests remain open. Manual screen-reader checks remain open. See the [renderer notes](docs/Renderer-Candidates.md) and the [Milestone 5 plan](docs/Plan.md#milestone-5-catalog-extensions-themes-and-localization). The [v1 release criteria](docs/Tertium-Design.md#release-acceptance-criteria) stay unchanged.
