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
   `SHA256SUMS.txt`. Download it and test the packages.
6. Sign the checksums, check the signature and add it to the draft. **Installed copies refuse a
   release without it.**
   ```bash
   mkdir reseed-1.1.0 && cd reseed-1.1.0
   gh release download v1.1.0 -R densbornp/Reseed
   sha256sum --check SHA256SUMS.txt
   minisign -S -s ~/.minisign/reseed.key -m SHA256SUMS.txt
   minisign -V -p <repository>/packaging/reseed.pub -m SHA256SUMS.txt
   gh release upload v1.1.0 SHA256SUMS.txt.minisig2 -R densbornp/Reseed
   ```
7. Publish the draft.

## The signing key

`packaging/reseed.pub` is the public key and is built into Reseed. The secret key must never get
into the repository or to GitHub. Keep a backup of it and its password offline: without them,
installed copies can't be updated any more. To change the key, publish a version that contains
the new public key but is still signed with the old one.

Installed copies update themselves from the published release. `crates/reseed-core/src/update.rs`
expects the current file names, `SHA256SUMS.txt`, `SHA256SUMS.txt.minisig2` and tags like `v1.2.3`, so don't change them.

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
