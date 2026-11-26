# EASI PDF patches

Applied in order to the clean upstream tag (`app.toml`). They change behaviour and layout only;
every upstream name, link and credit is rewritten afterwards by `tools/editors.py`'s rules, so the
patches keep upstream's wording (`PdfCraft on GitHub`, `Part of ArtCraft.`) where the rule turns
it into EASI's (`Open-source licences`, `Part of EASI, by BoxPower.`).

| Patch | What | Why | Drop when |
| --- | --- | --- | --- |
| 0001-no-artcraft-artwork | `artcraft_mark` / `artcraft_logo` draw BoxPower's favicon (`boxpower-favicon-48.rgba`, copied in by the build) instead of ArtCraft's SVG art. | ArtCraft's artwork is Storyteller's brand, not open source, and must not show in EASI. | Never, while upstream draws its own brand art. |
| 0002-no-discord-button | Removes the Discord button from the title bar. | No community links in EASI; the button had nowhere useful to go. | Upstream drops the button, or makes it optional. |
| 0003-help-links-manual-and-licences | Help menu, home card and About list two links: the app page (the build points it at the EASI manual) and GitHub (the licences page). `help.discord` and `help.website` leave the command registry (and so the palette); Check for updates leaves the menu and the palette on the web build. Undoes 0002's one-link limit in `community_links`. | One manual link and one licences link, opened in a new tab (`OpenUrl::new_tab`); on the web, Check for updates only opened GitHub's releases page. | Upstream lets an embedder choose its links and hides the updater on the web. |
| 0004-about-without-credits | About drops the Contributors and Models tabs and the library credit line; it shows the mark, name, version, description, the credit line and the two links. | The licences page and the shipped LICENSE, NOTICE and ATTRIBUTION files carry the credits; the tabs linked to GitHub profiles in the editor's own frame. | Never, while EASI's licences page carries the credits. |
| 0005-messages-for-the-browser | Missing-font messages (`edit`, `fonts`) and the OCR models message (`ocr`, `ui-egui`) no longer mention `CRAFT_FONTS_DIR`, craft-fonts, official releases, reinstalling or `PDFCRAFT_MODELS`; tests that looked for `CRAFT_FONTS_DIR` look for the new wording. | Browser users can't act on build variables or reinstall; they can choose a font (Load font… / Installed fonts…). | Upstream words these messages for end users. |
| 0006-no-build-path-in-the-web-build | The OCR model search leaves out the source tree's `assets/models` (`env!("CARGO_MANIFEST_DIR")`) on the web build. | `--remap-path-prefix` doesn't reach `env!`, so the build machine's home path was compiled into the wasm (brand gate); the browser has no files to search anyway. | Upstream drops the source-tree lookup from the web build. |
