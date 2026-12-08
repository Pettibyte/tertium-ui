# Tertium architecture: Milestones 1 and 2

Tertium builds a Web app from A2UI screens and Rust controllers. Rust runs as WebAssembly (WASM) in the browser. The upstream A2UI React renderer shows the screens in the DOM. The app does not need a server to process actions.

Milestone 1 proved the action and update flow with manual registration. Milestone 2 added `ttm`, source checks, and generated registration. The [Milestone 1 sample](samples/validation-form/src/lib.rs#L32) remains a regression test for the same runtime and host.

## Parts and responsibilities

| Part | Responsibility | Source |
| --- | --- | --- |
| App sources | The `.t.json` file defines a screen and its bindings. The paired `.t.rs` file defines Rust actions and page types. | [Screen example](samples/validation-form/app/index.t.json#L1), [`crates/tertium-cli/src/generate.rs:16`](crates/tertium-cli/src/generate.rs#L16) (starter controller) |
| CLI | `ttm` creates projects and coordinates checks, builds, and preview. | [`crates/tertium-cli/src/main.rs:22`](crates/tertium-cli/src/main.rs#L22) |
| Compiler | The compiler finds pages and checks screens against local A2UI schemas and Rust contracts. | [`crates/tertium-compiler/src/project.rs:87`](crates/tertium-compiler/src/project.rs#L87), [`crates/tertium-compiler/src/screen.rs:16`](crates/tertium-compiler/src/screen.rs#L16) |
| Rust authoring API | `PageModel` describes Rust types. `#[tertium::page]` generates metadata and typed action wrappers from the same Rust declarations. | [`crates/tertium/src/lib.rs:74`](crates/tertium/src/lib.rs#L74), [`crates/tertium-macros/src/lib.rs:158`](crates/tertium-macros/src/lib.rs#L158) |
| Runtime | A Tertium app session is one instance of the runtime. It holds the startup surface and the registered action handlers until the host closes it. | [`crates/tertium-session/src/lib.rs:102`](crates/tertium-session/src/lib.rs#L102) |
| Web host | The WASM bridge carries JSON text. The React adapter owns the renderer and converts model patches to A2UI messages. The renderer owns the live input values. | [`hosts/web/bridge/src/lib.rs:42`](hosts/web/bridge/src/lib.rs#L42), [`hosts/web/src/react/host.tsx:22`](hosts/web/src/react/host.tsx#L22) |

The app session version and A2UI wire version are separate. The app session returns model patches, not A2UI messages. This boundary keeps the Rust runtime independent of React and WASM. See [`crates/tertium-session/src/lib.rs:15`](crates/tertium-session/src/lib.rs#L15).

## Create and check an app

1. `ttm new my-app` writes `tertium.json`, a Cargo project, and a starter page. The new project can live outside the Tertium checkout. Its Cargo dependencies still point to that checkout. [`crates/tertium-cli/src/generate.rs:40`](crates/tertium-cli/src/generate.rs#L40)
2. `ttm check` discovers the screen and controller pairs under `app/`. The compiler derives route patterns from file paths and rejects conflicts. [`crates/tertium-compiler/src/project.rs:87`](crates/tertium-compiler/src/project.rs#L87)
3. The CLI writes Rust registration and route metadata under `.tertium/`. Cargo runs a local helper to extract the access declaration, model types, and action inputs. The same Rust declarations supply the action wrappers. [`crates/tertium-cli/src/generate.rs:105`](crates/tertium-cli/src/generate.rs#L105), [`crates/tertium-macros/src/lib.rs:158`](crates/tertium-macros/src/lib.rs#L158)
4. The compiler checks each `createSurface` against the pinned A2UI schemas and the component catalog. Then it checks child references, Web support, bindings, and action arguments. Inside a `ChildList` template, a relative binding uses the item type. [`crates/tertium-compiler/src/schema.rs:109`](crates/tertium-compiler/src/schema.rs#L109), [`crates/tertium-compiler/src/screen.rs:20`](crates/tertium-compiler/src/screen.rs#L20)
5. If a field binds to `/missing`, the CLI reports the screen path, the component, and the bad binding. The check does not build WASM or run Vite. [`crates/tertium-cli/src/main.rs:69`](crates/tertium-cli/src/main.rs#L69), [`crates/tertium-cli/tests/starter.rs:25`](crates/tertium-cli/tests/starter.rs#L25)

## Build and open the app

1. `ttm build web` runs the same checks. The current host opens only the public index page at `/`. Other pages contribute route metadata but do not open in the browser. [`crates/tertium-cli/src/main.rs:22`](crates/tertium-cli/src/main.rs#L22)
2. The generated Rust entry point bundles the index screen and registers its actions. The CLI copies the Web host and Tertium catalog into `.tertium/`. It compiles the app with `wasm-pack` and uses Vite to write `dist/web/`. [`crates/tertium-cli/src/generate.rs:156`](crates/tertium-cli/src/generate.rs#L156), [`crates/tertium-cli/src/generate.rs:217`](crates/tertium-cli/src/generate.rs#L217)
3. The browser loads the WASM module and opens a Tertium app session. The React adapter passes the bundled screen to the A2UI message processor. The processor creates a surface, and `A2uiSurface` renders it. [`crates/tertium-cli/src/generate.rs:258`](crates/tertium-cli/src/generate.rs#L258), [`hosts/web/src/react/host.tsx:50`](hosts/web/src/react/host.tsx#L50)

## Submit the form

1. The renderer writes typed text to `/reference` in its live model. It does not call Rust for each keystroke. If the user selects **Check code**, the renderer resolves the current value into the `check_reference` action context. [`samples/validation-form/app/index.t.json:6`](samples/validation-form/app/index.t.json#L6)
2. The React adapter sends the action name, surface ID, source component ID, and resolved context as JSON. The WASM bridge decodes the action. The session checks the surface and source before the registered wrapper decodes the typed arguments. [`hosts/web/src/react/host.tsx:22`](hosts/web/src/react/host.tsx#L22), [`hosts/web/bridge/src/lib.rs:42`](hosts/web/bridge/src/lib.rs#L42), [`crates/tertium-session/src/lib.rs:149`](crates/tertium-session/src/lib.rs#L149)
3. Rust returns an error message for `AB` and an acceptance message for `ABC`. The host applies an A2UI `updateDataModel` message at `/status`. It does not replace the surface or write to `/reference`. The input and focus stay intact as the patch arrives. [`crates/tertium-cli/src/generate.rs:28`](crates/tertium-cli/src/generate.rs#L28), [`hosts/web/src/react/host.tsx:28`](hosts/web/src/react/host.tsx#L28)

## Show or hide a section

1. The screen selects `VisibilityContainer` through `@catalogId`. The Tertium catalog defines a `visible` Boolean binding and a `child` reference. The upstream Basic Catalog stays unchanged. [`catalogs/tertium/v1/catalog.json:6`](catalogs/tertium/v1/catalog.json#L6)
2. A Rust action returns a patch to the bound Boolean. The React adapter applies the patch to the existing surface. It does not change the component tree. [`hosts/web/tests/generated-app.mjs:45`](hosts/web/tests/generated-app.mjs#L45), [`hosts/web/src/react/host.tsx:28`](hosts/web/src/react/host.tsx#L28)
3. If the child holds focus, the React control moves focus to the app container. Then the control hides the section. The child stays mounted but takes no space and leaves the accessibility tree. If the section returns, it shows the previous value. [`hosts/web/src/react/visibility.tsx:14`](hosts/web/src/react/visibility.tsx#L14)

The catalog definition is independent of React. Lit and Angular need their own compatible implementation. The current host does not register either renderer.

## Edit a screen in preview

1. `ttm dev web` builds the initial WASM module and starts Vite on port `3000`. The CLI watches the app sources. The browser reads a checked screen copy from the generated Web project. [`crates/tertium-cli/src/main.rs:89`](crates/tertium-cli/src/main.rs#L89), [`crates/tertium-cli/src/generate.rs:246`](crates/tertium-cli/src/generate.rs#L246)
2. A valid label edit can reuse the compiled Rust contract and handlers. The CLI publishes the new screen and Vite reloads the page without a WASM rebuild. The reload does not preserve the draft. [`crates/tertium-cli/src/main.rs:119`](crates/tertium-cli/src/main.rs#L119)
3. If a screen edit fails its checks, the CLI publishes a diagnostic and keeps the last valid screen. If Rust changes, the CLI checks the contract again and rebuilds WASM after validation. Changes to the surface ID or action sources alone require a preview restart. [`crates/tertium-cli/src/main.rs:126`](crates/tertium-cli/src/main.rs#L126), [`crates/tertium-cli/src/generate.rs:294`](crates/tertium-cli/src/generate.rs#L294)

## Tests and limits

The [generated app test](hosts/web/tests/generated-app.mjs#L39) creates an app outside the checkout. It exercises form actions, a bound list, and conditional sections in Chromium and Firefox. It also checks that Web preview accepts a label edit and rejects a bad binding without rebuilding WASM. The [separate offline check](scripts/check-a2ui.py#L20) checks upstream hashes and the Milestone 1 wire fixtures.

Android and iOS do not have Tertium hosts yet. Runtime navigation, asynchronous page loads, snapshots, and storage are not part of this implementation. See [renderer notes](docs/Renderer-Candidates.md) and the [development plan](docs/Plan.md#milestone-3-page-state-asynchronous-work-and-storage) for what remains open.
