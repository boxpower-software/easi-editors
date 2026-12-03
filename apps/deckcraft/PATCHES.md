# EASI Slides patches

Applied in order to the clean upstream tag (`app.toml`). They change behaviour and layout only;
every upstream name, link and credit is rewritten afterwards by `tools/editors.py`'s rules, so the
patches keep upstream's wording (`DeckCraft web page`, `DeckCraft on GitHub`, `Part of ArtCraft.`)
where the rule turns it into EASI's (`EASI manual`, `Open-source licences`, `Part of EASI, by
BoxPower.`).

| Patch | What | Why | Drop when |
| --- | --- | --- | --- |
| 0001-boxpower-mark | `paint_logo` draws BoxPower's favicon (`boxpower-favicon-48.rgba`, copied in by the build) instead of DeckCraft's orange slide mark. Used by About, the start screen and File ▸ About. | No upstream logo on screen. | Never, while upstream draws its own mark. |
| 0002-about-and-links-manual-and-licences | About dialog: no Contributors/Models tabs, the copyright line becomes the credit line, one manual link (the app page) and one licences link (GitHub), each opened in a new tab through `open_url`. File ▸ About: no Credits button, the same two links and the credit line. Start screen: its community link opens in a new tab. Tests follow. | Owner's About; `hyperlink_to` navigated the editor's own frame away from the open presentation. | Upstream lets an embedder choose its links and opens them in a new tab. |
| 0003-palette-without-links-or-updates | Removes the `app.links` (Community Links) UI command; Check for Updates… leaves the palette on the web build. | Community Links returned Discord and GitHub URLs; on the web Check for Updates only said to reload the page. | Upstream drops them, or hides them on the web. |
| 0004-new-presentations-save-as-pptx | A new presentation (one EASI never sent) saves as `<title>.pptx` instead of `<title>.deckcraft`; Save As still offers .deckcraft | EASI Slides opens .pptx only, so a new deck saved to EASI Drive as .deckcraft could not be reopened in EASI | Upstream lets the host choose the default format for new files |
| 0005-host-name-message | Host mode hears EASI's `deckcraft:name { name }` (same-origin parent only, its own `message` listener in `host.rs`): the active presentation's file takes that name (`SlideApp::rename_from_host`), so the title bar follows and the next Save sends it with `saveAs: false`. Not marked changed, no reload; undo and selection stay. Ignored for an empty name, a path, another extension, or a presentation without a file. Tests in `host_save_tests.rs`. | EASI lets the user rename a new presentation when it is first stored (its save dialog, Drive rename, the browser's Save window); the app kept "Presentation1" and saved back under the old name. `craft-web-host` has no host→app rename. | `craft-web-host` gains a rename message (then switch EASI to it). |
| 0006-save-as-in-the-page-is-pptx | With a host page that keeps the files, Save As (File › Save As, Ctrl+Shift+S) writes `<title>.pptx`, never `.deckcraft` | EASI Slides opens .pptx only: a Save As kept a `.deckcraft` file in EASI Drive that no EASI editor could open | Upstream lets the host choose the formats Save As offers |
