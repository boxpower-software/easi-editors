//! The host side, in the browser: `<app>:collab` messages from the same-origin parent page in,
//! `<app>:collab-presence` out. Heard only from `?host=parent` framing (the parent window, this
//! origin), as craft-web-host hears its own messages.

use std::cell::RefCell;

use serde_json::Value;
use wasm_bindgen::JsCast as _;
use wasm_bindgen::closure::Closure;
use web_sys::js_sys;

struct Host {
    app: &'static str,
    parent: web_sys::Window,
    origin: String,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static INBOX: RefCell<Vec<(String, Value)>> = const { RefCell::new(Vec::new()) };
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
    let (from, ctx, want) = (parent.clone(), ctx.clone(), origin.clone());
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
        ctx.request_repaint();
    });
    if window.add_event_listener_with_callback("message", on_message.as_ref().unchecked_ref()).is_ok() {
        on_message.forget();
        HOST.with(|host| *host.borrow_mut() = Some(Host { app, parent, origin }));
    }
}

/// Applies what the host sent, in order.
pub(crate) fn pump() {
    let events = INBOX.with(|inbox| std::mem::take(&mut *inbox.borrow_mut()));
    if events.is_empty() {
        return;
    }
    crate::with(|live| {
        for (name, data) in &events {
            live.apply(name, data);
        }
    });
}

/// Posts this person's presence to the host.
pub(crate) fn post_outbox() {
    let states = crate::with(crate::Live::take_outbox);
    if states.is_empty() {
        return;
    }
    HOST.with(|host| {
        let Some(host) = host.borrow().as_ref().map(|h| (h.app, h.parent.clone(), h.origin.clone())) else { return };
        let (app, parent, origin) = host;
        for state in states {
            let message = js_sys::Object::new();
            let _ = js_sys::Reflect::set(&message, &"type".into(), &format!("{app}:collab-presence").into());
            let _ = js_sys::Reflect::set(&message, &"state".into(), &state.into());
            let _ = parent.post_message(&message, &origin);
        }
    });
}
