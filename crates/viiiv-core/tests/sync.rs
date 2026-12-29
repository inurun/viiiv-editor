mod common;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::path::Path;

use common::*;
use viiiv_core::{
    AutoWrite, Body, ClientId, ClientMessage, Connection, Durability, Edit, Ext, Field, FieldEdit,
    Host, HostMessage, Key, Namespace, Op, Outcome, Replica, Request, RowId, Rows, Script, Slot,
    Time, Ver,
};

const PC: usize = 0;
const MOBILE: usize = 1;
const FIRST: RowId = RowId(1);
const TEXT: Key = (FIRST, Field::Text);
const TIME: Key = (FIRST, Field::Time);

fn expression() -> Key {
    (FIRST, Field::Ext(ns("expression")))
}

struct Peer {
    id: ClientId,
    replica: Replica,
    connection: Option<Connection>,
    up: VecDeque<ClientMessage>,
    late: VecDeque<(Connection, ClientMessage)>,
    down: VecDeque<HostMessage>,
    later: VecDeque<HostMessage>,
    is_lossy: bool,
    heard: Option<Ver>,
    typed: HashMap<Key, FieldEdit>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Content {
    rows: Vec<(RowId, String)>,
    times: Vec<(RowId, Time)>,
    ext: BTreeMap<Key, Ext>,
}

impl Content {
    fn of(script: &Script) -> Self {
        let names: Vec<_> = script.namespaces().cloned().collect();
        let cells = |ns: Namespace| {
            let cells = script.all_ext(&ns).unwrap();
            cells
                .into_iter()
                .map(move |(id, ext)| ((id, Field::Ext(ns.clone())), ext))
        };
        Self {
            rows: texts(script.rows()),
            times: times(script.rows()),
            ext: names.into_iter().flat_map(cells).collect(),
        }
    }

    fn has_row(&self, id: RowId) -> bool {
        self.rows.iter().any(|row| row.0 == id)
    }

    fn has(&self, key: &Key) -> bool {
        let is_setting = key.0 == RowId::SCRIPT && matches!(key.1, Field::Ext(_));
        is_setting || self.has_row(key.0)
    }

    fn value(&self, key: &Key) -> Option<String> {
        match &key.1 {
            Field::Row => self.has_row(key.0).then(String::new),
            Field::Place => self.has_row(key.0).then(|| {
                let index = self.rows.iter().position(|row| row.0 == key.0);
                format!("{:?}", index.and_then(|index| index.checked_sub(1)))
            }),
            Field::Text => self
                .rows
                .iter()
                .find(|row| row.0 == key.0)
                .map(|row| row.1.clone()),
            Field::Time => self
                .times
                .iter()
                .find(|row| row.0 == key.0)
                .map(|row| format!("{:?}", row.1)),
            Field::Ext(_) => self.ext.get(key).map(|ext| ext.value.as_json().to_owned()),
        }
    }
}

fn texts(rows: &Rows) -> Vec<(RowId, String)> {
    rows.iter()
        .map(|row| (row.id, row.text.to_string()))
        .collect()
}

fn times(rows: &Rows) -> Vec<(RowId, Time)> {
    rows.iter().map(|row| (row.id, row.time)).collect()
}

struct Change {
    key: Key,
    ver: Ver,
    by: Option<ClientId>,
}

struct Job {
    id: RowId,
    text: String,
    ver: Ver,
    value: u64,
}

struct World {
    dir: TempDir,
    host: Option<Host>,
    peers: [Peer; 2],
    jobs: Vec<Job>,
    history: Vec<Content>,
    changes: Vec<Change>,
    applied: HashMap<(ClientId, u64), u32>,
    handled: BTreeSet<(ClientId, u64)>,
    restart_ver: Ver,
    next_value: u64,
}

impl World {
    fn new(mobile_sees_ext: bool) -> Self {
        let dir = TempDir::new();
        let mut script = Script::create(dir.path(), Durability::ProcessCrash).unwrap();
        script
            .edit(&client("setup"), vec![insert(None, "0")])
            .unwrap();
        script.flush().unwrap();
        drop(script);
        let peer = |name: &str, sees_ext: bool| Peer {
            id: client(name),
            replica: Replica::new(if sees_ext {
                [ns("expression")].into()
            } else {
                BTreeSet::new()
            }),
            connection: None,
            up: VecDeque::new(),
            late: VecDeque::new(),
            down: VecDeque::new(),
            later: VecDeque::new(),
            is_lossy: false,
            heard: None,
            typed: HashMap::new(),
        };
        let host = Host::new(Script::open(dir.path(), Durability::ProcessCrash).unwrap());
        let initial = Content::of(host.script());
        let mut world = Self {
            dir,
            host: Some(host),
            peers: [peer("pc", true), peer("mobile", mobile_sees_ext)],
            jobs: Vec::new(),
            history: vec![Content::default(), initial],
            changes: Vec::new(),
            applied: HashMap::new(),
            handled: BTreeSet::new(),
            restart_ver: 1,
            next_value: 1,
        };
        for c in [PC, MOBILE] {
            world.reconnect(c);
            world.settle(c);
            world.peers[c].is_lossy = false;
        }
        world
    }

    fn start() -> Self {
        Self::new(false)
    }

    fn host(&mut self) -> &mut Host {
        self.host.as_mut().unwrap()
    }

    fn take_value(&mut self) -> u64 {
        self.next_value += 1;
        self.next_value - 1
    }

    fn now(&self) -> &Content {
        self.history.last().unwrap()
    }

    fn deliver(&mut self, messages: Vec<(ClientId, HostMessage)>) {
        for (id, message) in messages {
            let peer = self.peers.iter_mut().find(|peer| peer.id == id).unwrap();
            assert!(peer.connection.is_some());
            match message {
                HostMessage::LaterSnapshot { .. } => peer.later.push_back(message),
                _ => peer.down.push_back(message),
            }
        }
    }

    fn log_commit(&mut self, by: Option<&ClientId>) -> bool {
        let script = self.host.as_ref().unwrap().script();
        let ver = script.ver();
        if ver as usize == self.history.len() - 1 {
            return false;
        }
        assert_eq!(ver as usize, self.history.len());
        let new = Content::of(script);
        for op in self.last_ops() {
            let is_auto = matches!(op, Op::SetExt { auto: true, .. });
            let by = by.filter(|_| !is_auto).cloned();
            self.changes.push(Change {
                key: op.key(),
                ver,
                by,
            });
        }
        self.history.push(new);
        true
    }

    fn last_ops(&self) -> Vec<Op> {
        #[derive(serde::Deserialize)]
        struct Line {
            commit: Commit,
        }
        #[derive(serde::Deserialize)]
        struct Commit {
            ops: Vec<Op>,
        }
        let journal = std::fs::read_to_string(self.dir.path().join("journal.jsonl")).unwrap();
        let line: Line = serde_json::from_str(journal.lines().last().unwrap()).unwrap();
        line.commit.ops
    }

    fn is_changed_by_others(
        &self,
        id: &ClientId,
        since: Ver,
        touches: impl Fn(&Key) -> bool,
    ) -> bool {
        let is_foreign = |by: &Option<ClientId>| by.as_ref().is_some_and(|by| by != id);
        self.changes
            .iter()
            .any(|change| change.ver > since && is_foreign(&change.by) && touches(&change.key))
    }

    fn handle(&mut self, id: ClientId, connection: &Connection, message: ClientMessage) {
        let request = match &message {
            ClientMessage::Request(request) => Some(request.clone()),
            ClientMessage::Fetch => None,
        };
        let received = self.host().receive(connection, message).unwrap();
        self.deliver(received.messages);
        let is_applied = self.log_commit(Some(&id)) || received.run_effect;
        let Some(request) = request else { return };
        if request.seq > 1 && !self.handled.contains(&(id.clone(), request.seq - 1)) {
            assert!(!is_applied, "applied before an earlier request");
            return;
        }
        let is_first = self.handled.insert((id.clone(), request.seq));
        if is_applied {
            let count = self.applied.entry((id.clone(), request.seq)).or_default();
            *count += 1;
            assert_eq!(*count, 1, "request applied twice");
            self.audit_accepted(&id, &request);
        } else if is_first {
            self.audit_rejected(&id, &request);
        }
    }

    fn audit_accepted(&self, id: &ClientId, Request { base, body, .. }: &Request) {
        let Body::Edit(edits) = body else { return };
        let before = &self.history[self.history.len() - 2];
        let is_auto = |key: &Key| {
            matches!(key.1, Field::Ext(_)) && before.ext.get(key).is_some_and(|ext| ext.auto)
        };
        for edit in edits {
            match edit {
                Edit::Field(edit) => assert!(
                    is_auto(&edit.key())
                        || !self.is_changed_by_others(id, *base, |key| *key == edit.key()),
                    "overwrote an unseen edit"
                ),
                Edit::Delete { id: row } => {
                    assert!(
                        !self.is_changed_by_others(id, *base, |key| key.0 == *row),
                        "deleted an unseen edit"
                    );
                }
                Edit::Move { ids, .. } => {
                    for row in ids {
                        assert!(
                            !self.is_changed_by_others(id, *base, |key| *key
                                == (*row, Field::Place)),
                            "overwrote an unseen move"
                        );
                    }
                }
                Edit::Insert { .. } | Edit::Duplicate { .. } => {}
            }
        }
    }

    fn audit_rejected(&self, id: &ClientId, Request { base, body, .. }: &Request) {
        if *base < self.restart_ver {
            return;
        }
        let is_conflict = match body {
            Body::Edit(edits) => match &edits[..] {
                [Edit::Field(edit)] => {
                    !self.now().has(&edit.key())
                        || self.is_changed_by_others(id, *base, |key| *key == edit.key())
                }
                _ => true,
            },
            Body::Effect { inputs } => inputs.iter().any(|input| {
                let is_changed = self
                    .changes
                    .iter()
                    .any(|change| change.ver > *base && change.key == *input);
                !self.now().has(input) || is_changed
            }),
            Body::Undo | Body::Redo => true,
        };
        assert!(is_conflict, "rejected without a conflict");
    }

    fn host_receive(&mut self, c: usize) {
        let peer = &mut self.peers[c];
        let message = peer.up.pop_front().unwrap();
        let (id, connection) = (peer.id.clone(), peer.connection.clone().unwrap());
        self.handle(id, &connection, message);
    }

    fn host_receive_late(&mut self, c: usize) {
        let peer = &mut self.peers[c];
        let (connection, message) = peer.late.pop_front().unwrap();
        let id = peer.id.clone();
        self.handle(id, &connection, message);
    }

    fn receive(&mut self, c: usize, message: HostMessage) {
        let peer = &mut self.peers[c];
        let was_live = peer.replica.is_live();
        if let HostMessage::Heartbeat { ver, .. } = message
            && peer.replica.pending().next().is_none()
        {
            peer.heard = Some(ver);
        }
        if let HostMessage::Snapshot { .. } = message {
            peer.is_lossy = false;
        }
        let answers = peer.replica.receive(message);
        if was_live && !peer.replica.is_live() {
            assert!(peer.is_lossy, "fetched without a loss");
            peer.heard = None;
        }
        peer.up.extend(answers);
    }

    fn client_receive(&mut self, c: usize) {
        let message = self.peers[c].down.pop_front().unwrap();
        self.receive(c, message);
    }

    fn can_receive_later(&self, c: usize) -> bool {
        let is_snapshot = |message: &HostMessage| matches!(message, HostMessage::Snapshot { .. });
        !self.peers[c].later.is_empty() && !self.peers[c].down.iter().any(is_snapshot)
    }

    fn client_receive_later(&mut self, c: usize) {
        assert!(self.can_receive_later(c));
        let message = self.peers[c].later.pop_front().unwrap();
        self.receive(c, message);
    }

    fn heartbeat(&mut self, c: usize) {
        let connection = self.peers[c].connection.clone().unwrap();
        let message = self.host().heartbeat(&connection).unwrap();
        self.peers[c].down.push_back(message);
    }

    fn drop_up(&mut self, c: usize) {
        self.peers[c].up.pop_front().unwrap();
        self.lose(c);
    }

    fn drop_down(&mut self, c: usize) {
        self.peers[c].down.pop_front().unwrap();
        self.lose(c);
    }

    fn lose(&mut self, c: usize) {
        self.peers[c].is_lossy = true;
        self.peers[c].heard = None;
    }

    fn disconnect(&mut self, c: usize, arrives_late: bool) {
        self.lose(c);
        let peer = &mut self.peers[c];
        let connection = peer.connection.take().unwrap();
        peer.replica.disconnect();
        peer.down.clear();
        peer.later.clear();
        let in_flight = std::mem::take(&mut peer.up);
        if arrives_late {
            peer.late.extend(
                in_flight
                    .into_iter()
                    .map(|message| (connection.clone(), message)),
            );
        }
        self.host().disconnect(&connection);
    }

    fn reconnect(&mut self, c: usize) {
        let id = self.peers[c].id.clone();
        let view = self.peers[c].replica.view().clone();
        let connection = self.host().connect(id, view);
        self.peers[c].connection = Some(connection);
        let messages = self.peers[c].replica.connect();
        self.peers[c].up.extend(messages);
    }

    fn restart(&mut self) {
        for c in [PC, MOBILE] {
            if self.peers[c].connection.is_some() {
                self.disconnect(c, false);
            }
            self.peers[c].late.clear();
        }
        self.jobs.clear();
        self.host = None;
        let script = Script::open(self.dir.path(), Durability::ProcessCrash).unwrap();
        self.restart_ver = script.ver();
        assert_eq!(Content::of(&script), *self.now());
        self.host = Some(Host::new(script));
    }

    fn refetch(&mut self, c: usize) {
        self.reconnect(c);
        self.host_receive(c);
        self.client_receive(c);
    }

    fn settle(&mut self, c: usize) {
        for _ in 0..10 {
            while !self.peers[c].up.is_empty() {
                self.host_receive(c);
            }
            while !self.peers[c].down.is_empty() {
                self.client_receive(c);
            }
            while !self.peers[c].later.is_empty() {
                self.client_receive_later(c);
            }
            if self.is_quiet(c) {
                return;
            }
            self.heartbeat(c);
        }
        panic!("client never became quiet");
    }

    fn is_quiet(&self, c: usize) -> bool {
        let peer = &self.peers[c];
        let is_empty = peer.up.is_empty()
            && peer.late.is_empty()
            && peer.down.is_empty()
            && peer.later.is_empty();
        peer.connection.is_some() && is_empty && peer.heard == Some(self.history.len() as Ver - 1)
    }

    fn type_in(&mut self, c: usize, edit: FieldEdit) -> bool {
        let peer = &mut self.peers[c];
        let key = edit.key();
        let is_continued = matches!(peer.replica.slot(&key), Some(Slot::Editing { .. }));
        if !peer.replica.type_in(edit.clone()) {
            return false;
        }
        let Some(Slot::Editing { base, .. }) = peer.replica.slot(&key) else {
            panic!("typing left no slot")
        };
        if !is_continued {
            assert_eq!(
                shown(&peer.replica, &key),
                self.history[*base as usize].value(&key),
                "base is not what was shown"
            );
        }
        peer.typed.insert(key, edit);
        true
    }

    fn type_text(&mut self, c: usize) -> String {
        let text = self.take_value().to_string();
        assert!(self.type_in(c, set_text(FIRST, &text)));
        text
    }

    fn type_expression(&mut self, c: usize) -> String {
        let value = light(self.take_value());
        assert!(self.type_in(c, set_ext(FIRST, "expression", value.clone())));
        value.as_json().to_owned()
    }

    fn send(&mut self, c: usize, key: &Key) -> bool {
        let message = self.peers[c].replica.send(key);
        let is_sent = message.is_some();
        self.peers[c].up.extend(message);
        self.peers[c].heard = self.peers[c].heard.filter(|_| !is_sent);
        is_sent
    }

    fn request(&mut self, c: usize, body: Body) -> bool {
        let message = self.peers[c].replica.request(body);
        let is_sent = message.is_some();
        self.peers[c].up.extend(message);
        self.peers[c].heard = self.peers[c].heard.filter(|_| !is_sent);
        is_sent
    }

    fn edit_text(&mut self, c: usize) -> String {
        let text = self.type_text(c);
        assert!(self.send(c, &TEXT));
        self.host_receive(c);
        text
    }

    fn start_job(&mut self, id: RowId) {
        let text = self.now().value(&(id, Field::Text)).unwrap();
        let ver = self.host().script().ver();
        let value = self.take_value();
        self.jobs.push(Job {
            id,
            text,
            ver,
            value,
        });
    }

    fn finish_job(&mut self, index: usize) -> bool {
        let Job {
            id,
            text,
            ver,
            value,
        } = self.jobs.swap_remove(index);
        let ns = ns("expression");
        let write = AutoWrite {
            id,
            ns: ns.clone(),
            value: light(value),
            inputs: vec![(id, Field::Text)],
            inputs_ver: ver,
        };
        let old = self.now().ext.get(&(id, Field::Ext(ns))).cloned();
        let messages = self.host().write_auto(vec![write]).unwrap();
        self.deliver(messages);
        let is_written = self.log_commit(None);
        if is_written {
            assert!(
                old.is_none_or(|old| old.auto),
                "auto overwrote a human value"
            );
            assert_eq!(
                self.now().value(&(id, Field::Text)),
                Some(text),
                "wrote a stale result"
            );
        }
        is_written
    }

    fn auto_write(&mut self) -> String {
        self.start_job(FIRST);
        assert!(self.finish_job(0));
        self.host_value(&expression()).unwrap()
    }

    fn host_value(&self, key: &Key) -> Option<String> {
        self.now().value(key)
    }

    fn confirmed(&self, c: usize, key: &Key) -> Option<String> {
        shown(&self.peers[c].replica, key)
    }

    fn slot(&self, c: usize, key: &Key) -> Option<&Slot> {
        self.peers[c].replica.slot(key)
    }

    fn check(&self) {
        for (c, peer) in self.peers.iter().enumerate() {
            let replica = &peer.replica;
            for (key, typed) in &peer.typed {
                match replica.slot(key) {
                    Some(Slot::Editing { edit, .. } | Slot::Rejected(edit)) => {
                        assert_eq!(edit, typed)
                    }
                    None => assert!(self.was_committed(typed), "input vanished"),
                }
            }
            if peer.connection.is_some() && replica.is_live() {
                self.check_replica(replica, &self.history[replica.ver() as usize]);
            }
            if self.is_quiet(c) {
                assert!(replica.is_live() && replica.pending().next().is_none());
                self.check_replica(replica, self.now());
            }
        }
    }

    fn check_replica(&self, replica: &Replica, content: &Content) {
        assert_eq!(texts(replica.rows()), content.rows);
        assert_eq!(times(replica.rows()), content.times);
        let rows = content.rows.iter().map(|row| row.0);
        for id in rows.chain([RowId::SCRIPT]) {
            let key = (id, Field::Ext(ns("expression")));
            if replica.is_fresh(&key) {
                let Field::Ext(ns) = &key.1 else {
                    unreachable!()
                };
                assert_eq!(replica.ext(id, ns), content.ext.get(&key));
            }
        }
    }

    fn was_committed(&self, edit: &FieldEdit) -> bool {
        let value = match edit {
            FieldEdit::SetText { text, .. } => Some(text.to_string()),
            FieldEdit::SetTime { time, .. } => Some(format!("{time:?}")),
            FieldEdit::SetExt { value, .. } => Some(value.as_json().to_owned()),
            FieldEdit::UnsetExt { .. } => None,
        };
        self.history
            .iter()
            .any(|content| content.value(&edit.key()) == value)
    }
}

fn shown(replica: &Replica, key: &Key) -> Option<String> {
    match &key.1 {
        Field::Row => replica.rows().contains(key.0).then(String::new),
        Field::Place => replica
            .rows()
            .contains(key.0)
            .then(|| format!("{:?}", replica.rows().previous(key.0))),
        Field::Text => replica.rows().get(key.0).map(|row| row.text.to_string()),
        Field::Time => replica
            .rows()
            .get(key.0)
            .map(|row| format!("{:?}", row.time)),
        Field::Ext(ns) => replica
            .ext(key.0, ns)
            .map(|ext| ext.value.as_json().to_owned()),
    }
}

#[test]
fn edit_hiding_newer_change_is_rejected_visibly() {
    let mut w = World::start();
    let mine = w.type_text(PC);
    let theirs = w.edit_text(MOBILE);
    w.client_receive(PC);
    w.send(PC, &TEXT);
    w.host_receive(PC);
    w.client_receive(PC);
    assert_eq!(
        w.slot(PC, &TEXT),
        Some(&Slot::Rejected(set_text(FIRST, &mine)))
    );
    assert_eq!(w.confirmed(PC, &TEXT), Some(theirs));
    w.check();
}

#[test]
fn time_and_text_of_a_line_do_not_conflict() {
    let mut w = World::start();
    assert!(w.type_in(PC, set_time(FIRST, time(1000))));
    let text = w.edit_text(MOBILE);
    w.send(PC, &TIME);
    w.settle(PC);
    w.settle(MOBILE);
    for c in [PC, MOBILE] {
        assert_eq!(w.confirmed(c, &TEXT), Some(text.clone()));
        assert_eq!(w.confirmed(c, &TIME), Some(format!("{:?}", time(1000))));
    }
    w.check();
}

#[test]
fn settings_of_the_script_conflict_like_any_other_field() {
    let mut w = World::new(true);
    let key = (RowId::SCRIPT, Field::Ext(ns("expression")));
    let set = |value| set_ext(RowId::SCRIPT, "expression", light(value));
    assert!(w.type_in(PC, set(1)));
    assert!(w.type_in(MOBILE, set(2)));
    for c in [MOBILE, PC] {
        w.send(c, &key);
        w.host_receive(c);
        w.settle(c);
    }
    assert_eq!(w.slot(PC, &key), Some(&Slot::Rejected(set(1))));
    assert_eq!(w.confirmed(PC, &key), Some("2".into()));
    w.check();
}

#[test]
fn continued_typing_survives_commit() {
    let mut w = World::start();
    w.type_text(PC);
    assert!(w.send(PC, &TEXT));
    let continued = w.type_text(PC);
    assert!(!w.send(PC, &TEXT));
    w.host_receive(PC);
    w.client_receive(PC);
    w.check();
    assert!(w.send(PC, &TEXT));
    w.host_receive(PC);
    w.client_receive(PC);
    assert_eq!(w.slot(PC, &TEXT), None);
    assert_eq!(w.host_value(&TEXT), Some(continued));
    w.check();
}

#[test]
fn continued_typing_survives_rejection() {
    let mut w = World::start();
    w.edit_text(MOBILE);
    w.type_text(PC);
    w.send(PC, &TEXT);
    let continued = w.type_text(PC);
    w.host_receive(PC);
    w.client_receive(PC);
    w.client_receive(PC);
    assert_eq!(
        w.slot(PC, &TEXT),
        Some(&Slot::Rejected(set_text(FIRST, &continued)))
    );
    w.check();
}

#[test]
fn commit_after_lost_diff_stays_confirmed() {
    let mut w = World::start();
    w.auto_write();
    w.edit_text(PC);
    w.drop_down(PC);
    w.client_receive(PC);
    assert_eq!(w.confirmed(PC, &TEXT), w.host_value(&TEXT));
    let next = w.type_text(PC);
    w.send(PC, &TEXT);
    w.host_receive(PC);
    w.host_receive(PC);
    assert_eq!(w.host_value(&TEXT), Some(next));
    w.settle(PC);
    w.check();
}

#[test]
fn human_wins_over_auto() {
    let mut w = World::start();
    let mine = w.type_expression(PC);
    w.auto_write();
    w.send(PC, &expression());
    w.host_receive(PC);
    assert_eq!(w.host_value(&expression()), Some(mine));
}

#[test]
fn auto_does_not_overwrite_human() {
    let mut w = World::start();
    w.start_job(FIRST);
    let mine = w.type_expression(PC);
    w.send(PC, &expression());
    w.host_receive(PC);
    assert!(!w.finish_job(0));
    w.restart();
    w.start_job(FIRST);
    assert!(!w.finish_job(0));
    assert_eq!(w.host_value(&expression()), Some(mine));
}

#[test]
fn auto_discards_result_of_changed_input() {
    let mut w = World::start();
    w.start_job(FIRST);
    w.edit_text(PC);
    assert!(!w.finish_job(0));
}

#[test]
fn undo_is_not_blocked_by_auto() {
    let mut w = World::start();
    assert!(w.request(PC, Body::Edit(vec![insert(Some(FIRST), "new")])));
    w.settle(PC);
    w.start_job(RowId(2));
    assert!(w.finish_job(0));
    w.settle(PC);
    assert!(w.request(PC, Body::Undo));
    w.settle(PC);
    assert!(!w.now().has_row(RowId(2)));
    assert!(w.request(PC, Body::Redo));
    w.settle(PC);
    assert!(
        w.now()
            .ext
            .contains_key(&(RowId(2), Field::Ext(ns("expression"))))
    );
    w.check();
}

#[test]
fn effect_runs_once_across_restart() {
    let mut w = World::start();
    w.edit_text(MOBILE);
    w.client_receive(PC);
    assert!(w.request(PC, Body::Effect { inputs: vec![TEXT] }));
    w.host_receive(PC);
    w.host().begin_write_back();
    while w.host().step().unwrap() {}
    w.restart();
    w.refetch(PC);
    w.host_receive(PC);
    w.client_receive_later(PC);
    w.client_receive(PC);
    assert_eq!(w.peers[PC].replica.pending().count(), 0);
    assert_eq!(w.applied.values().sum::<u32>(), 2);
    assert!(w.peers[PC].replica.rejected().is_empty());
    w.check();
}

#[test]
fn edit_based_on_version_before_restart_is_rejected() {
    let mut w = World::start();
    w.type_text(PC);
    let theirs = w.edit_text(MOBILE);
    w.restart();
    w.refetch(PC);
    w.send(PC, &TEXT);
    w.host_receive(PC);
    assert_eq!(w.host_value(&TEXT), Some(theirs));
}

#[test]
fn lost_last_diff_is_recovered() {
    let mut w = World::start();
    let theirs = w.edit_text(MOBILE);
    w.drop_down(PC);
    w.heartbeat(PC);
    w.client_receive(PC);
    w.settle(PC);
    assert_eq!(w.confirmed(PC, &TEXT), Some(theirs));
    w.check();
}

#[test]
fn resent_request_gets_first_result() {
    let mut w = World::start();
    w.edit_text(PC);
    w.disconnect(PC, false);
    w.refetch(PC);
    let ver = w.host().script().ver();
    w.host_receive(PC);
    w.client_receive(PC);
    assert_eq!(w.host().script().ver(), ver);
    assert_eq!(w.peers[PC].replica.pending().count(), 0);
    assert_eq!(w.slot(PC, &TEXT), None);
}

#[test]
fn late_copy_of_a_settled_request_is_ignored() {
    let mut w = World::start();
    w.type_text(PC);
    w.send(PC, &TEXT);
    w.disconnect(PC, true);
    w.reconnect(PC);
    w.settle_connected(PC);
    w.edit_text(PC);
    let ver = w.host().script().ver();
    w.host_receive_late(PC);
    assert_eq!(w.host().script().ver(), ver);
}

#[test]
fn own_undo_does_not_conflict_with_own_typing() {
    let mut w = World::start();
    w.edit_text(PC);
    w.settle(PC);
    let typed = w.type_text(PC);
    assert!(w.request(PC, Body::Undo));
    w.send(PC, &TEXT);
    w.settle(PC);
    assert_eq!(w.host_value(&TEXT), Some(typed));
}

#[test]
fn unseen_field_does_not_trigger_fetch() {
    let mut w = World::start();
    w.auto_write();
    let text = w.edit_text(PC);
    w.client_receive(MOBILE);
    assert!(w.peers[MOBILE].replica.is_live());
    assert_eq!(w.confirmed(MOBILE, &TEXT), Some(text));
}

#[test]
fn later_snapshot_does_not_overwrite_diff() {
    let mut w = World::start();
    w.disconnect(PC, false);
    w.refetch(PC);
    let auto = w.auto_write();
    w.client_receive(PC);
    w.client_receive_later(PC);
    assert_eq!(w.confirmed(PC, &expression()), Some(auto));
    w.check();
}

#[test]
fn effect_ignores_unrelated_change() {
    let mut w = World::start();
    w.auto_write();
    assert!(w.request(PC, Body::Effect { inputs: vec![TEXT] }));
    w.host_receive(PC);
    assert_eq!(w.applied.len(), 1);
}

#[test]
fn delete_does_not_destroy_unseen_edit() {
    let mut w = World::start();
    w.edit_text(PC);
    assert!(w.request(MOBILE, Body::Edit(vec![Edit::Delete { id: FIRST }])));
    w.host_receive(MOBILE);
    assert!(w.now().has_row(FIRST));
    w.settle(MOBILE);
    assert_eq!(w.peers[MOBILE].replica.rejected().len(), 1);
}

fn move_to(ids: &[RowId], after: Option<RowId>) -> Body {
    Body::Edit(vec![Edit::Move {
        ids: ids.to_vec(),
        after,
    }])
}

#[test]
fn move_reaches_every_client_and_loses_only_to_an_unseen_move() {
    let mut w = World::start();
    let first = Some(FIRST);
    assert!(w.request(PC, Body::Edit(vec![insert(first, "a"), insert(first, "b")])));
    w.settle(PC);
    w.settle(MOBILE);
    let order = |w: &World, c: usize| -> Vec<_> {
        w.peers[c].replica.rows().iter().map(|row| row.id).collect()
    };
    let ids = order(&w, PC);
    assert!(w.request(PC, move_to(&ids[2..], None)));
    assert!(w.request(MOBILE, move_to(&ids[2..], Some(ids[0]))));
    w.host_receive(PC);
    w.host_receive(MOBILE);
    w.settle(PC);
    w.settle(MOBILE);
    assert_eq!(order(&w, PC), [ids[2], ids[0], ids[1]]);
    assert_eq!(order(&w, MOBILE), order(&w, PC));
    assert_eq!(w.peers[MOBILE].replica.rejected().len(), 1);

    w.edit_text(PC);
    assert!(w.request(MOBILE, move_to(&[FIRST], None)));
    w.host_receive(MOBILE);
    w.settle(MOBILE);
    w.settle(PC);
    assert_eq!(order(&w, PC), [ids[0], ids[2], ids[1]]);
}

#[test]
fn row_restored_by_undo_brings_its_ext_to_a_client_that_never_saw_it() {
    let mut w = World::start();
    w.auto_write();
    w.settle(PC);
    assert!(w.request(PC, Body::Edit(vec![Edit::Delete { id: FIRST }])));
    w.settle(PC);
    w.disconnect(PC, false);
    w.reconnect(PC);
    w.settle(PC);
    assert!(w.request(PC, Body::Undo));
    w.settle(PC);
    assert_eq!(w.confirmed(PC, &expression()), w.host_value(&expression()));
    assert!(w.host_value(&expression()).is_some());
}

impl World {
    fn settle_connected(&mut self, c: usize) {
        while !self.peers[c].up.is_empty()
            || !self.peers[c].down.is_empty()
            || !self.peers[c].later.is_empty()
        {
            if !self.peers[c].up.is_empty() {
                self.host_receive(c);
            } else if !self.peers[c].down.is_empty() {
                self.client_receive(c);
            } else {
                self.client_receive_later(c);
            }
        }
    }

    fn random_step(&mut self, random: &mut Random, drops: &mut u32) {
        let c = random.below(2);
        let is_connected = self.peers[c].connection.is_some();
        let row = random.pick(
            &self.peers[c]
                .replica
                .rows()
                .iter()
                .map(|row| row.id)
                .collect::<Vec<_>>(),
        );
        let other = random.pick(&self.now().rows).map(|row| row.0);
        let key = |id: RowId, random: &mut Random| match random.below(4) {
            0 | 1 => (id, Field::Text),
            2 => (id, Field::Time),
            _ => (id, Field::Ext(ns("expression"))),
        };
        match random.below(40) {
            0..=6 => {
                let Some(id) = row else { return };
                let value = self.take_value();
                let edit = random_edit(id, value, random);
                self.type_in(c, edit);
            }
            7..=11 => {
                let keys: Vec<_> = self.peers[c]
                    .typed
                    .keys()
                    .cloned()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                let Some(key) = random.pick(&keys) else {
                    return;
                };
                self.send(c, &key);
                if matches!(self.slot(c, &key), Some(Slot::Rejected(_))) && random.chance(3) {
                    self.peers[c].replica.discard(&key);
                    self.peers[c].typed.remove(&key);
                }
            }
            12 | 13 => {
                let id = row.unwrap_or(FIRST);
                let value = self.take_value();
                let body = match random.below(11) {
                    9 | 10 => Body::Edit(vec![Edit::Move {
                        ids: vec![id],
                        after: other.filter(|other| *other != id),
                    }]),
                    0 | 1 => Body::Edit(vec![insert(row, &value.to_string())]),
                    2 => Body::Edit(vec![Edit::Duplicate { id }]),
                    3 => Body::Edit(vec![Edit::Delete { id }]),
                    4 | 5 => Body::Undo,
                    6 => Body::Redo,
                    7 => Body::Edit(vec![Edit::Field(random_edit(id, value, random))]),
                    _ => Body::Effect {
                        inputs: vec![key(id, random)],
                    },
                };
                self.request(c, body);
            }
            14..=19 if !self.peers[c].up.is_empty() => self.host_receive(c),
            20..=25 if !self.peers[c].down.is_empty() => self.client_receive(c),
            26 | 27 if self.can_receive_later(c) => self.client_receive_later(c),
            28 if !self.peers[c].late.is_empty() => self.host_receive_late(c),
            29 | 30
                if is_connected && self.peers[c].up.is_empty() && self.peers[c].down.is_empty() =>
            {
                self.heartbeat(c)
            }
            31 => {
                let id = random.pick(&self.now().rows).map(|row| row.0);
                if let Some(id) = id.filter(|_| self.jobs.len() < 2) {
                    self.start_job(id);
                }
            }
            32 if !self.jobs.is_empty() => drop(self.finish_job(0)),
            33 if *drops < 2 && !self.peers[c].up.is_empty() && random.chance(3) => {
                *drops += 1;
                self.drop_up(c);
            }
            34 if *drops < 2 && !self.peers[c].down.is_empty() && random.chance(3) => {
                *drops += 1;
                self.drop_down(c);
            }
            35 if is_connected && random.chance(5) => self.disconnect(c, random.chance(2)),
            36 | 37 if !is_connected => self.reconnect(c),
            38 if random.chance(10) => self.restart(),
            39 => {
                self.host().begin_write_back();
                self.host().step().unwrap();
            }
            _ => {}
        }
    }
}

fn random_edit(id: RowId, value: u64, random: &mut Random) -> FieldEdit {
    if random.chance(8) {
        return set_ext(RowId::SCRIPT, "expression", light(value));
    }
    match random.below(10) {
        8 | 9 => set_time(id, time(u32::try_from(value).unwrap())),
        0..=3 => set_text(id, &value.to_string()),
        4 | 5 => set_ext(id, "expression", light(value)),
        6 => set_ext(id, "expression", heavy(value)),
        _ => unset_expression(id),
    }
}

fn unset_expression(id: RowId) -> FieldEdit {
    FieldEdit::UnsetExt {
        id,
        ns: ns("expression"),
    }
}

#[test]
fn later_edit_waits_for_a_lost_undo() {
    let mut w = World::start();
    w.edit_text(PC);
    w.settle(PC);
    assert!(w.request(PC, Body::Undo));
    w.drop_up(PC);
    let typed = w.type_text(PC);
    assert!(w.send(PC, &TEXT));
    let ver = w.host().script().ver();
    w.host_receive(PC);
    assert_eq!(w.host().script().ver(), ver);
    w.settle(PC);
    assert_eq!(w.host_value(&TEXT), Some(typed));
    assert_eq!(w.slot(PC, &TEXT), None);
    w.check();
}

#[test]
fn only_one_edit_per_field_is_in_flight() {
    let mut w = World::start();
    let old = Body::Edit(vec![Edit::Field(set_text(FIRST, "old"))]);
    assert!(w.request(PC, old.clone()));
    assert!(!w.request(PC, old));
    w.drop_up(PC);
    let typed = w.type_text(PC);
    assert!(!w.send(PC, &TEXT));
    w.settle(PC);
    assert_eq!(w.host_value(&TEXT), Some("old".to_owned()));
    assert!(w.send(PC, &TEXT));
    w.settle(PC);
    assert_eq!(w.host_value(&TEXT), Some(typed));
}

#[test]
fn unset_before_restart_is_not_overwritten_unseen() {
    let mut w = World::new(true);
    w.type_expression(PC);
    w.send(PC, &expression());
    w.settle(PC);
    w.settle(MOBILE);
    w.type_expression(PC);
    assert!(w.type_in(MOBILE, unset_expression(FIRST)));
    w.send(MOBILE, &expression());
    w.host_receive(MOBILE);
    w.restart();
    w.refetch(PC);
    w.send(PC, &expression());
    w.settle(PC);
    assert_eq!(w.host_value(&expression()), None);
    assert!(matches!(w.slot(PC, &expression()), Some(Slot::Rejected(_))));
}

fn edit_text_request(seq: u64, settled: u64, base: Ver, text: &str) -> ClientMessage {
    ClientMessage::Request(Request {
        seq,
        settled,
        base,
        body: Body::Edit(vec![Edit::Field(set_text(FIRST, text))]),
    })
}

#[test]
fn version_before_restart_stays_stale_after_own_edit() {
    let mut w = World::start();
    let stale = w.host().script().ver();
    w.edit_text(MOBILE);
    w.restart();
    let connection = w.host().connect(client("new"), BTreeSet::new());
    let seen = w.host().script().ver();
    let host = w.host();
    host.receive(&connection, edit_text_request(1, 0, seen, "seen"))
        .unwrap();
    host.receive(&connection, edit_text_request(2, 1, stale, "stale"))
        .unwrap();
    assert_eq!(&*host.script().rows().get(FIRST).unwrap().text, "seen");
}

#[test]
fn request_claiming_its_own_outcome_is_ignored() {
    let mut w = World::start();
    let connection = w.host().connect(client("new"), BTreeSet::new());
    let host = w.host();
    let ver = host.script().ver();
    for (seq, settled) in [(1, 1), (1, u64::MAX), (u64::MAX, u64::MAX), (0, 0)] {
        let request = edit_text_request(seq, settled, ver, "x");
        assert!(
            host.receive(&connection, request)
                .unwrap()
                .messages
                .is_empty()
        );
    }
    assert_eq!(host.script().ver(), ver);
}

fn damaged_host(damage: impl FnOnce(&Path)) -> (TempDir, Host) {
    let dir = TempDir::new();
    let mut script = Script::create(dir.path(), Durability::ProcessCrash).unwrap();
    let ext = vec![(ns("expression"), heavy(0))];
    let rows = vec![new_row("first", ext)];
    script
        .edit(&client("setup"), vec![Edit::Insert { after: None, rows }])
        .unwrap();
    script.flush().unwrap();
    damage(&dir.path().join("expression.pack.0"));
    (dir, Host::new(script))
}

fn outcome(host: &mut Host, connection: &Connection, seq: u64, body: Body) -> Outcome {
    let request = Request {
        seq,
        settled: seq - 1,
        base: host.script().ver(),
        body,
    };
    let received = host
        .receive(connection, ClientMessage::Request(request))
        .unwrap();
    let [(_, message)] = &received.messages[..] else {
        panic!("one client expects one reply");
    };
    match message {
        HostMessage::Committed { ver, first_id, .. } => Outcome::Committed {
            ver: *ver,
            first_id: *first_id,
        },
        HostMessage::Reply { outcome, .. } => *outcome,
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn edits_continue_after_a_request_that_needs_damaged_data() {
    let damages: [fn(&Path); 3] = [
        |pack| fs::remove_file(pack).unwrap(),
        |pack| fs::write(pack, "\"cut").unwrap(),
        |pack| fs::write(pack, [0xff; 3000]).unwrap(),
    ];
    for damage in damages {
        let (_dir, mut host) = damaged_host(damage);
        let pc = host.connect(client("pc"), BTreeSet::new());
        let edit = |edit| Body::Edit(vec![edit]);
        let is_committed = |outcome| matches!(outcome, Outcome::Committed { .. });

        let duplicate = edit(Edit::Duplicate { id: FIRST });
        assert_eq!(outcome(&mut host, &pc, 1, duplicate), Outcome::Rejected);
        assert_eq!(host.script().rows().len(), 1);

        let text = edit(Edit::Field(set_text(FIRST, "second")));
        assert!(is_committed(outcome(&mut host, &pc, 2, text)));

        let replace = edit(Edit::Field(set_ext(FIRST, "expression", light(1))));
        assert!(is_committed(outcome(&mut host, &pc, 3, replace)));
        assert_eq!(outcome(&mut host, &pc, 4, Body::Undo), Outcome::Rejected);
        assert!(is_committed(outcome(&mut host, &pc, 5, Body::Undo)));
        assert_eq!(&*host.script().rows().get(FIRST).unwrap().text, "first");
        let kept = host.script().ext(FIRST, &ns("expression")).unwrap();
        assert_eq!(kept.unwrap().value, light(1));
    }
}

#[test]
fn random_interleavings_keep_every_invariant() {
    explore(150, |seed| {
        let mut random = Random::new(seed);
        let mut world = World::new(random.chance(2));
        let mut drops = 0;
        for _ in 0..250 {
            world.random_step(&mut random, &mut drops);
            world.check();
        }
        for c in [PC, MOBILE] {
            while !world.peers[c].late.is_empty() {
                world.host_receive_late(c);
            }
            if world.peers[c].connection.is_none() {
                world.reconnect(c);
            }
        }
        for c in [PC, MOBILE, PC] {
            world.settle(c);
            world.check();
        }
    });
}
