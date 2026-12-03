# Tertium UI
A write-once, run-anywhere UI framework, using A2UI renderers on a broad array of platforms. Uses real native Rust code and native UI widgets on host platform, while using real DOM and WASM on the web.

## Critical Documents

- `docs/Tertium-Design.md` - describes the framework we are actively building. 
- `docs/user/*` - draft user-facing documentation; what we build should bring this to life.

## Code Style

Add comments that orient a reader: a module doc that names the file's responsibility and its boundary, a doc comment for each public item's contract, and a whole-line note for any invariant a later edit could break; never restate what the code already says, and add comments without changing logic.