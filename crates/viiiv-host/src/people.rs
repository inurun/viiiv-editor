use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use viiiv_core::{ClientId, RowId};

use crate::seat::Seat;

/// What somebody may do with what is shared with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// Also manages the plugins, the app and the account.
    Owner,
    /// Works on scripts and nothing else.
    Guest,
}

/// Somebody who has a script open, as the others see them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Person {
    /// Tells people of one script apart. It says nothing about the device.
    id: u64,
    name: String,
    role: Role,
    row: Option<RowId>,
}

pub enum Change<'a> {
    /// The rows or the panels may differ. `by` names the client that did it.
    Content {
        by: Option<&'a ClientId>,
    },
    People,
}

type Listener = Box<dyn Fn(&Change) + Send>;

struct Occupant {
    who: String,
    connection: u64,
    person: Person,
    changed: Listener,
}

/// The people who have one script open.
#[derive(Default)]
pub(crate) struct People(Mutex<BTreeMap<u64, Occupant>>);

impl People {
    pub(crate) fn tell(&self, change: &Change) {
        let occupants = self.occupants();
        occupants.values().for_each(|other| (other.changed)(change));
    }

    fn update(&self, id: u64, update: impl FnOnce(&mut Person)) {
        let mut occupants = self.occupants();
        let Some(Occupant { person, .. }) = occupants.get_mut(&id) else {
            return;
        };
        let before = person.clone();
        update(person);
        let is_same = *person == before;
        drop(occupants);
        if !is_same {
            self.tell(&Change::People);
        }
    }

    fn occupants(&self) -> MutexGuard<'_, BTreeMap<u64, Occupant>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Somebody at a script. The others no longer see them once this is dropped.
pub struct Place {
    seat: Seat,
    id: u64,
}

impl Place {
    /// `who` has one place at a script at most, so a new connection replaces the one before.
    /// An older one may come later, and then nobody sees its place.
    /// `changed` must not wait for the desk or for people.
    pub(crate) fn take(
        seat: Seat,
        id: u64,
        who: &str,
        connection: u64,
        name: &str,
        role: Role,
        changed: impl Fn(&Change) + Send + 'static,
    ) -> Self {
        let person = Person {
            id,
            name: name.to_owned(),
            role,
            row: None,
        };
        let occupant = Occupant {
            who: who.to_owned(),
            connection,
            person,
            changed: Box::new(changed),
        };
        let mut occupants = seat.people().occupants();
        let is_newer = |other: &Occupant| other.who == who && other.connection > connection;
        if !occupants.values().any(is_newer) {
            occupants.retain(|_, other| other.who != who);
            occupants.insert(id, occupant);
        }
        drop(occupants);
        seat.people().tell(&Change::People);
        Self { seat, id }
    }

    pub fn seat(&self) -> &Seat {
        &self.seat
    }

    pub fn select(&self, row: Option<RowId>) {
        self.seat
            .people()
            .update(self.id, |person| person.row = row);
    }

    pub fn set_role(&self, role: Role) {
        self.seat
            .people()
            .update(self.id, |person| person.role = role);
    }

    /// Everybody else at the script.
    pub fn others(&self) -> Vec<Person> {
        let occupants = self.seat.people().occupants();
        let others = occupants.iter().filter(|(id, _)| **id != self.id);
        others.map(|(_, other)| other.person.clone()).collect()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let people = self.seat.people();
        let was_there = people.occupants().remove(&self.id).is_some();
        if was_there {
            people.tell(&Change::People);
        }
    }
}
