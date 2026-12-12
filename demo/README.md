# markdo demo

markdo's editor in a page, driven from Rust (`src/lib.rs`):
- a `Resolver` for `note:` links and two `[[wiki pages]]`;
- a `Lookups` for `/link` and `/template`;
- the Markdown shown beside the editor as it changes.

    demo/build.sh serve

This builds the wasm, copies markdo's assets in beside it and serves the
page at <http://localhost:8000>. It needs the `wasm32-unknown-unknown`
target and the wasm-bindgen CLI at the version `Cargo.toml` pins.
