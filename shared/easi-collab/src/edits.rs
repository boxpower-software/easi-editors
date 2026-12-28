//! Edits in the room's order (EASW-647).
//!
//! The hub numbers every edit (`seq`) and sends it to everyone but its sender. Each editor applies
//! the edits in that order; an edit's format is the editor's own (a string the hub never reads).
//! Here, for any editor:
//! - this editor's edits go out ([`Edits::submit`]) and come back numbered (`submitted`);
//! - the others' (`ops`) wait until every edit before them is known, then are handed over in order
//!   ([`Edits::take`]), with this editor's own in their places;
//! - a join catches up from where the host says the opened file stands (`joined.from`), and a
//!   rejoin from the last edit applied; a gap that stays open is filled from the hub (`since`).
//!
//! An editor that keeps "the latest numbered edit wins" per object converges: it applies the
//! others' edits as they come, except to objects its own unnumbered edits changed (those come
//! later in the order, so they win).
//!
//! It also follows whether the file holds what is in the document ([`Kept`]): after someone else's
//! save, and after this editor's own, whose latest edits the room may number only after it.

use std::collections::BTreeMap;

use serde_json::Value;

/// How long a gap in the numbers may stay open before the missing edits are asked for (seconds).
const GAP_WAIT: f64 = 3.0;
/// How long to wait for an answer to `since` before asking again (seconds).
const SINCE_WAIT: f64 = 10.0;
/// How often an edit the hub refused is sent again before it is given up.
const MAX_ATTEMPTS: u32 = 3;

/// An edit handed to the app, in the room's order.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// Someone else's edit, or one of this editor's from before a reconnect: apply it.
    Theirs { seq: u64, payload: String },
    /// This editor's edit `id`, now numbered `seq`: it is already in the document.
    Mine { id: u64, seq: u64 },
    /// This editor's edit `id`, which the hub refused again and again: no one else has it.
    Dropped { id: u64 },
}

/// What the host is asked to do for the edits.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// `SubmitOps(baseSeq, payload)`; the answer comes back as `submitted { id, seq }`, or
    /// `submitFailed { id }`.
    Submit { id: u64, base: u64, payload: String },
    /// `OpsSince(afterSeq)`; the answer comes back as `since { resync, head, ops, more }`.
    Since { after: u64 },
    /// Every edit through `seq` is in the document (the host names it when it saves).
    Applied { seq: u64 },
    /// The last save this editor sent holds every edit through `seq`: what was `Applied` then,
    /// and the edits of its own that were numbered since, up to the first the save lacks.
    Held { seq: u64 },
}

#[derive(Debug)]
enum Waiting {
    Theirs(String),
    Mine(u64),
}

#[derive(Debug)]
struct Own {
    id: u64,
    payload: String,
    seq: Option<u64>,
    /// Sent on this connection (and not refused since).
    sent: bool,
    attempts: u32,
}

/// This editor's own last save, for whether the file holds the document.
#[derive(Debug)]
struct OwnSave {
    /// It holds this editor's edits through this id.
    ids: u64,
    /// The document has an edit since that it lacks.
    missed: bool,
}

/// This editor's own last save, until it is known through which edit it holds all.
#[derive(Debug)]
struct Following {
    ids: u64,
    through: u64,
}

/// What the file holds, as last saved, next to what the document holds.
#[derive(Debug, Default)]
struct Kept {
    /// The last edit handed to the app.
    top: u64,
    /// The file holds every edit through here (the opened file, or someone else's save).
    through: u64,
    /// The last save was this editor's own.
    own: Option<OwnSave>,
    following: Option<Following>,
    /// The document has something the room hasn't, so nobody else's save can hold it.
    stray: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Edits {
    /// Every edit through this one is applied; `None` before the first join.
    applied: Option<u64>,
    /// Numbered edits after `applied` that wait for the ones before them.
    waiting: BTreeMap<u64, Waiting>,
    /// This editor's edits not yet handed back as [`Edit::Mine`], oldest first.
    own: Vec<Own>,
    next_id: u64,
    ready: Vec<Edit>,
    requests: Vec<Request>,
    /// The last `applied` the host was told.
    told: Option<u64>,
    /// When the current gap was first seen.
    gap_since: Option<f64>,
    /// The last `since` asked: from where, and when. Cleared by its answer.
    asked: Option<(u64, Option<f64>)>,
    /// The hub no longer holds the edits this editor needs: the file must be opened again.
    resync: bool,
    kept: Kept,
}

impl Edits {
    pub(crate) fn applied(&self) -> Option<u64> {
        self.applied
    }

    pub(crate) fn needs_reload(&self) -> bool {
        self.resync
    }

    /// Whether this editor has edits the room hasn't numbered yet.
    pub(crate) fn has_unnumbered(&self) -> bool {
        self.own.iter().any(|o| o.seq.is_none())
    }

    /// A join (or a rejoin after a dropped connection). `from`: the last edit the opened file
    /// holds, as the host worked it out; `head`: the room's latest.
    pub(crate) fn joined(&mut self, from: u64, head: u64) {
        let after = match self.applied {
            Some(applied) => applied,
            None => {
                self.applied = Some(from);
                (self.kept.top, self.kept.through) = (from, from);
                from
            }
        };
        self.waiting = self.waiting.split_off(&(after + 1));
        // What was sent on the old connection may not have arrived: send it again. An edit sent
        // twice is applied twice, which changes nothing.
        for own in self.own.iter_mut().filter(|o| o.seq.is_none()) {
            own.sent = false;
        }
        self.asked = None;
        if after < head {
            self.ask(after, None);
        }
        self.send_unsent();
        self.release();
    }

    pub(crate) fn submit(&mut self, payload: String) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.own.push(Own { id, payload, seq: None, sent: false, attempts: 0 });
        self.send_unsent();
        id
    }

    fn send_unsent(&mut self) {
        let Some(base) = self.applied else { return };
        for own in self.own.iter_mut().filter(|o| o.seq.is_none() && !o.sent) {
            own.sent = true;
            own.attempts += 1;
            self.requests.push(Request::Submit { id: own.id, base, payload: own.payload.clone() });
        }
    }

    /// An event for the edits; false when it isn't one.
    pub(crate) fn apply(&mut self, event: &str, data: &Value, me: Option<&str>) -> bool {
        match event {
            "ops" => {
                let from_me = data.get("connectionId").and_then(Value::as_str).is_some_and(|c| Some(c) == me);
                if let (Some(seq), Some(payload)) = (seq_of(data), data.get("payload").and_then(Value::as_str))
                    && !from_me
                {
                    self.numbered(seq, payload);
                }
            }
            "submitted" => {
                if let (Some(id), Some(seq)) = (data.get("id").and_then(Value::as_u64), seq_of(data)) {
                    self.acknowledged(id, seq);
                }
            }
            "submitFailed" => {
                if let Some(id) = data.get("id").and_then(Value::as_u64)
                    && let Some(at) = self.own.iter().position(|o| o.id == id && o.seq.is_none())
                {
                    if self.own[at].attempts >= MAX_ATTEMPTS {
                        self.own.remove(at);
                        self.ready.push(Edit::Dropped { id });
                    } else {
                        self.own[at].sent = false;
                        self.send_unsent();
                    }
                }
            }
            "since" => {
                self.asked = None;
                if data.get("resync").and_then(Value::as_bool) == Some(true) {
                    self.resync = true;
                    return true;
                }
                let ops = data.get("ops").and_then(Value::as_array).cloned().unwrap_or_default();
                let mut last = None;
                for op in &ops {
                    if let (Some(seq), Some(payload)) = (seq_of(op), op.get("payload").and_then(Value::as_str)) {
                        self.numbered(seq, payload);
                        last = Some(seq);
                    }
                }
                if data.get("more").and_then(Value::as_bool) == Some(true)
                    && let Some(last) = last
                {
                    self.ask(last, None);
                }
            }
            _ => return false,
        }
        self.release();
        true
    }

    /// An edit with its number, from the room.
    fn numbered(&mut self, seq: u64, payload: &str) {
        if self.applied.is_none_or(|applied| seq <= applied) {
            return;
        }
        // This editor's own, already known by its id, stays its own.
        self.waiting.entry(seq).or_insert_with(|| Waiting::Theirs(payload.to_owned()));
    }

    fn acknowledged(&mut self, id: u64, seq: u64) {
        let Some(own) = self.own.iter_mut().find(|o| o.id == id) else { return };
        own.seq = Some(seq);
        if self.applied.is_some_and(|applied| seq <= applied) {
            // A catch-up handed it over already, as someone else's; it is in the document.
            self.own.retain(|o| o.id != id);
            self.ready.push(Edit::Mine { id, seq });
        } else {
            self.waiting.insert(seq, Waiting::Mine(id));
        }
    }

    /// Hands over the edits that follow on from `applied`.
    fn release(&mut self) {
        let Some(mut applied) = self.applied else { return };
        while let Some(entry) = self.waiting.first_entry() {
            if *entry.key() != applied + 1 {
                break;
            }
            let (seq, waiting) = entry.remove_entry();
            applied = seq;
            match waiting {
                Waiting::Theirs(payload) => self.ready.push(Edit::Theirs { seq, payload }),
                Waiting::Mine(id) => {
                    self.own.retain(|o| o.id != id);
                    self.ready.push(Edit::Mine { id, seq });
                }
            }
        }
        self.applied = Some(applied);
        if self.waiting.is_empty() {
            self.gap_since = None;
        }
    }

    fn ask(&mut self, after: u64, now: Option<f64>) {
        self.asked = Some((after, now));
        self.requests.push(Request::Since { after });
    }

    /// Asks for the edits a gap is missing once it has stayed open for a while. `now` in seconds.
    pub(crate) fn tick(&mut self, now: f64) {
        let Some(applied) = self.applied else { return };
        let gap = self.waiting.keys().next().is_some_and(|first| *first > applied + 1);
        if !gap {
            self.gap_since = None;
            return;
        }
        let since = *self.gap_since.get_or_insert(now);
        let waiting_on_answer = self.asked.is_some_and(|(_, at)| at.is_none_or(|at| now - at < SINCE_WAIT));
        if now - since >= GAP_WAIT && !waiting_on_answer {
            self.ask(applied, Some(now));
        }
    }

    /// The edits to apply now. Only from here on does the host hear they are in the document: an
    /// editor busy with a drag takes them later, and a save meanwhile doesn't hold them.
    pub(crate) fn take(&mut self) -> Vec<Edit> {
        if let Some(seq) = self.applied {
            self.tell(seq);
        }
        self.take_untold()
    }

    /// [`Edits::take`] for an app that may not have them in the document at once: it says when
    /// ([`Edits::tell`]).
    pub(crate) fn take_untold(&mut self) -> Vec<Edit> {
        let edits = std::mem::take(&mut self.ready);
        for edit in &edits {
            self.follow(edit);
        }
        self.settle();
        edits
    }

    /// Tells the host that every edit through `seq` is in the document.
    pub(crate) fn tell(&mut self, seq: u64) {
        if self.told != Some(seq) {
            self.told = Some(seq);
            self.requests.push(Request::Applied { seq });
        }
    }

    /// An edit goes into the document: does the file hold it?
    fn follow(&mut self, edit: &Edit) {
        let kept = &mut self.kept;
        let saved = |id: u64, own: &Option<OwnSave>| own.as_ref().is_some_and(|s| id <= s.ids);
        match *edit {
            Edit::Theirs { seq, .. } => {
                kept.top = kept.top.max(seq);
                if let Some(own) = &mut kept.own {
                    own.missed = true;
                }
                self.stop_following();
            }
            Edit::Mine { id, seq } => {
                kept.top = kept.top.max(seq);
                if !saved(id, &kept.own)
                    && let Some(own) = &mut kept.own
                {
                    own.missed = true;
                }
                match &mut kept.following {
                    Some(f) if id <= f.ids && seq <= f.through + 1 => f.through = f.through.max(seq),
                    _ => self.stop_following(),
                }
            }
            Edit::Dropped { id } => kept.stray |= !saved(id, &kept.own),
        }
    }

    /// Nothing after this can add to what the followed save holds.
    fn stop_following(&mut self) {
        if let Some(f) = self.kept.following.take() {
            self.requests.push(Request::Held { seq: f.through });
        }
    }

    /// Every edit in the followed save has its number.
    fn settle(&mut self) {
        if self.kept.following.as_ref().is_some_and(|f| self.own.iter().all(|o| o.id > f.ids)) {
            self.stop_following();
        }
    }

    /// This editor just sent a save that holds everything handed over and submitted so far.
    pub(crate) fn own_saved(&mut self) {
        let ids = self.next_id;
        self.kept.own = Some(OwnSave { ids, missed: false });
        self.kept.stray = false;
        self.kept.following = Some(Following { ids, through: self.kept.top });
        self.settle();
    }

    /// The last save this editor sent holds every edit through `seq` (an app that works that out
    /// itself).
    pub(crate) fn held(&mut self, seq: u64) {
        self.kept.own = None;
        self.kept.through = seq;
        self.requests.push(Request::Held { seq });
    }

    /// Someone else saved the file, holding every edit through `through`.
    pub(crate) fn others_saved(&mut self, through: u64) {
        self.kept.own = None;
        self.kept.through = through;
    }

    /// The document has a change that never goes to the room.
    pub(crate) fn stray(&mut self) {
        self.kept.stray = true;
    }

    pub(crate) fn saved_through(&self) -> u64 {
        self.kept.through
    }

    /// Whether the file, as last saved, holds every edit in the document and every one of this
    /// editor's on its way.
    pub(crate) fn file_is_current(&self) -> bool {
        let kept = &self.kept;
        self.applied.is_some()
            && !kept.stray
            && match &kept.own {
                Some(own) => !own.missed && self.own.iter().all(|o| o.id <= own.ids),
                None => kept.top <= kept.through && self.own.is_empty(),
            }
    }

    pub(crate) fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}

fn seq_of(data: &Value) -> Option<u64> {
    data.get("seq").and_then(Value::as_u64)
}
