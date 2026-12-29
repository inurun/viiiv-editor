use std::collections::{BTreeSet, HashMap};

use crate::error::Result;
use crate::journal::Outcome;
use crate::message::{ClientMessage, HostMessage, Request};
use crate::model::{ClientId, ExtValue, Key, Namespace, Op, RowId, Ver};
use crate::request::Handled;
use crate::script::{Commit, Script};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connection {
    client: ClientId,
    number: u64,
}

struct Session {
    number: u64,
    view: BTreeSet<Namespace>,
    sent: Ver,
}

pub struct AutoWrite {
    pub id: RowId,
    pub ns: Namespace,
    pub value: ExtValue,
    pub inputs: Vec<Key>,
    pub inputs_ver: Ver,
}

#[derive(Default)]
pub struct Received {
    pub messages: Vec<(ClientId, HostMessage)>,
    pub run_effect: bool,
}

pub struct Host {
    script: Script,
    sessions: HashMap<ClientId, Session>,
    connections: u64,
}

impl Host {
    pub fn new(script: Script) -> Self {
        Self {
            script,
            sessions: HashMap::new(),
            connections: 0,
        }
    }

    pub fn script(&self) -> &Script {
        &self.script
    }

    pub fn load(&mut self, ns: &Namespace) -> Result<()> {
        self.script.load(ns)
    }

    pub fn unload(&mut self, ns: &Namespace) {
        self.script.unload(ns);
    }

    pub fn begin_write_back(&mut self) -> bool {
        self.script.begin_write_back()
    }

    pub fn begin_compaction(&mut self, ns: &Namespace) -> Result<bool> {
        self.script.begin_compaction(ns)
    }

    pub fn step(&mut self) -> Result<bool> {
        self.script.step()
    }

    /// `client` identifies one lifetime of a client's request counter and must not be shared or reused.
    pub fn connect(&mut self, client: ClientId, view: BTreeSet<Namespace>) -> Connection {
        self.connections += 1;
        let number = self.connections;
        self.sessions.insert(
            client.clone(),
            Session {
                number,
                view,
                sent: 0,
            },
        );
        Connection { client, number }
    }

    pub fn disconnect(&mut self, connection: &Connection) {
        if self.is_live(connection) {
            self.sessions.remove(&connection.client);
        }
    }

    pub fn heartbeat(&mut self, connection: &Connection) -> Option<HostMessage> {
        let session = self
            .sessions
            .get_mut(&connection.client)
            .filter(|s| s.number == connection.number)?;
        let ver = self.script.ver();
        Some(HostMessage::Heartbeat {
            previous: std::mem::replace(&mut session.sent, ver),
            ver,
        })
    }

    pub fn receive(&mut self, connection: &Connection, message: ClientMessage) -> Result<Received> {
        match message {
            ClientMessage::Fetch if self.is_live(connection) => Ok(Received {
                messages: self.snapshot(&connection.client)?,
                run_effect: false,
            }),
            ClientMessage::Fetch => Ok(Received::default()),
            ClientMessage::Request(request) => self.handle(connection, request),
        }
    }

    pub fn write_auto(&mut self, writes: Vec<AutoWrite>) -> Result<Vec<(ClientId, HostMessage)>> {
        let mut accepted = Vec::new();
        for AutoWrite {
            id,
            ns,
            value,
            inputs,
            inputs_ver,
        } in writes
        {
            if self.script.are_unchanged(&inputs, inputs_ver)
                && self.script.rows().can_hold_ext(id)
                && self.script.can_write_auto(id, &ns)?
            {
                accepted.push((id, ns, value));
            }
        }
        if accepted.is_empty() {
            return Ok(Vec::new());
        }
        let commit = self.script.write_auto(accepted)?;
        Ok(self.distribute(&commit, None))
    }

    fn handle(&mut self, connection: &Connection, request: Request) -> Result<Received> {
        let client = &connection.client;
        let seq = request.seq;
        Ok(match self.script.receive(client, request)? {
            Handled::Committed(commit) => {
                let author = self.is_live(connection).then_some((client, seq));
                Received {
                    messages: self.distribute(&commit, author),
                    run_effect: false,
                }
            }
            Handled::Answered(outcome) => self.reply(connection, seq, outcome),
            Handled::RunEffect => Received {
                run_effect: true,
                ..self.reply(connection, seq, Outcome::Accepted)
            },
            Handled::Ignored => Received::default(),
        })
    }

    fn is_live(&self, connection: &Connection) -> bool {
        self.sessions
            .get(&connection.client)
            .is_some_and(|session| session.number == connection.number)
    }

    fn reply(&self, connection: &Connection, seq: u64, outcome: Outcome) -> Received {
        let reply = || {
            (
                connection.client.clone(),
                HostMessage::Reply { seq, outcome },
            )
        };
        Received {
            messages: self.is_live(connection).then(reply).into_iter().collect(),
            run_effect: false,
        }
    }

    fn snapshot(&mut self, client: &ClientId) -> Result<Vec<(ClientId, HostMessage)>> {
        let Some(session) = self.sessions.get_mut(client) else {
            return Ok(Vec::new());
        };
        let ver = self.script.ver();
        let rows = self.script.rows().iter().cloned().collect();
        let mut messages = vec![(client.clone(), HostMessage::Snapshot { ver, rows })];
        for ns in &session.view {
            let cells = self.script.all_ext(ns)?.into_iter().collect();
            messages.push((
                client.clone(),
                HostMessage::LaterSnapshot {
                    ver,
                    ns: ns.clone(),
                    cells,
                },
            ));
        }
        session.sent = ver;
        Ok(messages)
    }

    fn distribute(
        &mut self,
        commit: &Commit,
        author: Option<(&ClientId, u64)>,
    ) -> Vec<(ClientId, HostMessage)> {
        let Commit { ver, first_id, .. } = *commit;
        let mut messages = Vec::with_capacity(self.sessions.len());
        for (client, session) in &mut self.sessions {
            let Ok(ops) = visible_ops(&self.script, commit, &session.view) else {
                // The client fetches everything again once it sees the gap.
                session.sent = ver;
                continue;
            };
            let previous = session.sent;
            let message = match author {
                Some((author, seq)) if author == client => HostMessage::Committed {
                    previous,
                    ver,
                    first_id,
                    seq,
                    ops,
                },
                _ if ops.is_empty() => continue,
                _ => HostMessage::Diff { previous, ver, ops },
            };
            session.sent = ver;
            messages.push((client.clone(), message));
        }
        messages
    }
}

fn visible_ops(script: &Script, commit: &Commit, view: &BTreeSet<Namespace>) -> Result<Vec<Op>> {
    let mut ops = Vec::with_capacity(commit.ops.len());
    for op in &commit.ops {
        if op.namespace().is_none_or(|ns| view.contains(ns)) {
            ops.push(op.clone());
        }
        // A row brought back by undo or redo still has the ext that clients dropped with it.
        if let Op::Insert { row, .. } = op
            && row.id < commit.first_id
        {
            for ns in view {
                if let Some(ext) = script.ext(row.id, ns)? {
                    ops.push(Op::SetExt {
                        id: row.id,
                        ns: ns.clone(),
                        auto: ext.auto,
                        value: ext.value,
                    });
                }
            }
        }
    }
    Ok(ops)
}
