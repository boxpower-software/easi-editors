---
name: upstream-update
description: Move an EASI editor (cadcraft, wordcraft, gridcraft, pdfcraft, deckcraft) onto a newer ArtCraft upstream release — check what's new, bump the pin, rebase our patches through their conflicts, build, trial and release. Use when asked to update, upgrade, sync or "pull updates from ArtCraft/upstream", when a sync PR's patches fail, when a patch no longer applies, or when a conflict in work/<app>/rebase needs resolving.
---

# Updating an editor from upstream

Our editors are upstream ArtCraft apps at a pinned tag (`apps/<app>/app.toml`), with our behaviour changes as patches (`apps/<app>/patches/*.patch`, explained in `PATCHES.md`). Text is rebranded by rule after the patches (`tools/editors.py`, `NAMES` and the link rules), never by patch.

## Workflow

```bash
python3 tools/editors.py status [app]             # read-only: pinned, newest stable, which patches apply
python3 tools/editors.py bump <app> [--to vX.Y.Z]  # tag := newest stable, build := 0, then rebase
python3 tools/editors.py rebase <app> --continue   # after fixing each conflict in work/<app>/rebase
python3 tools/editors.py build <app>               # tests, trunk, brand gate, zip — 15–30 min, run in background
python3 tools/editors.py release <app>             # build := 1, prints the tag and EASI's fetch-editors pin
```

1. **Status.** Run `status` first and tell the user what's new: read the upstream release notes, `https://api.github.com/repos/storytold/<app>/releases/tags/<tag>` (no `gh` on this machine; `curl` works). Call out:
   - fixes for hostile files;
   - format fidelity: DWG, DXF, DOCX, XLSX, PPTX, PDF;
   - changes to the web or host bridge (`craft-web-host`, `apps/<app>-web/src/host*.rs`).
2. **Bump on a branch.**
   - Work on a branch of easi-editors (such as `upstream-YYYY-MM`), never on `main`.
   - Do the apps one at a time, easiest first: the app whose `status` shows the fewest failures.
3. **Resolve the conflicts** with the rules below, then `rebase --continue` until it reports that every patch applies.
4. **Review the rewritten patches** with `git diff apps/<app>/patches`:
   - A patch that applied cleanly should only change line numbers and context.
   - Anything more is a hand-fix to explain to the user.
5. **Build in the background** with `python3 tools/editors.py build <app> > work/logs/<app>-<tag>.log 2>&1`. Several apps can build at once; each has its own target dir.
   - **Failing tests:** fix the patch, not the test, unless the test asserts UI we removed.
   - **A new string in the brand gate:** if it's data, add it to `keep` with a comment; if it's a message the rule can't reach, add a `replace` entry.
6. **Trial.**
   - Commit. Then the user pushes the branch and tags `<app>-v<ver>-easi.0`, **one tag per push**: more than three tags in one push start no workflow. `-easi.0` builds are marked pre-release.
   - In EASI, pin it on the trial branch (`editors-hosting`), never straight on `cad`: in `scripts/fetch-editors.mjs`, update `version`, `build` and `sha256` (the hash from the release's `SHA256SUMS.txt`). Run `yarn editors:fetch` and `yarn dev`, and test:
     - Edit in … from EASI Drive: a save makes a new version, and Save As makes a copy;
     - a blank document from Apps and Tools: the save question, Rename (the editor's title follows), Change folder;
     - About and Help: EASI names only, links open in a new tab, no Discord.
7. **Release.**
   - `release <app>`, then merge the branch to `main`, then push the printed tag.
   - Rerun `release <app>` once the release is published, for the `sha256`.
   - Pin `-easi.1` on `editors-hosting`, then merge that into `cad`.

Don't commit, push, tag or merge unless the user asks. Pushes and tags to easi-editors may be refused by the permission check; give the user the exact commands to run.

## Rules for resolving conflicts

Each was learned on DeckCraft 0.20, GridCraft 0.20 and WordCraft 0.19.1.

1. **Keep upstream's structure and re-apply our intent.**
   - Word's side menu became a scroll area that sizes its bottom links. We kept their layout and only took the Discord entry out of `bottom_links`.
   - Don't restore our old copy of a block upstream rewrote.
2. **Prefer upstream's new helpers to our literals.**
   - GridCraft's About moved to `crate::channel::name()`, `version()` and `commit()`, and DeckCraft's to `crate::flavor::app_name()`. Use them, since the rebrand renames their strings anyway.
   - Keep our additions: the new-tab links and the licences link.
3. **Write patch strings in upstream's names.** Patches apply before the rebrand: write "DeckCraft web page" and `getartcraft.com/...`, which the name and link rules turn into EASI's. A patch that writes "EASI" text by hand is a smell.
4. **Remove a feature at its entry point.** When upstream builds more around something we remove, cut the entry point and feed its inputs a constant, rather than deleting the supporting code.
   - **Example:** Word's Discord pill got a title-bar fitting step, `TitleBarFit::new(room, show_discord, …)`. We pass `false` and drop the button.
   - **Also remove:** the Options checkbox and the backstage link.
   - **Leave:** the setting's field in `UiState`, since saved settings still carry it.
   - **Check for leftovers:** grep for leftover callers outside tests (`show_discord`, `ui.discord`).
5. **Our guards go first.** An early return we add, such as no-rename while hosted (`file.rename` with `host_save`), sits before upstream's new early returns in the same function (Markdown Source undo), so it can't be bypassed.
6. **Keep upstream's security changes, and add our fields to them.**
   - **Example:** GridCraft's `Bridge::detect` now locks the parent's origin as the save target. Keep it, and add `names: Rc::default()` to their constructor.
   - **Message listeners:** our listeners (`<app>:name`) check the origin and source exactly as `craft-web-host` does: this origin, from the parent window, `?host=parent` only.
7. **Imports:** take both sides, then remove duplicates, such as `Mode` imported twice.
8. **Tests and docs that both sides added:**
   - **Tests added at the end of a file by both sides:** keep both, but check the braces. The closing `}` both sides share often lands outside the conflict markers, so joining the two halves leaves upstream's last function unclosed. In Word 0.19.1 the build then failed with "unclosed delimiter". After resolving, check that each test function closes before ours starts.
   - **Doc comments on an enum both sides touched:** keep upstream's new entries, and our version of the line we changed.
9. **Tests of UI we removed** get rewritten as EASI tests that assert it's absent, never deleted or skipped.
   - **Example:** a Discord-link test became `there_is_no_community_link`.
   - **When an assertion only checked that a page rendered:** if it used a removed label as its marker, swap in another label on the same page.
10. **Keep patches small.** If a resolution grows a patch, stop and look for a smaller cut. The About patches conflict on every update because they replace whole dialogs.

## craft-libs

Upstream keeps moving shared code into `storytold/craft-libs`, a git dependency pinned by rev in each app's `Cargo.toml`. That code includes file formats (Word's DOCX, ODF, RTF, HTML and LaTeX; Sheets' XLS and CSV), DWG and DXF, and themes.

`prepare` (and so `build`) handles it in `vendor_craft_libs`:

1. **Check out:** it checks out craft-libs at the rev in the app's `Cargo.lock`, into `work/<app>/craft-libs`.
2. **Patch:** it applies `apps/<app>/craft-libs-patches/*.patch`.
3. **Rebrand:** it rebrands only the packages that the lock file names, using the app's own `keep` and `replace`.
4. **Point cargo at it:** it adds `[patch."https://github.com/storytold/craft-libs"]` to the checkout's `.cargo/config.toml`.

What follows from this:

- **Rebrand behaviour:** a string in craft-libs is rebranded like the app's own. Its `replace` and `keep` entries go in the app's `app.toml` as usual.
- **Allow entries:** never add an `allow` entry because a string "lives in a dependency". Allow only data that's never shown, such as craft-theme's theme names, which are listed in `GLOBAL_ALLOW`.
- **Data strings:** before relying on the rebrand, grep `work/<app>/craft-libs` for "…Craft" strings that are read back from files (`starts_with`, `==`, `contains` on input). Keep those.
- **Two revs:** one `[patch]` serves one rev, the one most of the app's packages use. A package at another rev keeps upstream's copy unrebranded, and the build says which. PdfCraft 0.23's desktop-only `craft-nightly` is one. The brand gate still checks the web build, so a string from such a package that reaches the web build fails it. Never change upstream's pins to get round that; ask the user.
- **"Patch … was not used":** cargo warns about packages the workspace patches some other way (Word's `krilla`, under `[patch.crates-io]`). Those keep upstream's copy, which is fine when they carry no brand strings.
- **Writing a craft-libs patch:**
  1. Edit `work/<app>/craft-libs` after a `prepare`.
  2. Undo the rebrand's edits in your diff: patches are written against upstream text.
  3. Save the diff as `apps/<app>/craft-libs-patches/NNNN-name.patch`.
  4. Note it in `PATCHES.md`.

  `rebase` doesn't move craft-libs patches yet: when the rev changes, redo them by hand.
- **When a patch's code moved into craft-libs:** when `rebase` stops with "deleted in HEAD", as CAD's `crates/dwg` and `crates/dxf` did in 0.21:
  1. **Find the code:** check whether the same path exists in craft-libs at the pinned rev. CAD's `crates/dwg/...` did.
  2. **Port the patch there:** clone craft-libs into the scratchpad and check out that rev. Apply the old patch with `git apply -v`, or redo it by hand if craft-libs changed the code, for example by adding a new stub.
  3. **Save it:** write the diff as the next `apps/<app>/craft-libs-patches/NNNN-<same name>.patch`, against upstream text. Commit each patch in the scratch clone, so the next diff holds only its own change.
  4. **Compile check:** `cargo check -p <crate> --target wasm32-unknown-unknown` in that clone.
  5. **Finish the rebase:** in `work/<app>/rebase`, `git rm` the leftover files and run `rebase --continue`. The emptied app patch is deleted when the patches are rewritten.
  6. **Update `PATCHES.md`:** move its row to the "craft-libs patches" table.
  7. **Numbering:** leave the gap in the app's numbers. `new-patch` numbers after the highest one.

## Known hard cases

- **CADCraft ≥ 0.21:** DWG (`craft-dwg`) moved into craft-libs, and upstream's web build still has no DWG. Port `0001-dwg-in-the-browser` to a craft-libs patch on `crates/dwg`. Also check whether 0003 and 0007 now belong in craft-dxf or `crates/io`.
- **PdfCraft ≥ 0.22:** its UI was reorganised (`widgets.rs` is gone), so most patches need rewriting rather than merging. Plan it as its own task.
- **If a patch's files no longer exist:** find where the code moved (`git log --diff-filter=D --format='%h %s' <old>..<new> -- <path>`) before rewriting it.
