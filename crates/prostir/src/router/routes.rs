//! Which headset gets what: the route table. The control loop builds it whole from
//! its sessions (`sessions::routes`) and hands it to the router only when it changed
//! (`Displays::set_routes`); the router delivers by the table it was given last and
//! never changes it. What each headset has of each stream (announced, frame numbers,
//! waiting for a keyframe) is not here: that is the router's own.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use prostir_proto::state::HeadsetCaps;

use crate::events::SessionId;
use crate::outbox::Outbox;
use crate::screen::ScreenId;

/// Where what the PC makes goes for one session's headset.
#[derive(Clone)]
pub struct Route {
    /// The session's connection: what goes to the headset is queued here.
    pub tx: Arc<Outbox>,
    /// What the headset decodes: no stream larger goes to it.
    pub headset: HeadsetCaps,
    /// On the head: frames, sound and the pointer go to it only then.
    pub worn: bool,
    /// The displays this headset was told about in its session (`Displays`): a stream
    /// starts only once its display is among them, since the start goes in a lane of
    /// its own and must not overtake the list.
    pub published: BTreeSet<ScreenId>,
}

impl PartialEq for Route {
    /// The same outbox (not one alike), headset, wearing and displays.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.tx, &other.tx)
            && self.headset == other.headset
            && self.worn == other.worn
            && self.published == other.published
    }
}

/// The route of every session's headset, by the session's number.
#[derive(Clone, Default)]
pub struct Routes {
    /// Counts the tables the control loop handed over: one more for each (see
    /// [`Routes::after`]), 0 for the empty one a router starts with.
    version: u64,
    sessions: BTreeMap<SessionId, Route>,
}

impl Routes {
    /// A table of these routes, not numbered yet (see [`Routes::after`]).
    pub fn new(sessions: BTreeMap<SessionId, Route>) -> Self {
        Self {
            version: 0,
            sessions,
        }
    }

    /// This table as the next after `before`, numbered after it; none when it routes
    /// everything as `before` does, which then stays.
    pub fn after(self, before: &Routes) -> Option<Routes> {
        if self.sessions == before.sessions {
            return None;
        }
        Some(Routes {
            version: before.version.wrapping_add(1),
            sessions: self.sessions,
        })
    }

    /// Which table this is: the control loop's count (see [`Routes::after`]).
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The route of session `session`, if it has one.
    pub fn get(&self, session: SessionId) -> Option<&Route> {
        self.sessions.get(&session)
    }

    /// Every session's route, in the order of their numbers.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (SessionId, &Route)> {
        self.sessions
            .iter()
            .map(|(session, route)| (*session, route))
    }

    /// Whether it routes everything as `other` does, whatever their numbers.
    pub fn same(&self, other: &Routes) -> bool {
        self.sessions == other.sessions
    }

    /// This table with session `session` routed by `route` too (or instead), for
    /// tests that give a router a headset of their own.
    #[cfg(test)]
    pub fn with(&self, session: SessionId, route: Route) -> Routes {
        let mut sessions = self.sessions.clone();
        sessions.insert(session, route);
        Routes {
            version: self.version.wrapping_add(1),
            sessions,
        }
    }

    /// This table without session `session`, for tests.
    #[cfg(test)]
    pub fn without(&self, session: SessionId) -> Routes {
        let mut sessions = self.sessions.clone();
        sessions.remove(&session);
        Routes {
            version: self.version.wrapping_add(1),
            sessions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(tx: &Arc<Outbox>, worn: bool) -> Route {
        Route {
            tx: Arc::clone(tx),
            headset: HeadsetCaps::default(),
            worn,
            published: BTreeSet::from([ScreenId::saved(1)]),
        }
    }

    /// A table routing everything as the one before is not a new one; one that routes
    /// anything otherwise is, numbered after it. Another outbox is another route,
    /// though it be empty alike.
    #[test]
    fn a_table_is_new_only_when_a_route_changed() {
        let tx = Arc::new(Outbox::default());
        let first = Routes::new(BTreeMap::from([(1, route(&tx, true))]))
            .after(&Routes::default())
            .expect("a route more");
        assert_eq!(first.version(), 1);
        let again = Routes::new(BTreeMap::from([(1, route(&tx, true))]));
        assert!(again.same(&first));
        assert!(again.after(&first).is_none(), "nothing changed");
        let off = Routes::new(BTreeMap::from([(1, route(&tx, false))]));
        assert_eq!(off.after(&first).map(|r| r.version()), Some(2));
        let other = Arc::new(Outbox::default());
        let anew = Routes::new(BTreeMap::from([(1, route(&other, true))]));
        assert!(!anew.same(&first), "another outbox");
        assert!(
            Routes::default().after(&first).is_some(),
            "the last one gone"
        );
    }
}
