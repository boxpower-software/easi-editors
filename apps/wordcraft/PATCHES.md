# EASI Word patches

Applied in order to the upstream tag in `app.toml`, before the rebrand rule renames text. Each
changes behaviour or structure only, and is written against upstream's own text.

| Patch | What | Why | Drop when |
| --- | --- | --- | --- |
| 0001-no-discord | Removes the community (Discord) title-bar pill and its icon, the Options checkbox that showed it, the backstage "Discord community" item, the Help ribbon button and keytip, and the `ui.discord` command; tests updated. | EASI shows no upstream community or link; the command would navigate to Discord. | Never, while upstream ships a Discord button. Re-check on each tag for new Discord entry points. |
| 0002-about-links-and-tabs | About: drops the Contributors and Models tabs (and, in the browser, Language data), drops the Discord link, and opens the two remaining links (EASI manual, Open-source licences, after the rule) in a new tab. | Owner: About shows only name, version, description, credit, manual and licences. `hyperlink_to` opens a plain click in the same tab, which navigates the editor's iframe away and loses unsaved work. Language data shows craft-proof's notices, which name the upstream apps and aren't rebranded (a dependency). | If upstream adds a hook to hide credits tabs and opens links in a new tab. |
| 0003-web-spelling-prompt | In the browser, the missing-dictionary message reads "EASI Word has no spelling dictionary for this language in the browser." | The desktop text names an env var and system folders the browser doesn't have. | When upstream gives the web build its own message. |
| 0004-sample-without-link | The sample document's "Visit the community board" is plain text, not a link. | It linked to the upstream website (the rule would point it at the EASI manual, which isn't a community board). | When upstream's sample drops the link. |

Not patches (see `app.toml` `[brand]`): the LaTeX export header becomes `% Written by EASI Word.`
by a `replace` entry; everything else is renamed by the shared rule in `tools/editors.py`.
