use super::*;
use gtd_core::{Edit, Update};

pub fn check(path: &Path, step: i32) {
    let path = path.join("activity.db");
    let db = if step == 0 {
        assert!(!path.exists());
        Library::open(&path).unwrap()
    } else {
        Library::open_current(&path).unwrap()
    };
    let mut client = Client::launch(db);
    if step == 0 {
        client.begin("Respond to updates", None);
        client.save("task").unwrap();
        for (time, next) in [(1, true), (2, false)] {
            client
                .app
                .update(
                    Agent,
                    Update {
                        task_id: "task".into(),
                        operation_id: format!("agent-{time}"),
                        edit: Edit::SetNext(next),
                    },
                    NOW + time,
                )
                .unwrap();
        }
        client.begin("Keep through suspension", None);
        client.checkpoint();
    }
    let db = Library::open_current(&path).unwrap();
    let events = db.unseen(Owner).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(
        client.draft.as_ref().unwrap().fields().title,
        "Keep through suspension"
    );
    if step == 2 {
        let first = events[0].sequence;
        client
            .edit(
                "task",
                "review-second",
                Edit::AcknowledgeEvent {
                    sequence: events[1].sequence,
                },
            )
            .unwrap();
        let remaining = db.unseen(Owner).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].sequence, first);
    }
}
