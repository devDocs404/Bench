# scripts/ (release tooling) and .github/workflows/
- `version.mjs X.Y.Z` sets the version in `package.json`, `Cargo.toml` (`[workspace.package]`) and `src-tauri/tauri.conf.json`. `--check X.Y.Z` fails if they differ.
- `release.mjs` (run as `npm run release -- X.Y.Z`) bumps the version, commits and tags `vX.Y.Z`. Then `git push --follow-tags` starts `.github/workflows/release.yml`.
- CI (windows-latest): version check, `svelte-check --threshold error`, `cargo test -p bench-core --locked`, then tauri-action builds the NSIS + MSI installers, signs the updater bundles with `TAURI_SIGNING_PRIVATE_KEY` and makes a **draft** release with `latest.json`. The user publishes it by hand.
- Signing happens only in CI (`--config` with `createUpdaterArtifacts`). Local builds need no key.
- Don't tag or push without being asked. Release commits are named `Release vX.Y.Z`.
