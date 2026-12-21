use super::*;
use gtd_core::replication::{Machine, Route, SyncProgress, transfer::Signed};
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::{fs, path::Path};

#[derive(Serialize, Deserialize)]
struct Keys {
    noise: Vec<u8>,
    signing: [u8; 32],
}

#[derive(Serialize, Deserialize)]
struct Offer {
    source: Keys,
    target: Keys,
    freeze: Signed,
}

fn keys(device: &Device, key: &Ed25519KeyPair) -> Result<Keys> {
    Ok(Keys {
        noise: device.state()?.identity.public,
        signing: key.public_key().as_ref().try_into()?,
    })
}

pub(crate) fn signing_key(device: &Device) -> Result<Ed25519KeyPair> {
    let path = device.dir.join("authority.pk8");
    if !path.exists() {
        let bytes = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| "Key generation failed")?;
        device.write("authority.pk8", bytes.as_ref())?;
    }
    Ed25519KeyPair::from_pkcs8(&fs::read(path)?).map_err(|_| "Invalid signing key".into())
}

fn stage(source: &mut Library, route: Route, offer: &Offer, dir: &Path) -> Result<()> {
    let mut replica = Device::create_at(&dir.join("replica.db"))?;
    checked(replica.initialize_owner_replica(Owner, route, &offer.source.signing, worker::POLICY))?;
    let peer = hex(&offer.target.noise);
    let mut pass = checked(replica.start_replication_pass())?;
    let mut read = checked(source.frozen_reader(Owner, &offer.freeze, &peer))?;
    loop {
        match checked(pass.run(&mut replica, 64, &mut read))? {
            SyncProgress::More => continue,
            SyncProgress::Complete(_) => break,
            _ => return Err("Target catch-up failed".into()),
        }
    }
    drop(read);
    checked(source.export_frozen(Owner, &offer.freeze, &dir.join("staged.db")))?;
    Ok(())
}

fn input<T: serde::de::DeserializeOwned>() -> Result<T> {
    Ok(serde_json::from_reader(std::io::stdin().lock())?)
}

pub fn run(device: &Device, args: &[&str]) -> Result<()> {
    let _guard = device.lock("settings")?;
    let key = signing_key(device)?;
    let local = keys(device, &key)?;
    let output = match args {
        ["identity"] => serde_json::to_string(&local)?,
        ["offer", directory] => {
            let target: Keys = input()?;
            let peer = hex(&target.noise);
            let state = device.state()?;
            if target.noise.len() != 32
                || target.noise == local.noise
                || state.remote.is_some()
                || !state.peers().is_empty()
                || state.pending_peer().is_some()
                || state.invitation_json().is_some()
            {
                return Err("Expected an unpaired source and a distinct target".into());
            }
            let mut source = device.library()?;
            let (route, freeze) = if checked(source.can_run_shared_jobs())? {
                checked(source.begin_owner_transfer(Owner, &key, &peer, target.signing))?
            } else {
                (
                    checked(source.owner_route(&peer))?.ok_or("Wrong target")?,
                    checked(source.frozen_transfer(Owner, &key))?,
                )
            };
            let offer = Offer {
                source: local,
                target,
                freeze,
            };
            stage(&mut source, route, &offer, Path::new(directory))?;
            serde_json::to_string(&offer)?
        }
        ["cancel"] => {
            let mut db = device.library()?;
            let frozen = checked(db.frozen_transfer(Owner, &key))?;
            checked(db.cancel_owner_transfer(Owner, &key, &frozen))?;
            return Ok(());
        }
        ["prepare", replica] => {
            let offer: Offer = input()?;
            if offer.target.noise != local.noise {
                return Err("Wrong recipient".into());
            }
            let replica = checked(Library::open_current(replica))?;
            serde_json::to_string(&checked(device.library()?.prepare_target(
                Owner,
                &replica,
                &offer.freeze,
                &key,
            ))?)?
        }
        ["release"] => {
            let ready: Signed = input()?;
            let mut source = device.library()?;
            let proof = match checked(source.release_proof(ready.epoch()))? {
                Some(proof) => proof,
                None => checked(source.release(Owner, &ready, &key))?,
            };
            serde_json::to_string(&proof)?
        }
        ["activate"] => {
            let (offer, proof): (Offer, Signed) = input()?;
            if offer.target.noise != local.noise || !proof.matches_offer(&offer.freeze) {
                return Err("Wrong transfer".into());
            }
            let mut db = device.library()?;
            checked(db.activate(Owner, &proof, &key))?;
            let route = checked(db.grant_owner_replica(Owner, &hex(&offer.source.noise)))?;
            serde_json::to_string(&route)?
        }
        ["follow", address] => {
            let (offer, proof, route): (Offer, Signed, Route) = input()?;
            if offer.source.noise != local.noise
                || route.installation != hex(&local.noise)
                || !proof.matches_offer(&offer.freeze)
            {
                return Err("Wrong source".into());
            }
            let mut db = device.library()?;
            if checked(db.replica_status(Owner))?.is_none() {
                checked(db.resume_as_owner_replica(Owner, &proof, route.clone(), worker::POLICY))?;
            }
            if checked(db.replication_state())?.route() != &route {
                return Err("Route mismatch".into());
            }
            let mut state = device.state()?;
            state.listen = None;
            state.remote = Some(Remote {
                address: address.parse()?,
                public: offer.target.noise,
                project: route.scope,
                library: route.library,
            });
            device.save(&state)?;
            return Ok(());
        }
        _ => return Err("Invalid handoff operation".into()),
    };
    println!("{output}");
    Ok(())
}
