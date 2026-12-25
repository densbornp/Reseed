# Releasing Reseed

## GitHub repository

The local repository uses Git's SHA-256 format, so the one on GitHub must use it too. Create it
empty (no README, license or .gitignore), check the format, then push:

```bash
git ls-remote <url>                      # fails if the formats don't match
git rev-parse --show-object-format       # sha256
```

Reseed's AppImage contains `densbornp/Reseed` as its update source. If the repository gets
another owner or name, change it in `scripts/package-linux.sh`, `Cargo.toml`,
`crates/reseed-app/Cargo.toml` and the metainfo file.

## Cutting a release

1. Set the new `version` in the root `Cargo.toml` and run `cargo check`, which updates
   `Cargo.lock`.
2. Add a section to `CHANGELOG.md`; it becomes the release text.
3. Add a `<release>` to `packaging/linux/com.burningstack.Reseed.metainfo.xml`.
4. When CI has passed on `main`, push a tag:
   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```
5. The **Release** workflow builds the packages and creates a **draft** release with
   `SHA256SUMS.txt`. Review it on GitHub and publish it.

Installed copies update themselves from the published release. `crates/reseed-core/src/update.rs`
expects the current file names, `SHA256SUMS.txt` and tags like `v1.2.3`, so don't change them.

"Run workflow" on the Release workflow only builds the packages, to test changes to them.

## What gets built

| File | How |
| --- | --- |
| `.deb`, `.rpm` | `cargo deb` and `cargo generate-rpm`, settings in `crates/reseed-app/Cargo.toml` |
| `.AppImage`, `.AppImage.zsync` | `appimagetool`, a fixed version checked by its checksum |
| `.tar.gz` | The program, its icon and menu entry |

All of them come from `scripts/package-linux.sh`, which also works locally. Packages built
locally only run on systems that are as new as yours: the workflow uses Ubuntu 22.04, so that
glibc 2.35 is enough.

After changing `assets/icons/reseed.svg`, run `scripts/make-icons.sh`.
