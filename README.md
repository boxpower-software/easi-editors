# easi-editors

BoxPower's builds of the in-browser editors in [EASI](https://github.com/boxpower-software/EASI): **EASI CAD**, **EASI Word**, **EASI Sheets**, **EASI PDF** and **EASI Slides**. Each is an open-source ArtCraft app, rebuilt from a pinned upstream release tag, with our changes and EASI's name on top:

| EASI app    | Upstream                                                    | Folder           |
| ----------- | ----------------------------------------------------------- | ---------------- |
| EASI CAD    | [storytold/cadcraft](https://github.com/storytold/cadcraft)   | `apps/cadcraft`  |
| EASI Word   | [storytold/wordcraft](https://github.com/storytold/wordcraft) | `apps/wordcraft` |
| EASI Sheets | [storytold/gridcraft](https://github.com/storytold/gridcraft) | `apps/gridcraft` |
| EASI PDF    | [storytold/pdfcraft](https://github.com/storytold/pdfcraft)   | `apps/pdfcraft`  |
| EASI Slides | [storytold/deckcraft](https://github.com/storytold/deckcraft) | `apps/deckcraft` |

This repo holds no upstream code, only what we change. A build:

1. clones the upstream tag;
2. applies our patches;
3. rebrands the text by rule;
4. builds the web app;
5. checks that no upstream brand is left;
6. zips the site.

Each build is published as a GitHub Release. EASI's build downloads the pinned zip, checks its SHA-256, and serves it from `public/editors/<app>/`.

## Layout

```text
apps/<app>/app.toml       upstream tag, EASI name and build number, brand exceptions, tests
apps/<app>/patches/       our changes in behaviour, applied in order to the clean upstream tag
apps/<app>/PATCHES.md     what each patch does, why, and when it can be dropped
assets/                   BoxPower's mark (tab icon, and the pixels patches draw in place of upstream artwork)
tools/editors.py          checkout, prepare, scan, build, install
tools/collab-harness/     a stand-in for EASI's editor page, for trying live editing locally
shared/<crate>/           our own Rust crates, copied into every app at crates/<crate> (easi-collab: live editing)
.github/workflows/        build on every PR, release on a tag, monthly upstream sync
```

## How the customisation stays pullable

The rule is **text by rule, behaviour by patch**.

- **Rebrand (`tools/editors.py`, no patches).** Every upstream app name inside a Rust string literal or a catalog file, in every crate, becomes its EASI name. Code identifiers like `PdfCraftApp` are never touched.
  - ArtCraft's community and project links go to EASI's manual (`/docs/user-manual/apps-editors`) or licences page (`/docs/user-manual/apps-editors-licences`).
  - ArtCraft's credit lines become EASI's.
  - A translation that still names upstream falls back to its English text.
  - A new upstream message is rebranded with no work from us.
- **Exceptions (`app.toml`).**
  - `keep`: names that are file-format data, which must keep the upstream spelling (for example DXF's `CADCraft Stroke` font, or PDF's `%PdfCraft` markers).
  - `allow`: strings compiled in but never shown.
  - `replace`: exact fixes the rule can't reach, such as inflected forms in translations.
- **Patches.** Small, single-purpose changes to behaviour or layout, written against upstream text: links that open in a new tab, removing Discord and update checks, logos, wording for the browser. One concern per patch keeps them applying across upstream releases.
- **Brand gate.** After every build, the gate scans the built wasm, JS and HTML. The build **fails** if any of these is left outside the `keep`/`allow` lists:
  - ArtCraft, storytold, getartcraft or Discord;
  - an upstream app name;
  - a build-machine path.

  A new upstream release therefore can't ship an upstream name unnoticed.

Not changed, on purpose:

- **Settings keys and bridge names:** the apps' localStorage keys (`cadcraft.prefs` …) and the postMessage bridge names (`cadcraft:ready` …). Renaming them would reset users' settings and break EASI's bridge.
- **Licence files:** `LICENSE-*`, `NOTICE` and `ATTRIBUTION.md`, shipped in every zip.

## Build locally

You need Python 3.11+, git, a Rust toolchain with the `wasm32-unknown-unknown` target, and trunk 0.22.

```bash
python3 tools/editors.py build cadcraft          # or: all
python3 tools/editors.py install cadcraft ../EASI # copies the build into EASI's public/editors/cadcraft
```

Work goes in `work/` and zips in `out/`; both are gitignored. The first build of an app compiles everything, which takes 15–30 minutes.

## Change an app

```bash
python3 tools/editors.py checkout cadcraft        # work/cadcraft/edit = upstream + our patches
# edit work/cadcraft/edit, then:
python3 tools/editors.py new-patch cadcraft open-links-in-a-new-tab
python3 tools/editors.py build cadcraft
```

Add the patch's line to `apps/<app>/PATCHES.md`, then open a PR. CI builds the app, runs its tests and the brand gate.

## Update from upstream

An update is tried on an EASI branch before it reaches the branches people use. Upstream releases often (nightlies, and a stable `vX.Y.Z` every week or two); we pin stable tags only.

```bash
python3 tools/editors.py status                # every app: pinned tag, newest stable tag, which patches apply there
python3 tools/editors.py bump gridcraft        # pin the newest stable tag as build 0, then rebase the patches
#   ...it stops at a conflict: fix the files it names in work/gridcraft/rebase, then
python3 tools/editors.py rebase gridcraft --continue   # repeat until every patch is in
python3 tools/editors.py build gridcraft       # tests, trunk build, brand gate, zip in out/
```

1. **Status.** `status` changes nothing, except a throwaway clone in `work/<app>/status`. A patch marked `FAILS` can also be the knock-on of an earlier failing patch in the same app.
2. **Bump.**
   - `bump <app>` pins the newest stable tag (or `--to <tag>`) with `build = 0`, then runs `rebase`.
   - `rebase` merges each patch onto the new tag three ways, as `git cherry-pick` does, and stops at a conflict.
   - When every patch is in, it rewrites them in `apps/<app>/patches/`, keeping their names.
   - The `.claude/skills/upstream-update` skill has the rules for resolving conflicts.
3. **Build.**
   - `build <app>` runs the tests and the brand gate.
   - **craft-libs:** upstream keeps moving shared code (file formats, DWG, themes) into `storytold/craft-libs`, which the app pins by rev. `prepare` checks it out at that rev and applies `apps/<app>/craft-libs-patches/`. It rebrands the packages the app uses, and points cargo at that copy, so its strings follow the same rules as the app's.
   - If the gate lists a new upstream string:
   - if it's data, add it to `keep` with a comment;
   - if it's a message the rule couldn't reach, add a `replace` entry.
4. **Trial.**
   - Commit, push the branch, then tag `<app>-v<version>-easi.0` (a pre-release; see Release).
   - Pin it in a test branch of EASI's `scripts/fetch-editors.mjs`, then try the editor in EASI.
5. **Release.**
   - Once the trial is right, `release <app>` sets `build = 1` and prints the tag to push.
   - Merge to `main`, then push that tag.
   - Run `release <app>` again once the release is published: it prints the full pin for `fetch-editors.mjs`, with its `sha256`.

**If upstream merged one of our fixes:** delete our patch and its `PATCHES.md` line.

`sync.yml` also checks on the 1st of each month, and whenever you run it from the Actions tab (**sync** › **Run workflow**, optionally for one app). It never merges or releases anything itself. For each app with a newer release, it opens a PR that bumps `tag` and resets `build` to 1.

- **If that PR's CI is green:** merge it, then tag the release.
- **If a patch fails:** check out the PR branch and run `rebase <app>`, which reads the old tag from `main`.

## Release

```bash
git tag cadcraft-v0.20.1-easi.1 && git push origin cadcraft-v0.20.1-easi.1
```

Push **one tag at a time**: GitHub starts no workflow for any tag when more than three are pushed at once. The tag must match `app.toml` (`tag` and `build`). `release.yml` builds the app, then publishes `easi-cad-web-0.20.1-easi.1.zip` and its `.sha256` as a GitHub Release. `-easi.0` releases are marked as pre-releases, for trials. Then, in EASI's `scripts/fetch-editors.mjs`, bump that app's `build` and `sha256`.

## Licences

The upstream apps are MIT OR Apache-2.0. Each zip ships their `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` and `ATTRIBUTION.md` unchanged, and EASI credits the projects on its open-source licences page. EASI CAD includes `acadrust` (MPL-2.0) unmodified. ArtCraft's names and logos are trademarks and appear nowhere in our builds. Our patches are offered under the same terms as the code they change.
