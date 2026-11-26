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

`sync.yml` checks for newer upstream releases on the 1st of each month, and whenever you run it from the Actions tab (**sync** › **Run workflow**, optionally for one app). It never merges or releases anything itself. For each app it finds one for, it opens a PR that bumps `app.toml`'s `tag` and resets `build` to 1. For that PR:

- **CI is green:** merge it, then tag the release (below).
- **A patch no longer applies:** check out the PR branch, run `checkout`, redo the change, save it with `new-patch`, and push.
- **The brand gate lists a new upstream string:** usually it's data, so add it to `keep` with a comment. Otherwise it's a message the rule couldn't reach, so add a `replace` entry.
- **Upstream merged one of our fixes:** delete our patch and its `PATCHES.md` line.

You can also run the sync by hand from the Actions tab.

## Release

```bash
git tag cadcraft-v0.20.1-easi.1 && git push origin cadcraft-v0.20.1-easi.1
```

Push **one tag at a time**: GitHub starts no workflow for any tag when more than three are pushed at once. The tag must match `app.toml` (`tag` and `build`). `release.yml` builds the app, then publishes `easi-cad-web-0.20.1-easi.1.zip` and its `.sha256` as a GitHub Release. `-easi.0` releases are marked as pre-releases, for trials. Then, in EASI's `scripts/fetch-editors.mjs`, bump that app's `build` and `sha256`.

## Licences

The upstream apps are MIT OR Apache-2.0. Each zip ships their `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` and `ATTRIBUTION.md` unchanged, and EASI credits the projects on its open-source licences page. EASI CAD includes `acadrust` (MPL-2.0) unmodified. ArtCraft's names and logos are trademarks and appear nowhere in our builds. Our patches are offered under the same terms as the code they change.
