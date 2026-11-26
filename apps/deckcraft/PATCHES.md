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
