# Releasing ocpi-rs

For maintainers. A release is a git tag `vX.Y.Z` on `main`, the four `mobilityhub-ocpi-*` packages on
crates.io, and a GitHub Release.

All crates take their version from `[workspace.package]` in the root `Cargo.toml`.

## Steps

1. **Bump the version** under `[workspace.package]`, and the `version` next to each `path` under
   `[workspace.dependencies]` (crates.io rejects a path dependency naming another version). Run
   `cargo update --workspace` and commit `Cargo.lock`.
2. **Update the changelog.** Move `[Unreleased]` into `## [X.Y.Z] - YYYY-MM-DD` and update the link
   references at the bottom.
3. **Check for secrets and private information.** The repository is public and a crates.io upload cannot
   be taken back:

   ```sh
   gitleaks git --log-opts="--all" .
   cargo package --list -p mobilityhub-ocpi-types    # and the other three: what crates.io receives
   ```

   Search the tree, the new commits with their messages, and the pull request text for personal names
   and e-mail addresses, local paths (`/Users/`, `/home/`) and names of projects outside this
   repository. Commit with the GitHub noreply address.
4. **Open the release pull request** and wait for CI, including the `package` job (a publish dry run).
5. **Merge with a squash** and note the commit on `main`.
6. **Tag that commit** and push the tag:

   ```sh
   git fetch origin
   git tag -a vX.Y.Z -m "ocpi-rs X.Y.Z" <merge-commit-sha>
   git push origin vX.Y.Z
   ```

7. **Publish from the tag**, with a crates.io token saved by `cargo login`:

   ```sh
   git switch --detach vX.Y.Z
   pkgs="-p mobilityhub-ocpi-types -p mobilityhub-ocpi-server -p mobilityhub-ocpi-client -p mobilityhub-ocpi-cli"
   cargo publish --dry-run --all-features $pkgs
   cargo publish --all-features $pkgs
   ```

   Cargo publishes in dependency order. A published version can be yanked, never deleted.
8. **Create the GitHub Release** from the changelog section:

   ```sh
   notes="$(mktemp)"
   awk '/^## \[X\.Y\.Z\]/{f=1;next} /^## \[|^\[[^]]+\]: /{f=0} f' CHANGELOG.md > "$notes"
   gh release create vX.Y.Z --verify-tag --title "ocpi-rs X.Y.Z" --notes-file "$notes"
   ```

9. **Check from outside:** in a scratch project depend on `mobilityhub-ocpi-client = "=X.Y.Z"` and
   `mobilityhub-ocpi-server = { version = "=X.Y.Z", features = ["axum"] }`, and run `cargo check`.

## Package names

| Directory | Package | Import name |
|---|---|---|
| `crates/ocpi-types` | `mobilityhub-ocpi-types` | `ocpi_types` |
| `crates/ocpi-client` | `mobilityhub-ocpi-client` | `ocpi_client` |
| `crates/ocpi-server` | `mobilityhub-ocpi-server` | `ocpi_server` |
| `crates/ocpi-cli` | `mobilityhub-ocpi-cli` | (binary `ocpi`) |

`ocpi-types` and `ocpi` on crates.io belong to unrelated projects, so the packages carry the
organization's prefix.

## Compatibility rules

- Before 1.0.0, a breaking change raises the minor version and anything else the patch version.
- Public enums are `#[non_exhaustive]`: a new variant is not a breaking change.
- Structs of a version module are not: adding a public field is a breaking change. A new version of OCPI
  gets a new module.
- `chrono` and `rust_decimal` types are part of the public API.
