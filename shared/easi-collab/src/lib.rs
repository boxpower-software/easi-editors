//! EASI: live editing in the EASI editors (EASW-647). Who else has the file open, and where their
//! pointer is.
//!
//! The editor never talks to the network. The EASI page that frames it (`?host=parent`) holds the
//! connection to the collaboration service's editors hub. It forwards each hub event to the frame
//! as `{ type: "<app>:collab", event, data }`, and passes on what the editor posts as
//! `{ type: "<app>:collab-presence", state }`. The events and their fields are the hub's own
//! (easi-document-services `docs/editors-hub.md`): `joined`, `memberJoined`, `memberLeft` and
//! `presence` are read here, and the edits' order ([`Edit`], [`Live::submit`]); what an edit says
//! is each editor's own business.
//!
//! An app calls three things:
//! - [`connect`] once, when its web shell starts, after its own host bridge;
//! - [`pump`] before each logic pass, to take what the host sent;
//! - [`Canvas::show`] once per frame, over the document's canvas, with the document's id, the
//!   "space" being shown and a document → screen transform. It draws the others' cursors and
//!   avatars and reports this person's pointer.
//!
//! Its Share control calls [`share`], which asks the page to copy a link to the file.
//!
//! Every app sends presence in the same shape: `{"cursor":[x,y]|null,"space":"…"}`. The cursor is
//! in document units, and the space names what is on screen (CAD: model or a layout). Someone in
//! another space is shown in the avatars but not on the canvas.

use std::cell::RefCell;
use std::collections::HashMap;

mod edits;
pub use edits::{Edit, Request};
mod share;
pub use share::{hosted, set_hosted, share, take_shares};

use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use serde_json::{Value, json};

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub use web::connect;

/// Non-wasm builds (tests, desktop) have no host page: nothing to connect.
#[cfg(not(target_arch = "wasm32"))]
pub fn connect(_app: &'static str, _ctx: &egui::Context) {}

/// A message for the host page.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// `<app>:collab-presence { state }`.
    Presence(String),
    /// `<app>:collab-submit`, `-since`, `-applied` or `-held`.
    Edits(Request),
    /// `<app>:collab-leave { reason }`: this editor works alone from now on ([`Live::leave`]).
    /// The host leaves the room and treats the file as not live.
    Leave(&'static str),
}

/// Why an editor leaves live editing for a file with a password ([`Live::leave`]).
pub const PASSWORD: &str = "this file has a password";

/// The most presence messages sent per second.
const PRESENCE_PER_SECOND: f64 = 20.0;
/// The longest name shown on a cursor, in characters.
const MAX_NAME_CHARS: usize = 40;
/// The most other people drawn as avatars before a "+N".
const MAX_AVATARS: usize = 5;

/// Colours people get, picked by their user id so a person keeps theirs (craft-review's palette).
pub const PEOPLE_COLORS: [[u8; 3]; 8] = [
    [0x0D, 0x99, 0xFF],
    [0x97, 0x47, 0xFF],
    [0x14, 0xAE, 0x5C],
    [0xF2, 0x48, 0x22],
    [0xD9, 0x73, 0x0D],
    [0xE8, 0x3E, 0x8C],
    [0x00, 0xA3, 0xA3],
    [0x66, 0x5C, 0xE0],
];

/// One person in the room.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub connection_id: String,
    pub user_id: String,
    pub name: String,
    pub joined_at: i64,
}

impl Member {
    fn from_json(value: &Value) -> Option<Self> {
        Some(Member {
            connection_id: value.get("connectionId")?.as_str()?.to_owned(),
            user_id: value.get("userId").and_then(Value::as_str).unwrap_or_default().to_owned(),
            name: value.get("name").and_then(Value::as_str).unwrap_or_default().chars().take(MAX_NAME_CHARS).collect(),
            joined_at: value.get("joinedAt").and_then(Value::as_i64).unwrap_or_default(),
        })
    }

    /// Their colour: the same for the same person on every screen.
    pub fn color(&self) -> [u8; 3] {
        // FNV-1a: stable across builds, unlike std's hasher.
        let hash = self.user_id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        PEOPLE_COLORS[(hash % PEOPLE_COLORS.len() as u64) as usize]
    }

    /// Up to two letters for an avatar.
    pub fn initials(&self) -> String {
        let letters: String = self.name.split_whitespace().filter_map(|w| w.chars().find(|c| c.is_alphanumeric())).take(2).collect();
        if letters.is_empty() { "?".into() } else { letters.to_uppercase() }
    }
}

/// Where someone's pointer is, as they last reported it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Presence {
    /// Document units; `None` when it is off the canvas.
    pub cursor: Option<[f64; 2]>,
    pub space: String,
}

impl Presence {
    fn parse(state: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(state) else { return Self::default() };
        let cursor = value.get("cursor").and_then(Value::as_array).and_then(|xy| match xy.as_slice() {
            [x, y] => Some([x.as_f64()?, y.as_f64()?]).filter(|p| p.iter().all(|v| v.is_finite())),
            _ => None,
        });
        Presence { cursor, space: value.get("space").and_then(Value::as_str).unwrap_or_default().to_owned() }
    }
}

/// What to apply this frame of what the host sent: everything up to a `joined`, which waits in
/// `held` for the next frame, with all after it. The host sends the file, then joins, but the app
/// opens the file later in the frame than it hears the room. In a slow or background tab both
/// arrive in one frame, and the session would be for the empty document the file replaces.
#[cfg(any(test, target_arch = "wasm32"))]
fn due(held: &mut Vec<(String, Value)>, mut arrived: Vec<(String, Value)>) -> Vec<(String, Value)> {
    let mut now = std::mem::take(held);
    let joined = arrived.iter().position(|(name, _)| name == "joined").unwrap_or(arrived.len());
    *held = arrived.split_off(joined);
    now.append(&mut arrived);
    now
}

/// The room as this editor knows it.
#[derive(Debug, Default)]
pub struct Live {
    /// This connection, once joined.
    me: Option<String>,
    /// Everyone in the room, this person included, oldest first (the first one saves).
    members: Vec<Member>,
    presence: HashMap<String, Presence>,
    /// The document the session is for: the one shown when `joined` arrived.
    doc: Option<u64>,
    /// What was last sent, and when (seconds): unchanged presence is not sent again.
    sent: Option<(String, f64)>,
    /// Presence to send once the throttle allows.
    pending: Option<String>,
    /// Presence states for the host, taken by the bridge.
    outbox: Vec<String>,
    edits: edits::Edits,
    /// Where the opened file stood in the room's edits when it was joined, and the room's latest.
    range: Option<(u64, u64)>,
    /// Why this editor left live editing for good ([`Live::leave`]), shown to the person.
    off: Option<&'static str>,
    /// `<app>:collab-leave` waits to be posted.
    leaving: bool,
    /// The host was sent a save the app hasn't dealt with yet ([`Live::take_sent_save`]).
    sent_save: bool,
}

impl Live {
    /// Whether this editor is in a room.
    pub fn is_live(&self) -> bool {
        self.me.is_some()
    }

    /// Everyone in the room, this person included, oldest first.
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Everyone else, with where their pointer is.
    pub fn others(&self) -> impl Iterator<Item = (&Member, Option<&Presence>)> {
        let me = self.me.as_deref();
        self.members.iter().filter(move |m| Some(m.connection_id.as_str()) != me).map(|m| (m, self.presence.get(&m.connection_id)))
    }

    /// Whether this person is the one who saves for the room: the oldest member.
    pub fn saves(&self) -> bool {
        self.me.is_some() && self.members.first().map(|m| &m.connection_id) == self.me.as_ref()
    }

    /// A hub event the host forwarded. Unknown events and malformed ones are ignored, and so is
    /// everything once this editor has left ([`Live::leave`]).
    pub fn apply(&mut self, event: &str, data: &Value) {
        if self.off.is_some() {
            return;
        }
        match event {
            "joined" => {
                let Some(me) = data.get("connectionId").and_then(Value::as_str) else { return };
                self.me = Some(me.to_owned());
                self.members = data.get("members").and_then(Value::as_array).map(|a| a.iter().filter_map(Member::from_json).collect()).unwrap_or_default();
                self.presence = data
                    .get("presence")
                    .and_then(Value::as_object)
                    .map(|o| o.iter().filter_map(|(id, state)| Some((id.clone(), Presence::parse(state.as_str()?)))).collect())
                    .unwrap_or_default();
                self.doc = None;
                // A reconnect is a new connection: what was sent before reached nobody now here.
                self.sent = None;
                // The host names where the opened file stands (`from`); without it, the room's
                // latest edit.
                let head = data.get("seq").and_then(Value::as_u64).unwrap_or_default();
                let from = data.get("from").and_then(Value::as_u64).unwrap_or(head);
                self.range = Some((from.min(head), head));
                self.edits.joined(from.min(head), head);
            }
            "memberJoined" => {
                if let Some(member) = Member::from_json(data) {
                    self.members.retain(|m| m.connection_id != member.connection_id);
                    self.members.push(member);
                    self.members.sort_by(|a, b| a.joined_at.cmp(&b.joined_at).then_with(|| a.connection_id.cmp(&b.connection_id)));
                    // They have nothing of ours yet.
                    self.sent = None;
                }
            }
            "memberLeft" => {
                if let Some(id) = data.get("connectionId").and_then(Value::as_str) {
                    self.members.retain(|m| m.connection_id != id);
                    self.presence.remove(id);
                }
            }
            "presence" => {
                if let (Some(id), Some(state)) = (data.get("connectionId").and_then(Value::as_str), data.get("state").and_then(Value::as_str)) {
                    self.presence.insert(id.to_owned(), Presence::parse(state));
                }
            }
            // Only from someone whose editor is up (it reports its pointer at once): a page that
            // joins a room without a current save records the version it opened as one, but that
            // file doesn't hold what is unsaved here.
            "saved" => {
                if let (Some(id), Some(through)) = (data.get("connectionId").and_then(Value::as_str), data.get("throughSeq").and_then(Value::as_u64))
                    && self.presence.contains_key(id)
                {
                    self.edits.others_saved(through);
                }
            }
            _ => {
                let me = self.me.clone();
                self.edits.apply(event, data, me.as_deref());
            }
        }
    }

    /// Leaves live editing for good, saying why (shown where the others' avatars would be). For
    /// a file that must not go through the room as it is: one with a password, which the room
    /// would hold and pass on unprotected. Nothing more is sent, everything the room sends is
    /// ignored, and the host is told once (`<app>:collab-leave`) so it leaves the room too, and
    /// saves as it does without live editing.
    pub fn leave(&mut self, why: &'static str) {
        if self.off.is_some() {
            return;
        }
        *self = Live { off: Some(why), leaving: true, ..Live::default() };
    }

    /// Why this editor left live editing ([`Live::leave`]), if it has.
    pub fn off(&self) -> Option<&'static str> {
        self.off
    }

    /// This connection's id in the room, once joined.
    pub fn me(&self) -> Option<&str> {
        self.me.as_deref()
    }

    /// The session's document, once one is bound ([`Live::is_session_doc`]).
    pub fn session_doc(&self) -> Option<u64> {
        self.doc.filter(|_| self.is_live())
    }

    /// At the last join: the last edit the opened file held, and the room's latest.
    pub fn joined_range(&self) -> Option<(u64, u64)> {
        self.range.filter(|_| self.is_live())
    }

    /// Every edit through this number is applied; `None` outside a session.
    pub fn applied(&self) -> Option<u64> {
        self.edits.applied().filter(|_| self.is_live())
    }

    /// Sends one of this editor's edits to the room, returning its id ([`Edit::Mine`] names it
    /// when the room has numbered it). `None` outside a session: nothing is sent.
    pub fn submit(&mut self, payload: String) -> Option<u64> {
        self.is_live().then(|| self.edits.submit(payload))
    }

    /// The edits ready to apply, in the room's order.
    pub fn take_edits(&mut self) -> Vec<Edit> {
        self.edits.take()
    }

    /// [`Live::take_edits`] for an app that may not have the edits in the document at once: the
    /// host hears they are only from [`Live::tell_applied`].
    pub fn take_edits_untold(&mut self) -> Vec<Edit> {
        self.edits.take_untold()
    }

    /// Every edit through `seq` is in the document now.
    pub fn tell_applied(&mut self, seq: u64) {
        self.edits.tell(seq);
    }

    /// The web shell handed the host a save of the file itself (not an export or a Save As).
    pub fn sent_save(&mut self) {
        self.sent_save = self.is_live();
    }

    /// Whether a save was sent since the last call. The app then submits what the save holds, if
    /// it hasn't, and calls [`Live::own_saved`] before it takes more edits.
    pub fn take_sent_save(&mut self) -> bool {
        std::mem::take(&mut self.sent_save)
    }

    /// The save this editor just sent holds every edit it took and submitted so far. The host
    /// hears through which edit it holds all once the room has numbered them ([`Request::Held`]).
    pub fn own_saved(&mut self) {
        self.edits.own_saved();
    }

    /// The last save this editor sent holds every edit through `seq`, for an app that works it
    /// out itself instead of [`Live::own_saved`].
    pub fn held(&mut self, seq: u64) {
        self.edits.held(seq);
    }

    /// The document has a change that never goes to the room (made before it was joined, or
    /// refused): only this editor's own save holds it.
    pub fn stray(&mut self) {
        self.edits.stray();
    }

    /// The file holds every edit through this one: as opened, as someone else saved it, or as
    /// [`Live::held`] said.
    pub fn saved_through(&self) -> u64 {
        self.edits.saved_through()
    }

    /// Whether the file, as last saved by anyone, holds every edit this editor took or submitted:
    /// if the app has nothing else unsaved, the document has no unsaved changes.
    pub fn file_is_current(&self) -> bool {
        self.is_live() && self.edits.file_is_current()
    }

    /// Whether this editor has edits the room hasn't numbered yet.
    pub fn has_unnumbered(&self) -> bool {
        self.edits.has_unnumbered()
    }

    /// The room no longer holds the edits this editor missed: the host opens the file again.
    pub fn needs_reload(&self) -> bool {
        self.edits.needs_reload()
    }

    /// Asks the room for edits a gap in the numbers is missing, once it has stayed open a while.
    /// `now` in seconds; call once a frame.
    pub fn tick(&mut self, now: f64) {
        if self.is_live() {
            self.edits.tick(now);
        }
    }

    /// Whether `doc` is the session's document. The first document asked about after joining
    /// becomes it: the host opens the file, then joins.
    pub fn is_session_doc(&mut self, doc: u64) -> bool {
        self.is_live() && *self.doc.get_or_insert(doc) == doc
    }

    /// This person's pointer now; sent at most [`PRESENCE_PER_SECOND`] times a second, and only
    /// when it changed. `now` is in seconds.
    pub fn report(&mut self, cursor: Option<[f64; 2]>, space: &str, now: f64) {
        if !self.is_live() {
            return;
        }
        let cursor = cursor.filter(|p| p.iter().all(|v| v.is_finite())).map(|[x, y]| [round(x), round(y)]);
        let state = json!({ "cursor": cursor, "space": space }).to_string();
        if self.sent.as_ref().is_some_and(|(last, _)| *last == state) {
            self.pending = None;
            return;
        }
        self.pending = Some(state);
        self.flush(now);
    }

    /// Sends the pending presence if the throttle allows; true while some is still waiting (the
    /// app should repaint to send it).
    pub fn flush(&mut self, now: f64) -> bool {
        let Some(state) = self.pending.take() else { return false };
        if self.sent.as_ref().is_some_and(|(_, at)| now - at < 1.0 / PRESENCE_PER_SECOND) {
            self.pending = Some(state);
            return true;
        }
        self.outbox.push(state.clone());
        self.sent = Some((state, now));
        false
    }

    /// Messages to post to the host, oldest first (presence first).
    pub fn take_outbox(&mut self) -> Vec<Out> {
        let mut out: Vec<Out> = std::mem::take(&mut self.outbox).into_iter().map(Out::Presence).collect();
        out.extend(self.edits.take_requests().into_iter().map(Out::Edits));
        if std::mem::take(&mut self.leaving)
            && let Some(why) = self.off
        {
            out.push(Out::Leave(why));
        }
        out
    }
}

/// Enough decimals for a pointer, and a stable string for the "unchanged" check.
fn round(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

thread_local! {
    static LIVE: RefCell<Live> = RefCell::new(Live::default());
}

/// The editor's room.
pub fn with<R>(f: impl FnOnce(&mut Live) -> R) -> R {
    LIVE.with(|live| f(&mut live.borrow_mut()))
}

/// Takes what the host sent since the last call. Call before each logic pass.
pub fn pump() {
    #[cfg(target_arch = "wasm32")]
    web::pump();
}

/// The web shell handed the host a save of the file itself: see [`Live::sent_save`]. The app runs
/// again soon, to deal with it.
pub fn sent_save() {
    with(Live::sent_save);
    #[cfg(target_arch = "wasm32")]
    web::repaint();
}

/// Posts what waits for the host (presence, edits). [`Canvas::show`] calls it; an app that
/// submits edits elsewhere calls it after.
pub fn post() {
    #[cfg(target_arch = "wasm32")]
    web::post_outbox();
}

/// The others' cursors and avatars over a document's canvas.
pub struct Canvas<'a> {
    /// The document's id in the app (CAD: the drawing's uid).
    pub doc: u64,
    /// What is on screen: only people in the same space are drawn on the canvas.
    pub space: &'a str,
    /// The canvas, in screen points.
    pub rect: Rect,
    /// This person's pointer in document units, `None` off the canvas.
    pub pointer: Option<[f64; 2]>,
}

impl Canvas<'_> {
    /// Draws the others over `rect` and reports this person's pointer. Does nothing outside a
    /// live session, or for a document other than the session's.
    pub fn show(self, ui: &mut Ui, to_screen: impl Fn([f64; 2]) -> Pos2) {
        let now = ui.input(|i| i.time);
        with(|live| {
            if let Some(why) = live.off() {
                show_off(ui, self.rect, why);
                return;
            }
            if !live.is_session_doc(self.doc) {
                // Another document is on screen: this person's pointer is not on the shared one.
                live.report(None, "", now);
                return;
            }
            live.report(self.pointer, self.space, now);
            if live.flush(now) {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
            let painter = ui.painter_at(self.rect);
            for (member, presence) in live.others() {
                if let Some(at) = presence.filter(|p| p.space == self.space).and_then(|p| p.cursor) {
                    let tip = to_screen(at);
                    if self.rect.contains(tip) {
                        paint_cursor(&painter, tip, &member.name, rgb(member.color()));
                    }
                }
            }
            show_avatars(ui, self.rect, live);
        });
        post();
    }
}

fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Black or white, whichever reads on `fill`.
fn ink_on(fill: Color32) -> Color32 {
    let luma = 0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b());
    if luma > 150.0 { Color32::BLACK } else { Color32::WHITE }
}

/// A pointer arrow with its tip at `tip` and a name tag beside it.
fn paint_cursor(painter: &Painter, tip: Pos2, name: &str, fill: Color32) {
    const SIZE: f32 = 16.0;
    // craft-review's pointer shape: left corner, notch, right corner, as fractions of its size.
    let [left, notch, right] = [[3.5, 15.5], [7.5, 8.5], [15.5, 4.0]].map(|[x, y]: [f32; 2]| tip + vec2(x, y) * (SIZE / 16.0));
    let halo = Stroke::new(1.0, Color32::WHITE);
    painter.add(Shape::convex_polygon(vec![tip, left, notch], fill, Stroke::NONE));
    painter.add(Shape::convex_polygon(vec![tip, notch, right], fill, Stroke::NONE));
    painter.add(Shape::closed_line(vec![tip, left, notch, right], halo));
    let font = FontId::proportional(11.0);
    let text = painter.layout_no_wrap(name.to_owned(), font, ink_on(fill));
    let at = tip + vec2(SIZE * 0.8, SIZE * 0.9);
    let tag = Rect::from_min_size(at, text.size() + vec2(8.0, 4.0));
    painter.rect_filled(tag, 3.0, fill);
    painter.galley(tag.min + vec2(4.0, 2.0), text, ink_on(fill));
}

/// Where the avatars would be: live editing is off here, and why.
fn show_off(ui: &mut Ui, canvas: Rect, why: &str) {
    let painter = ui.painter_at(canvas);
    let text = painter.layout_no_wrap(format!("Live editing is off: {why}"), FontId::proportional(11.0), Color32::WHITE);
    let size = text.size() + vec2(16.0, 8.0);
    let pill = Rect::from_min_size(pos2(canvas.right() - 8.0 - size.x, canvas.top() + 8.0), size);
    painter.rect_filled(pill, size.y / 2.0, Color32::from_gray(90));
    painter.galley(pill.min + vec2(8.0, 4.0), text, Color32::WHITE);
}

/// The others' avatars at the canvas' top right, newest on the left, with their names on hover;
/// more than [`MAX_AVATARS`] end in "+N".
fn show_avatars(ui: &mut Ui, canvas: Rect, live: &Live) {
    const D: f32 = 24.0;
    const GAP: f32 = 4.0;
    let others: Vec<&Member> = live.others().map(|(m, _)| m).collect();
    if others.is_empty() {
        return;
    }
    let painter = ui.painter_at(canvas);
    let mut right = canvas.right() - 8.0;
    let top = canvas.top() + 8.0;
    let hidden = others.len().saturating_sub(MAX_AVATARS);
    if hidden > 0 {
        let text = painter.layout_no_wrap(format!("+{hidden}"), FontId::proportional(11.0), Color32::WHITE);
        let badge = Rect::from_min_size(pos2(right - text.size().x - 10.0, top), vec2(text.size().x + 10.0, D));
        painter.rect_filled(badge, D / 2.0, Color32::from_gray(90));
        painter.galley(badge.center() - text.size() / 2.0, text, Color32::WHITE);
        right = badge.left() - GAP;
    }
    for member in others.iter().take(MAX_AVATARS) {
        let circle = Rect::from_min_size(pos2(right - D, top), Vec2::splat(D));
        let fill = rgb(member.color());
        painter.circle(circle.center(), D / 2.0, fill, Stroke::new(1.5, Color32::WHITE));
        painter.text(circle.center(), Align2::CENTER_CENTER, member.initials(), FontId::proportional(10.0), ink_on(fill));
        let id = ui.scope_id().with(("easi-collab-avatar", &member.connection_id));
        ui.interact(circle, id, Sense::hover()).on_hover_text(&member.name);
        right = circle.left() - GAP;
    }
}

#[cfg(test)]
mod tests;
