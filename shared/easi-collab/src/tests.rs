use serde_json::json;

use super::*;
use crate::edits::{Edit, Request};

fn member(id: &str, user: &str, name: &str, at: i64) -> Value {
    json!({ "connectionId": id, "userId": user, "name": name, "joinedAt": at })
}

/// The presence states waiting for the host.
fn presence(live: &mut Live) -> Vec<String> {
    live.take_outbox()
        .into_iter()
        .filter_map(|out| match out {
            Out::Presence(state) => Some(state),
            Out::Edits(_) | Out::Leave(_) => None,
        })
        .collect()
}

/// The edit requests waiting for the host.
fn requests(live: &mut Live) -> Vec<Request> {
    live.take_outbox()
        .into_iter()
        .filter_map(|out| match out {
            Out::Edits(request) => Some(request),
            Out::Presence(_) | Out::Leave(_) => None,
        })
        .collect()
}

fn joined_as_b() -> Live {
    let mut live = Live::default();
    live.apply(
        "joined",
        &json!({
            "connectionId": "b",
            "itemId": 7,
            "members": [member("a", "1", "Ada Admin", 10), member("b", "2", "Bo", 20)],
            "presence": { "a": r#"{"cursor":[1.5,2.5],"space":"model"}"# },
            "seq": 0,
            "saved": null,
        }),
    );
    live
}

#[test]
fn joining_lists_the_others_with_their_last_pointer() {
    let live = joined_as_b();
    assert!(live.is_live());
    let others: Vec<_> = live.others().collect();
    assert_eq!(others.len(), 1);
    assert_eq!(others[0].0.name, "Ada Admin");
    assert_eq!(others[0].1.unwrap().cursor, Some([1.5, 2.5]));
    assert_eq!(others[0].1.unwrap().space, "model");
    // The oldest saves.
    assert!(!live.saves());
}

#[test]
fn people_come_and_go_in_join_order() {
    let mut live = joined_as_b();
    live.apply("memberJoined", &member("c", "3", "Cy", 30));
    live.apply("memberJoined", &member("c", "3", "Cy", 30)); // a repeat is not a second person
    assert_eq!(live.members().iter().map(|m| m.connection_id.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    live.apply("presence", &json!({ "connectionId": "c", "state": r#"{"cursor":null,"space":"paper:Layout1"}"# }));
    live.apply("memberLeft", &json!({ "connectionId": "a" }));
    assert!(live.saves(), "with the oldest gone, this person saves");
    let others: Vec<_> = live.others().map(|(m, p)| (m.name.clone(), p.cloned())).collect();
    assert_eq!(others, [("Cy".to_owned(), Some(Presence { cursor: None, space: "paper:Layout1".into() }))]);
}

#[test]
fn malformed_events_change_nothing() {
    let mut live = joined_as_b();
    live.apply("memberJoined", &json!({ "name": "no id" }));
    live.apply("presence", &json!({ "connectionId": "a" }));
    live.apply("presence", &json!({ "connectionId": "a", "state": "not json" }));
    live.apply("somethingElse", &json!({}));
    assert_eq!(live.members().len(), 2);
    assert_eq!(live.others().next().unwrap().1, Some(&Presence::default()), "an unreadable state is no pointer");
    let mut cold = Live::default();
    cold.apply("joined", &json!({ "members": [] }));
    assert!(!cold.is_live(), "a joined without a connection id is not a session");
}

#[test]
fn a_bad_pointer_is_no_pointer() {
    for state in [r#"{"cursor":[1],"space":"m"}"#, r#"{"cursor":["x",2],"space":"m"}"#, r#"{"cursor":[1,2,3],"space":"m"}"#] {
        assert_eq!(Presence::parse(state).cursor, None, "{state}");
    }
}

#[test]
fn presence_is_sent_when_it_changes_and_at_most_twenty_times_a_second() {
    let mut live = Live::default();
    live.report(Some([1.0, 2.0]), "model", 0.0);
    assert!(presence(&mut live).is_empty(), "nothing is sent outside a session");

    let mut live = joined_as_b();
    live.report(Some([1.0, 2.0]), "model", 0.0);
    assert_eq!(presence(&mut live), [r#"{"cursor":[1.0,2.0],"space":"model"}"#]);
    live.report(Some([1.0, 2.0]), "model", 1.0);
    assert!(presence(&mut live).is_empty(), "unchanged is not sent again");

    live.report(Some([3.0, 4.0]), "model", 1.0);
    assert_eq!(presence(&mut live).len(), 1, "a change is sent");
    live.report(Some([5.0, 6.0]), "model", 1.01);
    assert!(presence(&mut live).is_empty(), "too soon after the last one");
    assert!(live.flush(1.02), "still waiting: the app repaints to send it");
    live.report(Some([7.0, 8.0]), "model", 1.03); // the newest replaces what waits
    assert!(!live.flush(1.06));
    assert_eq!(presence(&mut live), [r#"{"cursor":[7.0,8.0],"space":"model"}"#]);

    live.report(None, "model", 2.0);
    assert_eq!(presence(&mut live), [r#"{"cursor":null,"space":"model"}"#]);
}

#[test]
fn someone_new_is_sent_the_pointer_again() {
    let mut live = joined_as_b();
    live.report(Some([1.0, 2.0]), "model", 0.0);
    presence(&mut live);
    live.apply("memberJoined", &member("c", "3", "Cy", 30));
    live.report(Some([1.0, 2.0]), "model", 1.0);
    assert_eq!(presence(&mut live).len(), 1);
}

#[test]
fn the_session_is_for_one_document() {
    let mut live = Live::default();
    assert!(!live.is_session_doc(5), "no session, no document");
    let mut live = joined_as_b();
    assert!(live.is_session_doc(5));
    assert!(!live.is_session_doc(6), "another tab is not the shared file");
    assert!(live.is_session_doc(5));
}

#[test]
fn a_person_keeps_their_colour_and_gets_initials() {
    let a = Member { connection_id: "x".into(), user_id: "42".into(), name: "ada  lovelace".into(), joined_at: 0 };
    let b = Member { connection_id: "y".into(), ..a.clone() };
    assert_eq!(a.color(), b.color(), "same person, new connection, same colour");
    assert_eq!(a.initials(), "AL");
    assert_eq!(Member { name: "".into(), ..a.clone() }.initials(), "?");
    assert_eq!(Member { name: "(Bo) [Ng]".into(), ..a }.initials(), "BN");
}

// ---- edits --------------------------------------------------------------------------------------

fn joined_at(seq: u64, from: Option<u64>) -> Live {
    let mut live = Live::default();
    let mut data = json!({ "connectionId": "b", "members": [member("a", "1", "Ada", 10), member("b", "2", "Bo", 20)], "seq": seq });
    if let Some(from) = from {
        data["from"] = json!(from);
    }
    live.apply("joined", &data);
    live
}

fn op(seq: u64, by: &str, payload: &str) -> Value {
    json!({ "seq": seq, "baseSeq": 0, "connectionId": by, "userId": "1", "payload": payload })
}

fn theirs(seq: u64, payload: &str) -> Edit {
    Edit::Theirs { seq, payload: payload.into() }
}

#[test]
fn a_join_catches_up_from_where_the_opened_file_stands() {
    let mut live = joined_at(7, Some(4));
    assert_eq!(live.applied(), Some(4));
    live.take_edits();
    assert_eq!(requests(&mut live), [Request::Since { after: 4 }, Request::Applied { seq: 4 }]);
    live.apply("since", &json!({ "resync": false, "head": 7, "ops": [op(5, "a", "e5"), op(6, "a", "e6")], "more": true }));
    assert_eq!(live.take_edits(), [theirs(5, "e5"), theirs(6, "e6")]);
    assert_eq!(requests(&mut live), [Request::Since { after: 6 }, Request::Applied { seq: 6 }], "more: ask again from the last");
    live.apply("since", &json!({ "resync": false, "head": 7, "ops": [op(7, "a", "e7")], "more": false }));
    assert_eq!(live.take_edits(), [theirs(7, "e7")]);
    assert_eq!(live.applied(), Some(7));
}

#[test]
fn without_a_starting_point_a_join_starts_at_the_rooms_latest() {
    let mut live = joined_at(9, None);
    assert_eq!((live.applied(), live.joined_range()), (Some(9), Some((9, 9))));
    live.take_edits();
    assert_eq!(requests(&mut live), [Request::Applied { seq: 9 }], "nothing to catch up");
}

#[test]
fn the_others_edits_wait_for_the_ones_before_them() {
    let mut live = joined_at(0, None);
    live.apply("ops", &op(2, "a", "two"));
    assert!(live.take_edits().is_empty(), "1 is missing");
    live.apply("ops", &op(1, "a", "one"));
    assert_eq!(live.take_edits(), [theirs(1, "one"), theirs(2, "two")]);
    live.apply("ops", &op(2, "a", "two again"));
    assert!(live.take_edits().is_empty(), "an edit already applied is not applied twice");
}

#[test]
fn an_edit_not_taken_yet_is_not_said_to_be_in_the_document() {
    let mut live = joined_at(0, None);
    live.take_edits();
    requests(&mut live);
    live.apply("ops", &op(1, "a", "one"));
    assert_eq!(requests(&mut live), [], "the editor is busy: a save now doesn't hold it");
    live.take_edits();
    assert_eq!(requests(&mut live), [Request::Applied { seq: 1 }]);
}

#[test]
fn this_editors_edit_comes_back_in_its_place() {
    let mut live = joined_at(0, None);
    requests(&mut live);
    let id = live.submit("mine".into()).unwrap();
    assert_eq!(requests(&mut live), [Request::Submit { id, base: 0, payload: "mine".into() }]);
    assert!(live.has_unnumbered());
    // Someone else's was numbered first, but its news comes after the hub's answer to ours.
    live.apply("submitted", &json!({ "id": id, "seq": 2 }));
    assert!(!live.has_unnumbered());
    assert!(live.take_edits().is_empty(), "1 is missing");
    live.apply("ops", &op(1, "a", "theirs"));
    assert_eq!(live.take_edits(), [theirs(1, "theirs"), Edit::Mine { id, seq: 2 }]);
}

#[test]
fn a_rejoin_sends_unnumbered_edits_again_and_catches_up_from_the_last_applied() {
    let mut live = joined_at(3, None);
    let id = live.submit("mine".into()).unwrap();
    requests(&mut live);
    // The connection dropped; the new one hears the room is at 5, and the host's starting point
    // (for the file it opened) no longer matters.
    live.apply("joined", &json!({ "connectionId": "b2", "members": [], "seq": 5, "from": 1 }));
    assert_eq!(requests(&mut live), [Request::Since { after: 3 }, Request::Submit { id, base: 3, payload: "mine".into() }]);
    // The catch-up brings this editor's own edit back, numbered under the old connection.
    live.apply("since", &json!({ "resync": false, "head": 5, "ops": [op(4, "b", "mine"), op(5, "a", "five")], "more": false }));
    assert_eq!(live.take_edits(), [theirs(4, "mine"), theirs(5, "five")]);
    live.apply("submitted", &json!({ "id": id, "seq": 6 }));
    live.apply("ops", &op(7, "a", "seven"));
    assert_eq!(live.take_edits(), [Edit::Mine { id, seq: 6 }, theirs(7, "seven")]);
}

#[test]
fn an_edit_the_hub_refuses_is_sent_again_then_given_up() {
    let mut live = joined_at(0, None);
    requests(&mut live);
    let id = live.submit("too big".into()).unwrap();
    for _ in 0..2 {
        live.apply("submitFailed", &json!({ "id": id }));
        assert!(matches!(requests(&mut live).as_slice(), [Request::Submit { .. }, ..]), "sent again");
    }
    // Every request so far was its first send plus two more: the third refusal gives it up.
    requests(&mut live);
    live.apply("submitFailed", &json!({ "id": id }));
    assert_eq!(live.take_edits(), [Edit::Dropped { id }]);
    assert!(!live.has_unnumbered());
}

#[test]
fn a_gap_that_stays_open_is_filled_from_the_room() {
    let mut live = joined_at(0, None);
    requests(&mut live);
    live.apply("ops", &op(2, "a", "two"));
    live.tick(10.0);
    live.tick(12.0);
    assert!(requests(&mut live).iter().all(|r| !matches!(r, Request::Since { .. })), "not yet");
    live.tick(13.5);
    assert!(requests(&mut live).contains(&Request::Since { after: 0 }));
    live.tick(14.0);
    assert!(requests(&mut live).is_empty(), "asked once while the answer is on its way");
}

#[test]
fn a_room_that_lost_the_edits_asks_for_a_reload() {
    let mut live = joined_at(5, Some(1));
    live.apply("since", &json!({ "resync": true, "head": 5, "ops": [], "more": false }));
    assert!(live.needs_reload());
}

#[test]
fn nothing_is_submitted_outside_a_session() {
    let mut live = Live::default();
    assert_eq!(live.submit("x".into()), None);
    assert!(requests(&mut live).is_empty());
}

#[test]
fn joining_waits_a_frame_for_the_file_sent_before_it() {
    let events = |names: &[&str]| names.iter().map(|n| (n.to_string(), json!(null))).collect::<Vec<_>>();
    let mut held = Vec::new();
    assert_eq!(due(&mut held, events(&["presence", "joined", "ops"])), events(&["presence"]));
    assert_eq!(due(&mut held, events(&["memberJoined"])), events(&["joined", "ops", "memberJoined"]), "in order, one frame later");
    assert_eq!(due(&mut held, events(&["ops"])), events(&["ops"]), "nothing else waits");
}

#[test]
fn leaving_tells_the_host_once_and_ignores_the_room_after() {
    let mut live = joined_as_b();
    assert!(live.is_session_doc(1));
    live.report(Some([1.0, 2.0]), "model", 0.0);
    let id = live.submit("mine".into()).unwrap();
    live.leave("this file has a password");
    assert!(!live.is_live());
    assert_eq!(live.off(), Some("this file has a password"));
    assert_eq!(live.others().count(), 0, "nobody is shown");
    let out = live.take_outbox();
    assert!(matches!(out.as_slice(), [Out::Leave("this file has a password")]), "only the leave goes, not what waited: {out:?}");
    live.leave("again");
    assert!(live.take_outbox().is_empty(), "the host is told once");
    assert_eq!(live.off(), Some("this file has a password"));
    // The room's events until the host has left change nothing.
    live.apply("ops", &json!({ "seq": 1, "baseSeq": 0, "connectionId": "a", "payload": "theirs" }));
    live.apply("submitted", &json!({ "id": id, "seq": 2 }));
    live.apply("memberJoined", &member("c", "3", "Cy", 30));
    live.apply("joined", &json!({ "connectionId": "b2", "members": [member("b2", "2", "Bo", 40)], "seq": 2 }));
    assert!(!live.is_live() && live.take_edits().is_empty() && live.members().is_empty());
    assert!(live.submit("more".into()).is_none(), "nothing more is sent");
    assert!(!live.is_session_doc(1));
    live.report(Some([3.0, 4.0]), "model", 1.0);
    assert!(live.take_outbox().is_empty());
}

/// `b`'s editor, live at `from`, with `a` in the room and up.
fn live_with_a(from: u64) -> Live {
    let mut live = joined_at(from, None);
    live.apply("presence", &json!({ "connectionId": "a", "state": "{}" }));
    live.take_edits();
    requests(&mut live);
    live
}

fn saved_by(who: &str, through: u64) -> Value {
    json!({ "versionId": 7, "throughSeq": through, "connectionId": who, "userId": "1", "name": "Al", "at": 1 })
}

fn held(live: &mut Live) -> Vec<u64> {
    requests(live).into_iter().filter_map(|r| if let Request::Held { seq } = r { Some(seq) } else { None }).collect()
}

#[test]
fn someone_elses_save_holds_the_edits_through_the_one_it_names() {
    let mut live = live_with_a(3);
    assert!(live.file_is_current(), "as opened");
    live.apply("ops", &op(4, "a", "four"));
    assert!(live.file_is_current(), "not in the document yet");
    live.take_edits();
    assert!(!live.file_is_current());
    live.apply("saved", &saved_by("a", 3));
    assert!(!live.file_is_current(), "their save was made before it");
    live.apply("saved", &saved_by("a", 4));
    assert!(live.file_is_current());
    live.apply("ops", &op(5, "a", "five"));
    live.take_edits();
    assert!(!live.file_is_current(), "an edit since");
}

#[test]
fn someone_elses_save_doesnt_hold_an_edit_still_on_its_way() {
    let mut live = live_with_a(0);
    let id = live.submit("mine".into()).unwrap();
    live.apply("saved", &saved_by("a", 0));
    assert!(!live.file_is_current());
    live.apply("submitted", &json!({ "id": id, "seq": 1 }));
    live.take_edits();
    assert!(!live.file_is_current(), "numbered after their save");
    live.apply("saved", &saved_by("a", 1));
    assert!(live.file_is_current());
}

#[test]
fn a_save_that_is_ahead_of_this_editor_holds_all_it_has() {
    let mut live = live_with_a(0);
    live.apply("ops", &op(1, "a", "one"));
    live.apply("ops", &op(2, "a", "two"));
    live.apply("saved", &saved_by("a", 2));
    assert!(live.file_is_current(), "nothing here is unsaved");
    live.take_edits();
    assert!(live.file_is_current());
}

#[test]
fn a_page_recording_the_version_it_opened_is_no_save() {
    let mut live = live_with_a(0);
    live.apply("ops", &op(1, "a", "one"));
    live.take_edits();
    live.apply("memberJoined", &member("c", "3", "Cy", 30));
    live.apply("saved", &saved_by("c", 1));
    assert!(!live.file_is_current(), "their editor isn't up yet");
    live.apply("presence", &json!({ "connectionId": "c", "state": "{}" }));
    live.apply("saved", &saved_by("c", 1));
    assert!(live.file_is_current());
}

#[test]
fn an_own_save_right_after_typing_holds_what_was_typed() {
    let mut live = live_with_a(3);
    let (one, two) = (live.submit("one".into()).unwrap(), live.submit("two".into()).unwrap());
    live.own_saved();
    assert!(live.file_is_current());
    assert!(held(&mut live).is_empty(), "not numbered yet");
    live.apply("submitted", &json!({ "id": one, "seq": 4 }));
    live.take_edits();
    assert!(live.file_is_current());
    assert!(held(&mut live).is_empty(), "one is on its way");
    live.apply("submitted", &json!({ "id": two, "seq": 5 }));
    live.take_edits();
    assert!(live.file_is_current());
    assert_eq!(held(&mut live), [5], "said once");
    live.submit("three".into()).unwrap();
    assert!(!live.file_is_current(), "typed since");
}

#[test]
fn an_own_save_doesnt_hold_someone_elses_edit_numbered_before_its_last() {
    let mut live = live_with_a(0);
    let id = live.submit("mine".into()).unwrap();
    live.own_saved();
    live.apply("submitted", &json!({ "id": id, "seq": 2 }));
    live.apply("ops", &op(1, "a", "theirs"));
    live.take_edits();
    assert_eq!(held(&mut live), [0], "not 1, so not 2 either");
    assert!(!live.file_is_current(), "theirs isn't in the file");
    live.apply("saved", &saved_by("a", 2));
    assert!(live.file_is_current());
}

#[test]
fn an_edit_waiting_when_the_save_went_isnt_in_it() {
    let mut live = live_with_a(0);
    live.apply("ops", &op(1, "a", "theirs"));
    live.own_saved();
    assert_eq!(held(&mut live), [0]);
    live.take_edits();
    assert!(!live.file_is_current());
}

#[test]
fn what_was_typed_after_the_save_isnt_held() {
    let mut live = live_with_a(0);
    let one = live.submit("one".into()).unwrap();
    live.own_saved();
    let two = live.submit("two".into()).unwrap();
    live.apply("submitted", &json!({ "id": one, "seq": 1 }));
    live.apply("submitted", &json!({ "id": two, "seq": 2 }));
    live.take_edits();
    assert_eq!(held(&mut live), [1]);
    assert!(!live.file_is_current());
    live.own_saved();
    assert_eq!(held(&mut live), [2], "all numbered already: said at once");
    assert!(live.file_is_current());
}

#[test]
fn only_an_own_save_holds_what_the_room_never_got() {
    let mut live = live_with_a(0);
    let id = live.submit("too big".into()).unwrap();
    for _ in 0..3 {
        live.apply("submitFailed", &json!({ "id": id }));
    }
    live.take_edits();
    live.apply("saved", &saved_by("a", 0));
    assert!(!live.file_is_current());
    live.own_saved();
    assert!(live.file_is_current());
    live.stray();
    live.apply("saved", &saved_by("a", 0));
    assert!(!live.file_is_current());
}

#[test]
fn a_sent_save_is_dealt_with_once_and_only_in_a_room() {
    let mut live = Live::default();
    live.sent_save();
    assert!(!live.take_sent_save());
    let mut live = live_with_a(0);
    live.sent_save();
    assert!(live.take_sent_save());
    assert!(!live.take_sent_save());
}

#[test]
fn the_app_can_say_later_what_is_in_the_document() {
    let mut live = live_with_a(0);
    live.apply("ops", &op(1, "a", "one"));
    assert_eq!(live.take_edits_untold(), [theirs(1, "one")]);
    assert_eq!(requests(&mut live), []);
    live.tell_applied(1);
    live.tell_applied(1);
    assert_eq!(requests(&mut live), [Request::Applied { seq: 1 }]);
}
