use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::files::{self, Durability, Format};
use crate::model::{ClientId, Op, RowId, Ver};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Outcome {
    Committed { ver: Ver, first_id: RowId },
    Accepted,
    Rejected,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Receipt {
    pub(crate) client: ClientId,
    pub(crate) seq: u64,
    pub(crate) settled: u64,
    pub(crate) outcome: Outcome,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct JournalCommit {
    pub(crate) ver: Ver,
    pub(crate) ops: Vec<Op>,
}

#[derive(Serialize, Deserialize)]
struct Record<C> {
    #[serde(skip_serializing_if = "Option::is_none")]
    commit: Option<C>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt: Option<Receipt>,
}

pub(crate) enum Seen {
    Next,
    AfterGap,
    Unsettled(Outcome),
    Settled,
}

#[derive(Default, Serialize, Deserialize)]
struct Inbox {
    settled: u64,
    outcomes: BTreeMap<u64, Outcome>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(transparent)]
struct Ledger(BTreeMap<ClientId, Inbox>);

impl Ledger {
    fn seen(&self, client: &ClientId, seq: u64, settled: u64) -> Seen {
        let mut handled = settled;
        if let Some(inbox) = self.0.get(client) {
            if let Some(outcome) = inbox.outcomes.get(&seq) {
                return Seen::Unsettled(*outcome);
            }
            let last = inbox.outcomes.keys().next_back().copied();
            handled = handled.max(inbox.settled).max(last.unwrap_or(0));
        }
        match seq.checked_sub(handled) {
            None | Some(0) => Seen::Settled,
            Some(1) => Seen::Next,
            Some(_) => Seen::AfterGap,
        }
    }

    fn add(&mut self, receipt: Receipt) {
        let inbox = self.0.entry(receipt.client).or_default();
        inbox.settled = inbox.settled.max(receipt.settled);
        inbox.outcomes.insert(receipt.seq, receipt.outcome);
        inbox.outcomes.retain(|seq, _| *seq > inbox.settled);
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Header<L> {
    format: Format,
    ledger: L,
}

pub(crate) struct Journal {
    path: PathBuf,
    durability: Durability,
    file: File,
    records_start: u64,
    len: u64,
    has_torn_tail: bool,
    is_entry_synced: bool,
    ledger: Ledger,
}

impl Journal {
    pub(crate) fn open(
        path: PathBuf,
        durability: Durability,
    ) -> Result<(Self, Vec<JournalCommit>)> {
        if !path.try_exists()? {
            durability.replace(&path, |writer| {
                files::write_line(writer, &Header::<Ledger>::default())
            })?;
        }
        let mut file = File::options().read(true).write(true).open(&path)?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;

        let mut lines = files::lines(&bytes);
        let first = lines.next().unwrap_or_default();
        let header: Header<Ledger> = files::parse(&path, first)?;
        let records_start = first.len() as u64;
        let mut journal = Self {
            path,
            durability,
            file,
            records_start,
            len: records_start,
            has_torn_tail: false,
            is_entry_synced: true,
            ledger: header.ledger,
        };

        let mut commits = Vec::new();
        for line in lines {
            let end = journal.len + line.len() as u64;
            let is_last = end == bytes.len() as u64;
            if is_last && !line.ends_with(b"\n") {
                journal.has_torn_tail = true;
                break;
            }
            let record: Record<JournalCommit> = files::parse(&journal.path, line)?;
            commits.extend(record.commit);
            if let Some(receipt) = record.receipt {
                journal.ledger.add(receipt);
            }
            journal.len = end;
        }
        Ok((journal, commits))
    }

    pub(crate) fn has_records(&self) -> bool {
        self.len > self.records_start
    }

    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    pub(crate) fn seen(&self, client: &ClientId, seq: u64, settled: u64) -> Seen {
        self.ledger.seen(client, seq, settled)
    }

    pub(crate) fn append(
        &mut self,
        commit: Option<&JournalCommit>,
        receipt: Option<Receipt>,
    ) -> io::Result<()> {
        let record = Record { commit, receipt };
        let mut line = Vec::new();
        files::write_line(&mut line, &record)?;
        if self.has_torn_tail {
            self.file.set_len(self.len)?;
        }
        if !self.is_entry_synced {
            self.durability.sync_parent(&self.path)?;
            self.is_entry_synced = true;
        }
        self.has_torn_tail = true;
        self.file.seek(SeekFrom::Start(self.len))?;
        self.file.write_all(&line)?;
        self.durability.sync(&self.file)?;
        self.has_torn_tail = false;
        self.len += line.len() as u64;
        if let Some(receipt) = record.receipt {
            self.ledger.add(receipt);
        }
        Ok(())
    }

    pub(crate) fn discard_until(&mut self, end: u64) -> Result<()> {
        let mut header = Vec::new();
        files::write_line(
            &mut header,
            &Header {
                format: Format,
                ledger: &self.ledger,
            },
        )?;
        self.file.seek(SeekFrom::Start(end))?;
        let mut kept = (&self.file).take(self.len - end);
        self.file = self.durability.swap(&self.path, |writer| {
            writer.write_all(&header)?;
            io::copy(&mut kept, writer).map(drop)
        })?;
        self.is_entry_synced = self.durability.sync_parent(&self.path).is_ok();
        self.records_start = header.len() as u64;
        self.len = self.records_start + self.len - end;
        self.has_torn_tail = false;
        Ok(())
    }
}
