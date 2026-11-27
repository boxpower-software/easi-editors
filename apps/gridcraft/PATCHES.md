# EASI Sheets patches

Applied in order to upstream GridCraft at the tag in `app.toml`. Patches change behaviour or UI
structure only and are written against upstream's text; `tools/editors.py` renames the text by
rule afterwards.

| Patch | What | Why | Drop when |
| --- | --- | --- | --- |
| 0001-about-easi-links | About shows name, version, description with the credit line, and two links (manual, open-source licences), opened in a new tab; Contributors and Models tabs removed (ribbon and Backstage descriptions follow). | No upstream names or links on screen; a same-tab link would navigate the editor's iframe away from unsaved work. Credits live on the licences page and in the shipped LICENSE/NOTICE files. | Never (EASI's product decision); rebase if upstream reworks About. |
| 0002-web-opens-same-origin-links | The web host's `open_url` also opens same-origin paths (`/docs/…`) in a new tab, not only http/https/mailto; `//host` and `/\host` stay refused. | About's links are EASI paths; upstream's web build silently dropped them. | Upstream's web build opens relative links. |
| 0003-web-hides-desktop-only-items | On wasm, Automate hides Agent Control and Check for Updates…, and the Agent Control dialog omits the `gridcraft --control` / `gridcraft-cli mcp` commands and docs paths. | The control channel, MCP bridge and updater are desktop programs; the web build is always the latest release. | Upstream hides them in its web build. |
| 0004-spelling-browser-wording | On wasm, Spelling says "Spelling isn't available in the browser version of EASI Sheets yet." | The web build has no word list and the system-word-list advice doesn't apply. | Upstream ships a word list in its web build. |
| 0005-host-name-message | The web host bridge also hears `gridcraft:name { name }` from its same-origin parent (`?host=parent`): the active workbook takes that file name (title bar; the next Save hands it over under that name, `saveAs: false`) without becoming dirty or reloading. A name that is empty, a path, or of another extension than the workbook's file is ignored, as is one with no workbook open. | EASI renames a new workbook after its first save ("Book1.xlsx" kept as "Budget.xlsx", or renamed in EASI Drive); the editor kept saving as Book1. `craft-web-host` has no rename message and ignores types it doesn't know. | Upstream's host bridge gets a rename message (then EASI posts that one instead). |
