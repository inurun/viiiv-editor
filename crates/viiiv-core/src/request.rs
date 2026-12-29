use crate::error::{Error, Result};
use crate::history::Direction;
use crate::journal::{Outcome, Seen};
use crate::message::{Body, Request};
use crate::model::{ClientId, Edit, Field, Key, Ver};
use crate::script::{Commit, Script, Ticket};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handled {
    Committed(Commit),
    /// Nothing changed now. A copy of an earlier request gets the outcome of the first one.
    Answered(Outcome),
    /// Accepted as `Outcome::Accepted`. No copy of the request gets this answer again.
    RunEffect,
    /// The request came after a lost one, or its outcome has already been received.
    Ignored,
}

impl Script {
    /// `client` identifies one lifetime of a client's request counter and must not be shared or reused.
    pub fn receive(&mut self, client: &ClientId, request: Request) -> Result<Handled> {
        let Request {
            seq,
            settled,
            base,
            body,
        } = request;
        match self.seen(client, seq, settled) {
            Seen::Next => {}
            Seen::Unsettled(outcome) => return Ok(Handled::Answered(outcome)),
            Seen::AfterGap | Seen::Settled => return Ok(Handled::Ignored),
        }
        let ticket = || Ticket {
            client: client.clone(),
            seq,
            settled,
        };
        let commit = match body {
            Body::Edit(edits) => {
                let edited = match self.edit_unless_changed(client, edits, base, Some(ticket())) {
                    Ok(commit) => commit,
                    Err(
                        Error::MissingRow(_)
                        | Error::NotALine(_)
                        | Error::NothingToCommit
                        | Error::Corrupt { .. },
                    ) => None,
                    Err(error) => return Err(error),
                };
                if edited.is_none() {
                    self.settle(ticket(), Outcome::Rejected)?;
                }
                edited
            }
            Body::Undo => self.replay(client, Direction::Undo, Some(ticket()))?,
            Body::Redo => self.replay(client, Direction::Redo, Some(ticket()))?,
            Body::Effect { inputs } => {
                if self.are_unchanged(&inputs, base) {
                    self.settle(ticket(), Outcome::Accepted)?;
                    return Ok(Handled::RunEffect);
                }
                self.settle(ticket(), Outcome::Rejected)?;
                None
            }
        };
        Ok(commit.map_or(Handled::Answered(Outcome::Rejected), Handled::Committed))
    }

    /// Nothing if another author changed one of the edited fields after `base`.
    pub fn edit_since(
        &mut self,
        author: &ClientId,
        edits: Vec<Edit>,
        base: Ver,
    ) -> Result<Option<Commit>> {
        self.edit_unless_changed(author, edits, base, None)
    }

    fn edit_unless_changed(
        &mut self,
        author: &ClientId,
        edits: Vec<Edit>,
        base: Ver,
        ticket: Option<Ticket>,
    ) -> Result<Option<Commit>> {
        if self.has_conflict(author, &edits, base)? {
            return Ok(None);
        }
        self.edit_with(author, edits, ticket).map(Some)
    }

    fn has_conflict(&self, client: &ClientId, edits: &[Edit], base: Ver) -> Result<bool> {
        for edit in edits {
            let is_unchanged = match edit {
                Edit::Insert { .. } | Edit::Duplicate { .. } => true,
                Edit::Delete { id } => self.is_row_unchanged_by_others(*id, base, client),
                Edit::Move { ids, .. } => {
                    let mut is_unchanged = true;
                    for id in ids {
                        let key = (*id, Field::Place);
                        is_unchanged &= self.is_unchanged_by_others(&key, base, client)?;
                    }
                    is_unchanged
                }
                Edit::Field(edit) => self.is_unchanged_by_others(&edit.key(), base, client)?,
            };
            if !is_unchanged {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn are_unchanged(&self, inputs: &[Key], since: Ver) -> bool {
        inputs
            .iter()
            .all(|key| self.has(key) && self.field_ver(key) <= since)
    }
}
