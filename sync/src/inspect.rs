use gtd_core::{
    Access::Owner,
    Library,
    replication::{InstallationRole, ReplicaStatus, SyncHealth},
};
use gtd_sync::Result;
use serde_json::json;
use std::path::Path;

pub const HELP: &str = "gtd-sync — local owner commands. Set GTD_DB to the absolute SQLite path.
  inspect                      Read library identity, role, grants count, replica state and open project IDs as JSON
  status | conflicts | list    Read replica status, disputed edits or active tasks
  command-status OP            Read a local owner operation's status after interruption
  serve IP:PORT                Host sync on a private address
  owner invite IP:PORT         Print a private whole-library invitation for your Mac (five minutes)
  owner approve CODE           Grant owner access using the code displayed on the joining Mac
  owner cancel                 Cancel a whole-library invitation or pending request
  owner list | owner revoke KEY  List or revoke whole-library devices by full key
  invite PROJECT_ID IP:PORT    Create a private project ticket (optional --qr)
  join PROJECT_ID              Read ticket from stdin into a new replica
  pending | approve KEY        Compare the full key with the owner before approval (optional --agent HANDLE)
  revoke KEY                   Remove a grant
  once | watch                 Sync a replica once or continuously
  resolve ACTOR OP keep        Accept main version, or use rename EXPECTED TITLE
  init PROJECT_ID NAME         Create a separate new library
  migrate                      Upgrade an existing schema 36 library to 37
  capture PROJECT_ID ID TITLE | rename ID EXPECTED TITLE | note ID BODY

Moving an existing Mac library to Linux needs an owner-authorized handoff.
Use server/linux/README.md (Agent setup) and server/linux/handoff.py from the checkout.
Do not init or join the destination first. Resume interruptions with the same journal.
Only local owners should run these commands. For scoped access use gtd-server --help.";

pub fn show(path: &Path) -> Result<()> {
    if !path.is_file() {
        return Err("No library file. Check GTD_DB against the active Next installation, including any joined library. Do not initialize a replacement.".into());
    }
    let state = Library::inspect(path, Owner).map_err(|error| match error {
        gtd_core::Error::OlderSchema => {
            "Inspection requires schema 37. Owners can back up and migrate schema 36. Preserve older files.".to_owned()
        }
        gtd_core::Error::NewerSchema => {
            "Use a newer gtd-sync matching this installation.".to_owned()
        }
        gtd_core::Error::Invalid => {
            "Check GTD_DB and the library version. Inspection cannot upgrade the database."
                .to_owned()
        }
        other => format!("Cannot inspect the library: {other:?}"),
    })?;
    println!("{}", summary(state));
    Ok(())
}

fn summary(state: gtd_core::replication::Installation) -> serde_json::Value {
    let projects: Vec<_> = state
        .projects
        .iter()
        .map(|p| json!({"id":p.id,"name":p.name}))
        .collect();
    // Inspect has no live connection or completed pass to attest to.
    let health = SyncHealth::observed(state.replica.as_ref());
    let replica = match state.replica {
        Some(ReplicaStatus::Ready(r)) => json!({
            "state":"ready","through":r.through,"pending":r.pending,
            "conflicts":r.conflicts,"denied":r.denied,"uncertain":r.uncertain
        }),
        Some(ReplicaStatus::Unavailable(mode)) => json!({"state":"unavailable","reason":mode}),
        None => json!(null),
    };
    let guidance = match state.installation_role {
        InstallationRole::Active if state.granted_devices == 0 => {
            "Main device with no device grants. To join this library, use owner invite IP:PORT. For a VPS transfer, verify the owner, host and backup, reserve a fresh destination and run server/linux/handoff.py. Do not pair first."
        }
        InstallationRole::Active => {
            "Main device with grants. Check peers before changing authority. A grant does not prove a live connection."
        }
        InstallationRole::Replica(_) => {
            "Client. Check the main device and pending changes. Never promote a replica automatically."
        }
        _ => {
            "Handoff in progress. Check both roles and resume with the same journal. Never restart an old writer after release."
        }
    };
    json!({
        "library":state.library,"generation":state.generation,"epoch":state.epoch,
        "role":state.role,"granted_devices":state.granted_devices,"replica":replica,
        "replica_scope":state.installation_role.replica_scope(),"sync_health":health,
        "open_projects":projects,"guidance":guidance
    })
}

#[test]
fn inspection_cannot_infer_a_completed_pass_from_empty_queues() {
    use gtd_core::replication::{Installation, ReplicaScope, SyncReport};
    let role = InstallationRole::Replica(ReplicaScope::Projects);
    let state = Installation {
        installation_role: role,
        role: role.name().into(),
        library: "l".into(),
        generation: "g".into(),
        epoch: 1,
        granted_devices: 0,
        projects: vec![],
        replica: Some(ReplicaStatus::Ready(SyncReport::default())),
    };
    let out = summary(state);
    assert_eq!(out["role"], "replica");
    assert_eq!(out["replica_scope"], "projects");
    assert_eq!(out["replica"]["pending"], 0);
    assert!(out["sync_health"].is_null());
}
