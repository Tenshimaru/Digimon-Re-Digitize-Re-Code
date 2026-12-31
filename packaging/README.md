# Standalone Windows releases

The `Windows standalone release` GitHub Actions workflow builds the committed source, verifies the existing localized HD texture pack, generates the native UI font, links the game code ahead of time, creates a ZIP, and boots its extracted executable for 700 muted frames. The boot uses an isolated data directory and strict native execution. It also checks that the embedded font, all three translations, and every verified HD texture are restored.

A complete build requires an authorized decrypted Japanese game image (Title ID `00040000000AFC00`). A GitHub-hosted checkout alone cannot generate the native library. The ROM stays on a dedicated self-hosted Windows x64 runner, outside its disposable checkout. No game image, native build intermediate, user configuration, or save file is uploaded.

## Runner setup

Register a repository-scoped runner with the labels `self-hosted`, `Windows`, `X64`, and `recode-release`. Use a current runner supporting Node.js 24 actions. Install these tools for its service account:

- PowerShell 7.4 or newer.
- Rust 1.95 or newer with the `x86_64-pc-windows-msvc` host toolchain.
- Visual Studio C++ Build Tools and the Windows SDK.
- LLVM with `clang`, `llvm-ar`, and `llvm-rc` on `PATH` or in its standard Windows installation directory.
- Python 3.13 with `venv` and `pip` on `PATH`.
- A working Vulkan GPU driver for the offscreen boot test.

Set the repository Actions variable `RECODE_RELEASE_ROM` to the absolute path of the runner's local decrypted image. The runner service account must be able to read it. Keep that file outside `GITHUB_WORKSPACE`, since checkout cleanup removes untracked files. The runner also needs access to Cargo registries, PyPI, and GitHub's artifact service. Font-generation Python dependencies are pinned in `release-requirements.txt` and installed in an isolated environment.

Set `RECODE_RELEASE_TEXTURES` to the stable localized HD texture directory, also outside the checkout. This is the existing `port/data/mods/00040000000AFC00/textures` tree with 265 PNG files. Its paths and hashes must match `release-textures.sha256`. The image files remain private local build inputs. The workflow rejects missing or changed files, embeds the verified pack, and confirms every hash after booting the packaged executable. This preserves the translated UI artwork and dynamic-text atlas initialization on clean builds.

When an `F:` drive exists, temporary builds use `F:\Temp` and package caches use `F:\AI_Cache`. Otherwise, they use the runner's temporary and tool-cache directories. All logical CPU threads are used. Each run has a separate scratch directory, removed after artifact upload or failure. Do not share this runner with workflows executing untrusted pull requests.

See GitHub's [self-hosted runner documentation](https://docs.github.com/en/actions/hosting-your-own-runners/managing-self-hosted-runners/about-self-hosted-runners) for runner registration and maintenance.

## Build and publish

Run the workflow manually to build and download the `windows-x64-release` artifact without publishing a release. Select a branch containing this workflow. Its ZIP contains these files at the archive root:

- `Digimon Re-Digitize Re-Code.exe`
- `recomplauncher.json`
- `THIRD_PARTY_NOTICES.md`

The artifact also includes a `.zip.sha256` checksum file. The executable contains the linked native code and embedded runtime data; the player supplies their own game image through the launcher.

To publish, first set `app/Cargo.toml` to the intended version, update `app/Cargo.lock` with Cargo, and commit the release source. Push a tag equal to `v` followed by that version, such as `v1.0.1`. Tags with a prerelease suffix produce a GitHub prerelease. A version mismatch fails the build. After validation, a separate GitHub-hosted job verifies the checksum and publishes the ZIP and checksum to that existing tag. Only the publishing job has repository write permission. Existing releases and assets are not overwritten.

The workflow packages only its checked-out commit. Uncommitted local menu changes are excluded. It does not package the separate companion launcher used by `scripts/package_release.ps1`.

For a local reproduction, use a clean checkout and the same toolchain, route temporary files and caches as above, then run:

```powershell
./scripts/build_release.ps1 -RomPath $env:RECODE_RELEASE_ROM -TexturePackPath $env:RECODE_RELEASE_TEXTURES -WorkDirectory (Join-Path $env:TEMP 'recode-release-local/build')
```

The work directory must be new. The ZIP is written to its parent's `dist` directory. Remove that owned work tree after retaining the ZIP and any logs needed for diagnosis.
