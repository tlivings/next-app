use gtd_core::{Access::Owner, Library, replication::outbox::Policy};

const POLICY: Policy = Policy {
    timeout_ms: 10,
    retry_ms: 1,
    max_delay_ms: 5,
    max_attempts: 3,
};

pub fn pair(main: &mut Library, replica: &mut Library, whole: bool) {
    if whole {
        let route = main.grant_owner_replica(Owner, "peer").unwrap();
        replica
            .initialize_owner_replica(Owner, route, &[9; 32], POLICY)
            .unwrap();
    } else {
        let route = main
            .grant_replication(Owner, "p", "peer", &["local-owner"])
            .unwrap();
        replica
            .initialize_replica(Owner, route, "Project", &[9; 32], POLICY)
            .unwrap();
    }
    let initial = replica.poll_replication().unwrap().unwrap();
    let reply = main.replication_request("peer", &initial, 2).unwrap();
    replica.receive_replication(&initial, reply).unwrap();
}
