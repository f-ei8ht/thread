---
name: rune
description: Build and verify the Thread desktop client with anomalyco/rune. Use for Rust desktop changes, Rune views, layout, state, motion, accessibility, and headless PNG, tree, or scripted input checks.
---

# Rune for Thread

Read [desktop/AGENTS.md](../../../desktop/AGENTS.md) and [desktop/ARCHITECTURE.md](../../../desktop/ARCHITECTURE.md). Run Cargo commands from `desktop/`. The client is independent of the Blood backend.

## Use the pinned source

- Get the Rune revision from [Cargo.toml](../../../desktop/Cargo.toml). Look under `${CARGO_HOME:-$HOME/.cargo}/git/checkouts/rune-*` for that checkout after `cargo fetch --locked`. Do not run Git commands. If source is not cached, use the revision-specific links in the [desktop README](../../../desktop/README.md).
- Check Rust definitions in the pinned `crates/` first, then compiled examples starting with `examples/hello` or `examples/kit-gallery`, then generated API indexes and prose. Do not guess builder methods or mix APIs from different revisions.
- Keep one URL and revision across all Rune crates. Do not add patches, select lean feature combinations, or install the separate Rune CLI unless the task needs it.

## Choose desktop UI references

- Thread uses the native `rune` runtime from [anomalyco/rune](https://github.com/anomalyco/rune) directly. Start with Thread's existing views for design and behavior. For new controls or layouts, check `examples/settings` for app composition and `examples/kit-gallery` for reusable widgets at Thread's pinned revision. Prefer a suitable existing Rune control over rebuilding it. Add `rune-kit` only when a specific component warrants it, and check that component's exports and features in the pinned manifests.
- [OpenCode's Rune desktop client](https://github.com/anomalyco/opencode-rune) is a separate app. Use it as a reference for desktop interaction patterns such as sidebars, split panes, and keyboard navigation, not as a source of compatible API calls or dependency declarations. It has its own Rune pin. Verify any API in Thread's checkout before using it. The OpenCode theme, session UI, and JavaScript plugin runtime are not part of Thread's stack.

## Write and verify UI

1. Start from the closest existing view. Keep stable scoped keys for interactive elements, and assign meaningful roles, names, focus behavior, and state. Keep blocking work off the UI thread.
2. Exercise input and state with `Runtime` tests. Run `cargo fmt --all -- --check`, `cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked`.
3. Render the affected scene with `cargo run --locked -- --snap target/preview.png --tree target/preview.json --settle`. Add `--scene <name>`, `--size 640x420`, or `--scale 2` as needed. Inspect the PNG and the `elements`, `warnings`, and `accessibility` entries in the JSON. Keep generated output in `target/`.
4. For input flows, replay a keyed script with `--script <path> --at <seconds>` and inspect the resulting state. Treat headless checks and native window checks separately; a PNG cannot verify the host window, real IME, or screen reader behavior.
