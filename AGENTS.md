# AGENTS.md

Notes for coding agents working on hdrshot. People should start with
[CONTRIBUTING.md](CONTRIBUTING.md), which covers building, the crate layout
and the user-experience rules; this file adds what an agent would otherwise
have to guess.

## Before pushing

Run what CI runs, and fix every warning:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

When `crates/hdrshot-web` or `web/` changes, also run:

```sh
cargo clippy -p hdrshot-web --target wasm32-unknown-unknown -- -D warnings
for f in web/*.js; do node --check "$f"; done
node --test web/tests/*.test.mjs
```

- The lints are strict (`[workspace.lints]` in `Cargo.toml`, limits in
  `clippy.toml`). Silence one only with `#[expect(..., reason = "...")]`,
  never a bare `#[allow]`.
- Much of the code is Windows-, macOS- or Linux-only. Code behind
  `cfg(windows)` or `cfg(target_os = "macos")` is not checked by a Linux
  build; CI runs clippy and tests on all three.
- CI minutes are limited. Test locally first, push in batches, and bundle
  related changes into one pull request rather than many small ones.
  Changes to Markdown and `docs/` alone skip CI, except
  `docs/feature-parity.md`.

## Desktop app and command line

Every feature or setting goes into both the desktop app and the CLI in the
same pull request, wherever it makes sense on a command line, with a row in
[docs/feature-parity.md](docs/feature-parity.md). Tests fail when a CLI
option or a saved app setting is missing from that file. Code both share
belongs in a library (see below), not in either of them.

## Crates

- `hdrshot-core` is the conversion library: reading, color and writing.
  It is also the browser version, so it stays free of platform code:
  no Windows or macOS APIs, no screen capture or viewer windows, no
  folder watching.
- `hdrshot-platform` holds what only the desktop app and the CLI use:
  screenshot capture (`capture`), the full-screen HDR viewer and its crop
  view (`view`, `crop_frame`), folder watching (`watch`) and the bug
  report details (`diagnostics`). It depends on `hdrshot-core`, never the
  other way round. A screenshot's picture is handed to
  `hdrshot_core::fresh`, so that converting it right away doesn't decode
  the file just saved.

## Output rules

- By default the output matches the input: brightness, peak and so on come
  from the file itself. Settings are optional extra tuning. Most users look
  at the results in Windows Photos, so they must look right there.
- HDR PNGs carry `cICP`, `mDCV` and `cLLI` and an ICC v4.4 profile with a
  `cicp` tag and an SDR fallback lookup table. Windows Photos needs `cICP`
  to show HDR; the ICC tag alone gives SDR. Details in
  [docs/how-it-works.md](docs/how-it-works.md).
- The ICC profile must stay under 32 KiB (`icc::MAX_PROFILE_SIZE`):
  Discord drops larger ones.
- Discord's Electron client turns PNGs with `cICP` yellow. Saved files
  keep `cICP`; copies for Discord (`share.rs`) and the "PNG for Discord's
  Electron client" option leave out both `cICP` and `mDCV`, since the PNG
  Third Edition does not allow `mDCV` without `cICP`. See
  [Sharing on Discord](README.md#sharing-on-discord).
- SDR output clips out-of-gamut colors per channel. Hue-preserving gamut
  mapping was tried and declined; don't reintroduce it.
- Follow the PNG Third Edition recommendations for HDR, such as MaxCLL
  from the 99.99th percentile rather than the single brightest pixel.

## Releases

- Release downloads have fixed, versionless names, set in
  `.github/workflows/release.yml`. The app's updater (`ASSET` in
  `crates/hdrshot-gui/src/update.rs`) downloads them by exact name, the
  README links `releases/latest/download/<name>`, and the Scoop bucket
  (snaketech-tu/scoop-bucket) and winget manifests point at them. Renaming
  or adding one means updating all of these; a test in `update.rs` reads
  `release.yml`.
- Releases are made by running the Release workflow with a tag name. It
  publishes the downloads and the crates on crates.io (in dependency
  order, listed in the `crates-io` job; a new published crate goes into
  that list and needs its first version published by hand, as crates.io
  Trusted Publishing can only be set up for a crate that exists), then the browser
  version is deployed from the same commit.
  Release notes come from `CHANGELOG.md`, so user-visible changes need an
  entry under `[Unreleased]`.

## Style

- README and docs: professional and neutral, no emojis, no marketing
  superlatives. Keep the README short and put details in `docs/`.
- Desktop app: use only glyphs in the bundled egui fonts; otherwise plain
  text or drawn shapes. A setting's explanation goes behind an (i) after it
  (`theme::explained`), not in a tooltip on the control.
- Sample and demo images (docs, the web page, test builds): use only the
  Final Fantasy capture already shown in `docs/images/before-after.jpg`.

## Commits and pull requests

- Commit as the maintainer, snaketech-tu, using the GitHub noreply address.
  No AI co-author trailers or session links in commit messages.
- Branch names are plain and descriptive, such as `feature/...` or
  `fix/...`, with no tool or agent names.
- Pull request descriptions follow
  [the template](.github/pull_request_template.md) and describe only the
  change: no AI attribution, "generated with" footers or session links. Some
  tools add a footer on their own, so read the description back after
  creating the pull request and remove it.
