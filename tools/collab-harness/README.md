# Live editing harness

A local stand-in for EASI's editor page, for trying live editing (EASW-647) without EASI. Open it in two browser windows and each window sees the other person's pointer and avatar.

`index.html` does what EASI's editor page must do:

1. It frames the editor with `?host=parent` and opens a sample file in it.
2. It connects to the collaboration service's editors hub (`/editorshub`; see easi-document-services `docs/editors-hub.md`).
3. It relays between the two:

| From | Message | To |
|---|---|---|
| hub | each event (`joined`, `memberJoined`, `memberLeft`, `presence`, `ops`, `saved`) | the frame, as `{ type: "<app>:collab", event, data }` |
| frame | `{ type: "<app>:collab-presence", state }` | `hub.invoke("UpdatePresence", state)` |
| harness | every 30 s | `hub.invoke("Heartbeat")` |

The page opens the file before it joins the room, because the editor takes the document on screen at join time as the shared one.

## Run it

1. **Start the collab service with auth off.** Leave `COLLAB_TOKEN_SECRET` unset, so the hub reads the file and the person from the query string. Run it against any Redis:

   ```bash
   cd easi-document-services/collaboration-service/src
   REDIS_CONNECTION_STRING=localhost:6379 ALLOWED_ORIGINS=http://localhost:8765 dotnet run   # listens on :5051
   ```

2. **Lay out a folder and serve it on port 8765.** The editor comes from a build (`python3 tools/editors.py build cadcraft`), unzipped from `out/`. `signalr.min.js` comes from npm (`@microsoft/signalr`, `dist/browser`).

   ```text
   srv/harness/index.html
   srv/harness/signalr.min.js
   srv/editors/cadcraft/…
   ```

   ```bash
   python3 -m http.server 8765 -d srv
   ```

3. **Open two windows.** Give each a different person; for the second, use `user=2&name=Bo`:

   ```text
   http://localhost:8765/harness/index.html?app=cadcraft&item=101&user=1&name=Ada
   ```

To try it against a deployed hub, pass `&hub=https://…/editorshub&token=<token>` instead. The token comes from easi-api-v2's `POST …/drive/items/{id}/editor-session`.
