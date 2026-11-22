//! `ost recover`: put the computer back the way it was before us.
//! Walks the records in the state file — locks, ACLs, created paths — and
//! undoes each one with the same stock tools, plus the hosts block, the
//! browser policies, the kid tokens and the dconf lock. The caller stops the
//! service first. It never touches anything without a record or our marker,
//! and keeps a record whose undo failed, so running it again finishes the job.

use crate::state::State;
use crate::system::System;
use crate::{account, acl, browsers, dconf, hosts, kid};
use std::collections::BTreeSet;

/// Undo everything; returns what couldn't be undone.
pub fn all(sys: &dyn System, st: &mut State) -> Vec<String> {
    let mut failed = vec![];
    hosts::apply(sys, &BTreeSet::new());
    browsers::apply(sys, false, &mut st.created);
    acl::reconcile(sys, st, &BTreeSet::new());
    failed.extend(st.acls.iter().map(|(u, p)| format!("ACL for {u} on {p}")));
    for (uid, rec) in std::mem::take(&mut st.locks) {
        if let Err(e) = account::restore(sys, &rec) {
            failed.push(format!("account {}: {e}", rec.name));
            st.locks.insert(uid, rec);
        }
    }
    kid::reconcile(sys, &[]);
    dconf::remove(sys);
    for path in std::mem::take(&mut st.created).into_iter().rev() {
        // A folder someone has since put their own files in stays.
        let _ = sys.remove(&path);
    }
    dconf::update(sys);
    if let Err(e) = st.save(sys) {
        failed.push(e);
    }
    failed
}
