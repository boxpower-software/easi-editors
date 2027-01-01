//! The host side, in the browser: `<app>:collab` messages from the same-origin parent page in;
//! `<app>:collab-presence`, `-submit`, `-since`, `-applied`, `-held` and `-leave`, and
//! `<app>:share`, out. Heard only from `?host=parent` framing (the parent window, this origin), as
//! craft-web-host hears its own messages.

use std::cell::RefCell;

use serde_json::Value;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;
use web_sys::js_sys;

struct Host {
    app: &'static str,
    ctx: egui::Context,
    parent: web_sys::Window,
    origin: String,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static INBOX: RefCell<Vec<(String, Value)>> = const { RefCell::new(Vec::new()) };
    static HELD: RefCell<Vec<(String, Value)>> = const { RefCell::new(Vec::new()) };
}

/// Listens for the host's `<app>:collab` messages. Does nothing unless the page was opened with
/// `?host=parent` inside a frame of a page on the same origin.
pub fn connect(app: &'static str, ctx: &egui::Context) {
    let Some(window) = web_sys::window() else { return };
    let hosted = window.location().search().ok().is_some_and(|q| q.split(['?', '&']).any(|p| p == "host=parent"));
    let (Ok(Some(parent)), Ok(origin)) = (window.parent(), window.location().origin()) else { return };
    if !hosted || js_sys::Object::is(&parent, &window) {
        return;
    }
    let kind = format!("{app}:collab");
    let (from, repaint, want) = (parent.clone(), ctx.clone(), origin.clone());
    let on_message = Closure::<dyn Fn(web_sys::MessageEvent)>::new(move |event: web_sys::MessageEvent| {
        if event.origin() != want || !event.source().is_some_and(|s| js_sys::Object::is(&s, &from)) {
            return;
        }
        let data = event.data();
        let field = |key: &str| js_sys::Reflect::get(&data, &key.into()).ok();
        if field("type").and_then(|v| v.as_string()).as_deref() != Some(kind.as_str()) {
            return;
        }
        let Some(name) = field("event").and_then(|v| v.as_string()) else { return };
        // The hub's payload, as JSON: plain data from the host (strings, numbers, arrays, objects).
        let payload = field("data")
            .and_then(|v| js_sys::JSON::stringify(&v).ok())
            .and_then(|s| s.as_string())
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null);
        INBOX.with(|inbox| inbox.borrow_mut().push((name, payload)));
        repaint.request_repaint();
    });
    if window.add_event_listener_with_callback("message", on_message.as_ref().unchecked_ref()).is_ok() {
        on_message.forget();
        HOST.with(|host| *host.borrow_mut() = Some(Host { app, ctx: ctx.clone(), parent, origin }));
        crate::set_hosted(true);
    }
}

/// Runs the app again soon.
pub(crate) fn repaint() {
    HOST.with(|host| host.borrow().iter().for_each(|h| h.ctx.request_repaint()));
}

/// Applies what the host sent, in order.
pub(crate) fn pump() {
    let arrived = INBOX.with(|inbox| std::mem::take(&mut *inbox.borrow_mut()));
    let (events, held) = HELD.with(|held| {
        let mut held = held.borrow_mut();
        (crate::due(&mut held, arrived), !held.is_empty())
    });
    if held {
        repaint();
    }
    if events.is_empty() {
        return;
    }
    crate::with(|live| {
        for (name, data) in &events {
            live.apply(name, data);
        }
    });
}

/// Posts `<app>:share`: the person asked to share the file.
pub(crate) fn post_share() {
    HOST.with(|host| {
        let host = host.borrow();
        let Some(host) = host.as_ref() else { return };
        let message = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&message, &"type".into(), &format!("{}:share", host.app).into());
        let _ = host.parent.post_message(&message, &host.origin);
    });
}

/// Posts what waits for the host: presence as `<app>:collab-presence { state }`; edits as
/// `<app>:collab-submit { id, baseSeq, payload }`, `<app>:collab-since { afterSeq }`,
/// `<app>:collab-applied { seq }` and `<app>:collab-held { seq }`; leaving as `<app>:collab-leave { reason }`.
pub(crate) fn post_outbox() {
    let out = crate::with(crate::Live::take_outbox);
    if out.is_empty() {
        return;
    }
    HOST.with(|host| {
        let Some(host) = host.borrow().as_ref().map(|h| (h.app, h.parent.clone(), h.origin.clone())) else { return };
        let (app, parent, origin) = host;
        for item in out {
            let message = js_sys::Object::new();
            let set = |key: &str, value: wasm_bindgen::JsValue| {
                let _ = js_sys::Reflect::set(&message, &key.into(), &value);
            };
            // Numbers stay well inside a double's exact range (ids and seqs count up from 1).
            match item {
                crate::Out::Presence(state) => {
                    set("type", format!("{app}:collab-presence").into());
                    set("state", state.into());
                }
                crate::Out::Edits(crate::Request::Submit { id, base, payload }) => {
                    set("type", format!("{app}:collab-submit").into());
                    set("id", (id as f64).into());
                    set("baseSeq", (base as f64).into());
                    set("payload", payload.into());
                }
                crate::Out::Edits(crate::Request::Since { after }) => {
                    set("type", format!("{app}:collab-since").into());
                    set("afterSeq", (after as f64).into());
                }
                crate::Out::Edits(crate::Request::Applied { seq }) => {
                    set("type", format!("{app}:collab-applied").into());
                    set("seq", (seq as f64).into());
                }
                crate::Out::Edits(crate::Request::Held { seq }) => {
                    set("type", format!("{app}:collab-held").into());
                    set("seq", (seq as f64).into());
                }
                crate::Out::Leave(reason) => {
                    set("type", format!("{app}:collab-leave").into());
                    set("reason", reason.into());
                }
            }
            let _ = parent.post_message(&message, &origin);
        }
    });
}
