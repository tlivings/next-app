use gtd_core::{
    Access::Owner,
    CaptureTask, Interactive, LibraryWrite,
    offers::{Append, Audience, CaptureOffer, Offer, Rename},
};
use gtd_sync::{Device, DeviceAction, Result, checked, now, pairing_code, random_id, worker};
use std::{io::Read, path::PathBuf};
mod inspect;

fn owner(device: &Device, args: &[&str]) -> Result<()> {
    if device.state()?.remote.is_some() {
        return Err("Run this on the main device.".into());
    }
    match args {
        ["invite", address] => {
            let devices = device.devices(DeviceAction::Invite(address.parse()?))?;
            let ticket = devices.invitation.ok_or("No active invitation")?;
            println!(
                "Private whole-library invitation. Paste only the JSON line in Settings → Sync → Use invitation."
            );
            println!("{ticket}");
            println!(
                "Approve only with the code shown on your own Mac. This grants all projects, private notes and agent management."
            );
        }
        ["approve", code] => {
            let devices = device.devices(DeviceAction::List)?;
            let (peer, approval) = devices.approve_offer().ok_or(
                "No current whole-library request. Request access on the Mac within five minutes.",
            )?;
            if !pairing_code(peer).eq_ignore_ascii_case(code) {
                return Err("Code mismatch. Access was not granted. Cancel the invitation if you don't recognize the request.".into());
            }
            device.devices(approval)?;
            println!(
                "Approved. On your Mac choose Finish pairing, then Restart Next and open library."
            );
        }
        ["cancel"] => {
            device.devices(DeviceAction::Cancel)?;
            println!("No open whole-library invitation.");
        }
        ["list"] => {
            for peer in device.devices(DeviceAction::List)?.peers {
                println!("{peer}");
            }
        }
        ["revoke", key] => {
            device.devices(DeviceAction::Revoke(key.to_string()))?;
            println!("Device revoked.");
        }
        _ => return Err("See gtd-sync --help for whole-library commands.".into()),
    }
    Ok(())
}

fn migrate(path: &std::path::Path, remote_library: Option<&str>) -> Result<()> {
    use gtd_core::Library;
    if let Some(expected) = remote_library {
        checked(Library::open_replica(path))?;
        if checked(Library::inspect(path, Owner))?.library != expected {
            return Err("Replica does not match the paired library".into());
        }
    } else {
        checked(checked(Library::open(path))?.pairing_library(Owner))?;
    }
    Ok(())
}

#[test]
fn migration_checks_the_paired_replica_without_requiring_authority() {
    use gtd_core::{Library, replication::outbox::Policy};
    let path = std::env::temp_dir().join(format!("next-replica-{}.db", std::process::id()));
    let mut main = Library::open(":memory:").unwrap();
    let route = main.grant_owner_replica(Owner, "phone").unwrap();
    let expected = route.library.clone();
    let policy = Policy {
        timeout_ms: 10,
        retry_ms: 1,
        max_delay_ms: 5,
        max_attempts: 5,
    };
    Library::open(&path)
        .unwrap()
        .initialize_owner_replica(Owner, route, &[1; 32], policy)
        .unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 36)
        .unwrap();
    migrate(&path, Some(&expected)).unwrap();
    assert!(migrate(&path, Some("different")).is_err());
    assert!(migrate(&path, None).is_err());
    assert!(
        Library::open_current(&path)
            .unwrap()
            .check_authority()
            .is_err()
    );
    std::fs::remove_file(path).unwrap();
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(args.as_slice(), [] | ["--help" | "-h" | "help"]) {
        println!("{}", inspect::HELP);
        return Ok(());
    }
    let db = PathBuf::from(
        std::env::var_os("GTD_DB").ok_or("Set GTD_DB to the library path. Run gtd-sync --help.")?,
    );
    if args == ["inspect"] {
        return inspect::show(&db);
    }
    let device = Device::open(db)?;
    match args.as_slice() {
        ["owner", rest @ ..] => owner(&device, rest)?,
        ["handoff", rest @ ..] => gtd_sync::handoff::run(&device, rest)?,
        ["migrate"] if device.db.is_file() => {
            let state = device.state()?;
            migrate(
                &device.db,
                state.remote.as_ref().map(|peer| peer.library.as_str()),
            )?;
        }
        ["init", project, name] => {
            let input = gtd_core::CreateProject {
                operation_id: random_id()?,
                id: project.to_string(),
                name: name.to_string(),
                area_id: None,
            };
            checked(device.create()?.execute_outcome(
                Owner,
                LibraryWrite::CreateProject(input),
                now(),
            ))?;
        }
        ["invite", project, addr] => device.invite(project, addr.parse()?, false)?,
        ["invite", project, addr, "--qr"] => device.invite(project, addr.parse()?, true)?,
        ["probe", addr] => worker::probe(&device, addr.parse()?)?,
        ["serve", addr] => worker::serve(device, addr.parse()?)?,
        ["serve", addr, "--maintenance"] => worker::serve_main(device, addr.parse()?)?,
        ["join", project] => {
            let mut input = Vec::new();
            std::io::stdin().take(4096).read_to_end(&mut input)?;
            device.join(&input, project)?;
            println!("{}", device.public_key()?);
        }
        ["pending"] => device.pending()?,
        ["approve", peer] => device.approve(peer, None)?,
        ["approve", peer, "--agent", handle] => device.approve(peer, Some(handle))?,
        ["revoke", peer] => device.revoke(peer)?,
        ["once"] => worker::run(&device, false)?,
        ["watch"] => {
            let (stop, signal) = std::sync::mpsc::channel();
            gtd_sync::shutdown::on_termination(move || {
                let _ = stop.send(());
            })?;
            worker::drive(
                &device,
                true,
                |online| {
                    if !online {
                        eprintln!("Sync interrupted. Retrying.");
                    }
                },
                |delay| match signal.recv_timeout(delay) {
                    Ok(()) => worker::Wake::Stop,
                    Err(_) => worker::Wake::Timeout,
                },
            )?;
            worker::run(&device, false)?;
        }
        ["conflicts"] => {
            let conflicts = checked(device.library()?.replication_conflicts(Owner))?;
            println!("{}", serde_json::to_string(&conflicts)?);
        }
        ["resolve", actor, op, choice @ ..] => {
            let mut db = device.library()?;
            let conflict = checked(db.replication_conflicts(Owner))?
                .into_iter()
                .find(|c| c.key.actor == *actor && c.key.operation_id == *op)
                .ok_or("Refresh conflicts before resolving.")?;
            let (key, resolution) = match choice {
                ["keep"] => (
                    conflict.offers.keep,
                    gtd_core::replication::Resolution::KeepServer,
                ),
                ["rename", expected, title] => {
                    let offer = conflict
                        .offers
                        .replace
                        .filter(|offer| offer.expected == *expected)
                        .ok_or("The title changed or is no longer editable. Refresh conflicts.")?;
                    let resolution = offer.command(random_id()?, title.to_string());
                    (offer.key, resolution)
                }
                _ => return Err("Use keep or rename EXPECTED TITLE".into()),
            };
            checked(db.resolve_conflict(Owner, &key, resolution, now()))?;
        }
        ["command-status", op] => println!(
            "{:?}",
            checked(device.library()?.command_status(Owner, op))?
        ),
        ["status"] => println!("{:?}", checked(device.library()?.replica_status(Owner))?),
        ["list"] => {
            for t in checked(device.library()?.rows(Owner, gtd_core::List::All))? {
                println!("{} {:?} {}", t.id, t.title, t.note_count);
            }
        }
        ["capture", project, task, title] => {
            let offer = CaptureOffer::for_collection(Audience::Owner, Some(project))
                .ok_or("Capture unavailable")?;
            device.submit(offer.command(
                CaptureTask {
                    operation_id: random_id()?,
                    task_id: task.to_string(),
                    title: title.to_string(),
                    next: false,
                },
                None,
            ))?;
        }
        ["rename", task, expected, title] => device.submit(
            Offer {
                task_id: task,
                args: Rename { expected },
            }
            .command(random_id()?, title.to_string()),
        )?,
        ["note", task, body] => device.submit(
            Offer {
                task_id: task,
                args: Append,
            }
            .command(random_id()?, random_id()?, body.to_string(), vec![]),
        )?,
        _ => return Err("Unknown command or missing arguments. Run gtd-sync --help.".into()),
    }
    Ok(())
}
