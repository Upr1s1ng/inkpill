# Contributing to Inkpill

Thanks for helping! Inkpill is a small pure-Rust Windows app, and it is **built with AI assistance** (see the README). Human and AI contributions are equally welcome.

## Setup

```powershell
git clone https://github.com/Upr1s1ng/inkpill
cd inkpill
cargo build --release
cargo test
```

Use `$env:CARGO_TARGET_DIR="target-dev"` for dev builds so a running `target\release\inkpill.exe` is never locked.

## Working on the UI without a window

`inkpill.exe --snapshot <folder>` renders every state (tabs, peeks, HUDs, collapsed styles) to PNGs offscreen. Add a new case in `src/snapshot.rs` for any UI you add and look at the PNG before opening a PR. Please do not launch the visible window while a fullscreen game is running.

## Guidelines

- **Keep it light:** `windows` crate only, no heavy dependencies, no polling while idle. Target RAM stays under ~20 MB.
- **Never steal focus** (`WS_EX_NOACTIVATE`) and keep click-through outside the island.
- Small, focused changes; follow the existing style (`cargo clippy` should not get worse).
- Add unit tests for parsers and logic; hardware probes go in `#[ignore]`d tests.
- Commit messages: [Conventional Commits](https://www.conventionalcommits.org) (`feat:`, `fix:`, `docs:`…).
- If an AI wrote significant parts of your change, say so in the PR description.

## Reporting bugs

Open an issue using the bug template. Include your Windows version, the Inkpill version (Settings footer) and steps to reproduce. For UI problems a `--snapshot` PNG helps.

See [ARCHITECTURE.md](ARCHITECTURE.md) for how the code is organised.
See also [docs/ADDING.md](docs/ADDING.md) (adding a peek, tab or module) and [docs/TROUBLESHOOTING.md](docs/TROUBLESHOOTING.md).
