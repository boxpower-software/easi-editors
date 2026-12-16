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
| 0011-live-presence | In a live session (EASW-647) the others' pointers show on the drawing, with their names, in model space or the layout they are on, and their avatars at the canvas' top right; this person's pointer is sent to them. The host page relays the collaboration service's editors hub as `cadcraft:collab` messages and receives `cadcraft:collab-presence`. The work is in easi-editors' shared crate `easi-collab` (`shared/easi-collab`); this patch adds it as a dependency and calls it from the web shell and the canvas. | ArtCraft has no live editing; EASI needs people editing one file to see each other. | Never (EASI's feature); rebase if upstream reworks the canvas or the web shell. |

Already handled upstream: Help › Check for Updates… is compiled out of the web build
(`menus.rs`, `#[cfg(not(target_arch = "wasm32"))]`).

## craft-libs patches

Applied to upstream's `craft-libs` at the rev CADCraft's `Cargo.lock` pins, before it's rebranded and patched into the build (`tools/editors.py`, `vendor_craft_libs`). Both moved there from this app's queue in v0.21.0, when upstream moved DWG and DXF into craft-libs.

| Patch | What | Why | Drop when |
| --- | --- | --- | --- |
| 0001-dwg-in-the-browser | `craft-dwg` reads and writes DWG in-process on wasm32 (no worker process, acadrust without rayon), under tighter size limits. | A browser tab has no child processes; DWG is the format EASI's drawings come in. | Upstream ships DWG support in its web build. |
| 0002-dxf-limit-no-env-hint-on-web | The DXF size-limit error drops "set CADCRAFT_MAX_DXF_TAGS" on wasm. | A browser user can't set an environment variable. | Upstream words the web message itself. |
