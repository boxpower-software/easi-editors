# EASI CAD patches

Applied in order to upstream CADCraft at the tag in `app.toml`. Patches change behaviour or UI
structure only and are written against upstream's text; `tools/editors.py` renames the text by
rule afterwards. See `app.toml` `[brand]` for the names kept as data.

| Patch | What | Why | Drop when |
| --- | --- | --- | --- |
| 0002-save-keeps-opened-format | Save keeps the format of a drawing opened from bytes (`SLD.dwg` stays DWG). | The web build and EASI Drive open drawings by name, without a path. | Upstream keeps the opened format for pathless drawings (#2199). |
| 0003-attribute-on-layer-0-keeps-it | An attribute set on layer 0 stays on 0 when written to DXF/DWG. | A save and reopen moved an SLD's tags onto their definition's layer. | Upstream fixes the attribute layer round trip. |
| 0004-opened-drawing-stays-saved | A drawing just opened, tidied while reading, is not marked changed. | DWGs from EASI Drive asked "unsaved changes?" right after opening. | Upstream stops marking read-time tidying as an edit. |
| 0005-about-easi-links | About shows name, version, description, credit line and two links (manual, open-source licences), opened in a new tab; Contributors and Models tabs removed. | No upstream names or links on screen; a same-tab link would navigate the editor's iframe away from unsaved work. Credits live on the licences page and in the shipped LICENSE/NOTICE files. | Never (EASI's product decision); rebase if upstream reworks About. |
| 0006-show-stored-names-as-easi | Built-in plot devices and the stroke font are shown as "EASI CAD PDF/PNG/SVG/Stroke" in the plot/page-setup device list and the MTEXT font list; the stored names are unchanged. | The stored names are drawing data (kept in `app.toml`), but must not show upstream's name. | Upstream lets a build name its built-in devices and font. |
| 0008-font-messages-browser-wording | On wasm, choosing a language without a font says "EASI CAD has no … font in the browser yet" instead of install/build advice. | Browser users can't install fonts for the app or rebuild it with craft-fonts. | Upstream ships the fonts in its web build, or words the web messages itself. |
| 0009-host-name-message | The web host bridge also hears `cadcraft:name { name }` from its same-origin parent (`?host=parent`): the active drawing takes that file name (title, tab, page title; the next Save goes to it, `saveAs: false`) without becoming dirty or reloading. A name that is empty, a path, or of another extension than the drawing's file is ignored, as is one with no drawing open. | EASI renames a new drawing after its first save ("Drawing1.dxf" kept as "Site plan.dxf", or renamed in EASI Drive); the editor kept saving as Drawing1. `craft-web-host` has no rename message and ignores types it doesn't know. | Upstream's host bridge gets a rename message (then EASI posts that one instead). |
| 0010-save-as-reaches-the-page | The engine says whether the file it delivers is SAVEAS's (`cmd::file::delivering_save_as`), and the web bridge sends that as `saveAs`; the user's Save of a drawing opened from bytes, which runs SAVEAS for want of a path, is marked a plain save (`as_plain_save`) | `saveAs` was always `false`, which EASI stores as a new version of the file it opened: File › Save As overwrote the file instead of making a copy | Upstream's delivery hook tells the host which saves are Save As |
| 0011-save-from-pdf-as-drawing | Save and Save As on a drawing read from a PDF or SVG suggest the default save format (`plan.pdf` → `plan.dwg`/`plan.dxf`) instead of the file's own extension. | Inside EASI the extension offered is the one the file gets: a PDF opened in EASI CAD could only be saved back as a PDF, never as DWG or DXF. | Upstream names such drawings in the save format. |
| 0012-web-import-into-the-drawing | On the web, a file chosen with File › Import… is imported into the drawing, and one chosen with File › Import PDF… shows that PDF's page options and goes into the drawing it was chosen for (`CadApp::picked_bytes`). Files picked with File › Open, dropped on the window or sent by the page still open. | The web build has one file picker, and every file it picked was opened as a drawing of its own: Import and Import PDF never imported, and a PDF's pages past the first (Open reads page 1) couldn't be reached. | Upstream's web picker says what a picked file is for. |
| 0013-web-export-asks-format | On the web, File › Export… asks for the format (DXF, DWG, PDF, PNG, SVG) before naming the file; and every export or plot the engine delivers says `export: true` to the host page (`cmd::file::delivering_export`), which the bridge posts itself, as GridCraft's does. | The web save picker keeps the name it is offered, so Export only ever wrote SVG; and an export reached EASI as a plain Save, so Export › DWG from `SLD.dwg` would have become that file's next version. | Upstream's web build lets Export choose a format, and `craft-web-host` can mark a save as an export. |

Already handled upstream: Help › Check for Updates… is compiled out of the web build
(`menus.rs`, `#[cfg(not(target_arch = "wasm32"))]`).

## craft-libs patches

Applied to upstream's `craft-libs` at the rev CADCraft's `Cargo.lock` pins, before it's rebranded and patched into the build (`tools/editors.py`, `vendor_craft_libs`). Both moved there from this app's queue in v0.21.0, when upstream moved DWG and DXF into craft-libs.

| Patch | What | Why | Drop when |
| --- | --- | --- | --- |
| 0001-dwg-in-the-browser | `craft-dwg` reads and writes DWG in-process on wasm32 (no worker process, acadrust without rayon), under tighter size limits. | A browser tab has no child processes; DWG is the format EASI's drawings come in. | Upstream ships DWG support in its web build. |
| 0002-dxf-limit-no-env-hint-on-web | The DXF size-limit error drops "set CADCRAFT_MAX_DXF_TAGS" on wasm. | A browser user can't set an environment variable. | Upstream words the web message itself. |
