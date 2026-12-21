use gtd_core::{
    Access::{Agent, Owner},
    Admission, AppendNote, CaptureTask, CreateProject, Error, Interactive, Library, LibraryWrite,
    TaskWrite,
    offers::{Audience, CaptureOffer, Offer, Rename},
    replication::{Resolution, SyncHealth},
};
use gtd_sync::{Device, DeviceAction, JoinState, Result, checked, now, worker};

pub fn reject_invalid(device: &Device, ticket: &[u8]) -> Result<()> {
    let host = Device::invitation(ticket)?;
    let mut invalid: serde_json::Value = serde_json::from_slice(ticket)?;
    invalid["expires"] = 0.into();
    if Device::invitation(&serde_json::to_vec(&invalid)?).is_ok()
        || device.join(ticket, "different-scope").is_ok()
    {
        return Err("Expired or mismatched ticket accepted".into());
    }
    let mut wrong: serde_json::Value = serde_json::from_slice(ticket)?;
    wrong["host"]["public"][0] = (host.public[0] ^ 1).into();
    if device
        .join(&serde_json::to_vec(&wrong)?, &host.project)
        .is_ok()
        || device.join_state()? != JoinState::Unpaired
    {
        return Err("Incorrect authority pin accepted".into());
    }
    Ok(())
}

fn concurrent_save(device: &Device, db: &mut Library, scope: &str) -> Result<()> {
    use std::time::{Duration, Instant};
    let dir = device.db.parent().unwrap();
    std::thread::scope(|threads| {
        let pass = threads.spawn(|| worker::sync_once(device, || false).map_err(|e| e.to_string()));
        let deadline = Instant::now() + Duration::from_secs(8);
        while !dir.join("pulling").exists() {
            if Instant::now() > deadline || pass.is_finished() {
                return Err("No in-flight pull".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if device.lock("worker").is_ok() {
            return Err("Second sender admitted".into());
        }
        let write = capture(&format!("late-{scope}"), Some("kitchen"));
        checked(db.execute(Owner, write.into(), now()))?;
        std::fs::write(dir.join("saved"), [])?;
        let report = pass.join().map_err(|_| "Worker panicked")??;
        if SyncHealth::after_pass(&report) != SyncHealth::NotSynced || report.pending != 1 {
            return Err("Concurrent save was not queued for a second pass".into());
        }
        Ok(())
    })
}

fn capture(id: &str, project: Option<&str>) -> TaskWrite {
    CaptureOffer::for_collection(Audience::Owner, project)
        .unwrap()
        .command(
            CaptureTask {
                operation_id: format!("save-{id}"),
                task_id: id.into(),
                title: id.into(),
                next: false,
            },
            None,
        )
}

fn queue(db: &mut Library, scope: &str) -> Result<()> {
    let note = TaskWrite::Append(AppendNote {
        operation_id: format!("append-{scope}"),
        note_id: format!("note-{scope}"),
        task_id: Some(scope.into()),
        body: "From iPhone".into(),
        sources: vec![],
    });
    let writes = vec![capture(scope, Some("kitchen")), note];
    let queued = checked(db.execute_tasks(Owner, writes, now()))?;
    if queued != [Admission::Pending, Admission::Pending] {
        return Err("Offline edits not queued".into());
    }
    Ok(())
}

fn resolve(db: &mut Library, keep: bool) -> Result<()> {
    let mut conflicts = checked(db.replication_conflicts(Owner))?;
    if conflicts.len() != 1 {
        return Err("Expected one dispute".into());
    }
    let c = conflicts.remove(0);
    let replace = c.offers.replace.ok_or("Missing rename offer")?;
    if db.resolve_conflict(Agent, &c.key, Resolution::KeepServer, now()) != Err(Error::Denied) {
        return Err("Agent could resolve owner conflict".into());
    }
    let mut stale = replace.clone();
    stale.expected.push('!');
    if db
        .resolve_conflict(
            Owner,
            &c.key,
            stale.command("stale".into(), "Wrong".into()),
            now(),
        )
        .is_ok()
        || checked(db.replication_conflicts(Owner))?.len() != 1
    {
        return Err("Stale choice cleared the dispute".into());
    }
    if keep {
        checked(db.resolve_conflict(Owner, &c.offers.keep, Resolution::KeepServer, now()))
    } else {
        let choice = replace.command("reviewed".into(), "Reviewed".into());
        checked(db.resolve_conflict(Owner, &replace.key, choice, now()))
    }
}

pub fn exercise(device: &Device, command: &str) -> Result<()> {
    let mut db = device.library()?;
    if checked(db.can_run_shared_jobs())? {
        return Err("Replica gained authority".into());
    }
    let scope = if checked(db.is_paired_project())? {
        "project"
    } else {
        "owner"
    };
    match command {
        "scope" if scope == "project" => {
            let create = LibraryWrite::CreateProject(CreateProject {
                operation_id: "forbidden".into(),
                id: "private".into(),
                name: "Private".into(),
                area_id: None,
            });
            if device.devices(DeviceAction::List).is_ok()
                || db
                    .execute(Owner, capture("forbidden-task", None).into(), now())
                    .is_ok()
                || db.execute(Owner, create, now()).is_ok()
            {
                return Err("Project access escaped scope".into());
            }
        }
        "scope" => {
            device.devices(DeviceAction::List)?;
        }
        "queue" => queue(&mut db, scope)?,
        "race" => concurrent_save(device, &mut db, scope)?,
        "diverge" => {
            let rename = Offer {
                task_id: scope,
                args: Rename { expected: scope },
            }
            .command(format!("rename-{scope}"), "Local".into());
            checked(db.execute_tasks(
                Owner,
                vec![rename, capture(&format!("extra-{scope}"), Some("kitchen"))],
                now(),
            ))?;
        }
        "resolve" => resolve(&mut db, scope == "project")?,
        "dirty" => {
            let status = checked(db.replica_status(Owner))?;
            if SyncHealth::Synced.recheck(status.as_ref()) != SyncHealth::NotSynced {
                return Err("Local changes did not invalidate sync status".into());
            }
        }
        _ => return Err("Unknown trial action".into()),
    }
    Ok(())
}
