use serde_json::json;

use super::*;

fn member(id: &str, user: &str, name: &str, at: i64) -> Value {
    json!({ "connectionId": id, "userId": user, "name": name, "joinedAt": at })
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
    assert!(live.take_outbox().is_empty(), "nothing is sent outside a session");

    let mut live = joined_as_b();
    live.report(Some([1.0, 2.0]), "model", 0.0);
    assert_eq!(live.take_outbox(), [r#"{"cursor":[1.0,2.0],"space":"model"}"#]);
    live.report(Some([1.0, 2.0]), "model", 1.0);
    assert!(live.take_outbox().is_empty(), "unchanged is not sent again");

    live.report(Some([3.0, 4.0]), "model", 1.0);
    assert_eq!(live.take_outbox().len(), 1, "a change is sent");
    live.report(Some([5.0, 6.0]), "model", 1.01);
    assert!(live.take_outbox().is_empty(), "too soon after the last one");
    assert!(live.flush(1.02), "still waiting: the app repaints to send it");
    live.report(Some([7.0, 8.0]), "model", 1.03); // the newest replaces what waits
    assert!(!live.flush(1.06));
    assert_eq!(live.take_outbox(), [r#"{"cursor":[7.0,8.0],"space":"model"}"#]);

    live.report(None, "model", 2.0);
    assert_eq!(live.take_outbox(), [r#"{"cursor":null,"space":"model"}"#]);
}

#[test]
fn someone_new_is_sent_the_pointer_again() {
    let mut live = joined_as_b();
    live.report(Some([1.0, 2.0]), "model", 0.0);
    live.take_outbox();
    live.apply("memberJoined", &member("c", "3", "Cy", 30));
    live.report(Some([1.0, 2.0]), "model", 1.0);
    assert_eq!(live.take_outbox().len(), 1);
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
