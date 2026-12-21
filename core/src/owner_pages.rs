use super::*;
use changes::Record;
use client::Response;
use outbox::Dispatch;
use ring::digest::{Context, SHA256};
use rusqlite::{OptionalExtension, Transaction};

pub const OWNER_PAGE_BYTES: usize = 64 * 1024;
pub const OWNER_TRANSFER_BYTES: usize = 16 * 1024 * 1024;
const CHUNK_BYTES: usize = 24 * 1024;
pub(super) const VERSION: u8 = 2;

// Version 2 declares each table once, just before its first row. Row numbers
// refer to this transfer's headers, never to the local SQLite table order.
#[derive(Serialize, Deserialize)]
enum Entry {
    #[serde(rename = "t")]
    Table(String, u8, Vec<String>),
    #[serde(rename = "r")]
    Row(usize, String, Option<Vec<serde_json::Value>>),
}

fn decode_named(data: &str) -> Result<Vec<Record>> {
    let mut headers = Vec::new();
    let mut records = Vec::new();
    for entry in serde_json::from_str::<Vec<Entry>>(data).map_err(|_| Error::Invalid)? {
        match entry {
            Entry::Table(table, version, fields) => {
                let index = owner::TABLES
                    .iter()
                    .position(|(name, _)| *name == table)
                    .ok_or(Error::Invalid)?;
                let names = fields
                    .iter()
                    .map(String::as_str)
                    .collect::<std::collections::BTreeSet<_>>();
                if version != 1
                    || headers.iter().any(|(i, _)| *i == index)
                    || names.len() != fields.len()
                    || names.contains("_v")
                    || owner::TABLES[index]
                        .1
                        .iter()
                        .any(|name| !names.contains(name))
                {
                    return Err(Error::Invalid);
                }
                headers.push((index, fields));
            }
            Entry::Row(slot, key, values) => {
                let (index, fields) = headers.get(slot).ok_or(Error::Invalid)?;
                let body = if let Some(values) = values {
                    if values.len() != fields.len() {
                        return Err(Error::Invalid);
                    }
                    let mut row = serde_json::Map::new();
                    row.insert("_v".into(), 1.into());
                    for (field, value) in fields.iter().zip(values) {
                        if owner::TABLES[*index].1.contains(&field.as_str()) {
                            row.insert(field.clone(), value);
                        }
                    }
                    Some(serde_json::Value::Object(row).to_string())
                } else {
                    None
                };
                records.push(Record(*index, key, body));
            }
        }
    }
    Ok(records)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferCursor {
    version: u8,
    base: Option<u64>,
    through: u64,
    total: usize,
    offset: usize,
    digest: [u8; 32],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OwnerPage {
    pub(super) cursor: TransferCursor,
    pub(super) data: String,
    checksum: [u8; 32],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Stage {
    pub(super) cursor: TransferCursor,
    data: String,
}

impl Stage {
    pub(super) fn hydrate(&mut self, db: &Connection) -> Result<()> {
        self.data=db.query_row(
            "SELECT coalesce(group_concat(body,''),'') FROM (SELECT body FROM owner_parts ORDER BY offset)",
            [],|r|r.get(0),
        )?;
        if self.data.len() != self.cursor.offset {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    pub(super) fn persist(&mut self, tx: &Transaction) -> Result<()> {
        if !self.data.is_empty() {
            let offset = self
                .cursor
                .offset
                .checked_sub(self.data.len())
                .ok_or(Error::Invalid)?;
            tx.execute(
                "INSERT INTO owner_parts VALUES(?,?)",
                params![offset, self.data],
            )?;
            self.data.clear();
        }
        Ok(())
    }
}

fn hash(header: &impl Serialize, data: &str) -> [u8; 32] {
    let mut h = Context::new(&SHA256);
    h.update(&serde_json::to_vec(header).unwrap());
    h.update(data.as_bytes());
    h.finish().as_ref().try_into().unwrap()
}

struct LimitedBuffer {
    bytes: Vec<u8>,
    limit: usize,
}

impl std::io::Write for LimitedBuffer {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if data.len() > self.limit - self.bytes.len() {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.bytes.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl LimitedBuffer {
    fn append(&mut self, value: &impl Serialize) -> Result<()> {
        serde_json::to_writer(self, value).map_err(|e| {
            if e.is_io() {
                Error::PayloadTooLarge
            } else {
                Error::Invalid
            }
        })
    }
}

fn bounded(value: &impl Serialize) -> Result<()> {
    LimitedBuffer {
        bytes: Vec::new(),
        limit: OWNER_PAGE_BYTES,
    }
    .append(value)
}

pub(super) fn check_request(d: &Dispatch) -> Result<()> {
    bounded(d)
}

pub(super) fn check_intent(route: &Route, intent: &Intent) -> Result<()> {
    bounded(&Dispatch {
        route: route.clone(),
        attempt: u64::MAX,
        owner_format: None,
        request: outbox::Request::Push(intent.clone()),
    })
}

impl OwnerPage {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > OWNER_PAGE_BYTES {
            return Err(Error::PayloadTooLarge);
        }
        serde_json::from_slice(bytes).map_err(|_| Error::Invalid)
    }
    pub fn encoded_len(&self) -> usize {
        serde_json::to_vec(self).unwrap().len()
    }
    pub fn through(&self) -> u64 {
        self.cursor.through
    }
    pub fn is_snapshot(&self) -> bool {
        self.cursor.base.is_none()
    }
    pub fn complete(&self) -> bool {
        self.cursor.offset.checked_add(self.data.len()) == Some(self.cursor.total)
    }
}

fn payload(db: &Connection, base: Option<u64>, version: u8) -> Result<String> {
    let mut data = LimitedBuffer {
        bytes: vec![b'['],
        limit: OWNER_TRANSFER_BYTES - 1,
    };
    let mut tables = Vec::new();
    let add = |record: Record| {
        if data.bytes.len() > 1 {
            if data.bytes.len() == data.limit {
                return Err(Error::PayloadTooLarge);
            }
            data.bytes.push(b',');
        }
        if version == 1 {
            return data.append(&record.into_v1()?);
        }
        let Record(index, key, body) = record;
        let (table, fields) = owner::TABLES.get(index).ok_or(Error::Invalid)?;
        let slot = if let Some(slot) = tables.iter().position(|i| *i == index) {
            slot
        } else {
            data.append(&Entry::Table(
                (*table).into(),
                1,
                fields.iter().map(|name| (*name).into()).collect(),
            ))?;
            if data.bytes.len() == data.limit {
                return Err(Error::PayloadTooLarge);
            }
            data.bytes.push(b',');
            tables.push(index);
            tables.len() - 1
        };
        let values = if let Some(body) = body {
            let mut row = changes::named_row(index, &body)?;
            Some(fields.iter().map(|field| row[*field].take()).collect())
        } else {
            None
        };
        data.append(&Entry::Row(slot, key, values))
    };
    if let Some(base) = base {
        changes::since(db, base, add)?
    } else {
        changes::baseline(db, add)?
    }
    data.bytes.push(b']');
    String::from_utf8(data.bytes).map_err(|_| Error::Invalid)
}

fn checksum(d: &Dispatch, cursor: &TransferCursor, data: &str) -> [u8; 32] {
    // A v1 authority drops the unknown capability when decoding a dispatch.
    if cursor.version == 1 && d.owner_format.is_some() {
        let mut legacy = d.clone();
        legacy.owner_format = None;
        return hash(&(&legacy, cursor), data);
    }
    hash(&(d, cursor), data)
}

fn page(d: &Dispatch, cursor: TransferCursor, chunk: &str) -> Result<Response> {
    let end = chunk.floor_char_boundary(CHUNK_BYTES.min(chunk.len()));
    if end == 0 {
        return Err(Error::Invalid);
    }
    let data = chunk[..end].to_owned();
    let checksum = checksum(d, &cursor, &data);
    let p = OwnerPage {
        cursor,
        data,
        checksum,
    };
    bounded(&p)?;
    Ok(Response::OwnerPage(p))
}

fn digest(version: u8, route: &Route, base: Option<u64>, through: u64, data: &str) -> [u8; 32] {
    hash(&(version, route, base, through), data)
}

// One bounded payload per staging session. The caller pins the freeze and route.
#[derive(Default)]
pub(super) struct FrozenExport(Option<(TransferCursor, String)>);

impl FrozenExport {
    fn get(
        &mut self,
        db: &Connection,
        route: &Route,
        base: Option<u64>,
        head: u64,
        version: u8,
    ) -> Result<&(TransferCursor, String)> {
        if self
            .0
            .as_ref()
            .is_none_or(|(c, _)| c.base != base || c.through != head || c.version != version)
        {
            self.0 = None;
            let body = payload(db, base, version)?;
            let cursor = TransferCursor {
                version,
                base,
                through: head,
                total: body.len(),
                offset: 0,
                digest: digest(version, route, base, head, &body),
            };
            self.0 = Some((cursor, body));
        }
        self.0.as_ref().ok_or(Error::Invalid)
    }
}

pub(super) fn respond(
    tx: &Transaction,
    d: &Dispatch,
    read: &Read,
    frozen: Option<&mut FrozenExport>,
) -> Result<Response> {
    let head = authority::position(tx)?;
    let floor: u64 = tx.query_row("SELECT floor FROM owner_history", [], |r| r.get(0))?;
    let device = &d.route.installation;
    let base = match read {
        Read::Snapshot => None,
        Read::Changes {
            base,
            through: None,
        } => {
            if *base > head {
                return Err(Error::Stale);
            }
            if *base == head {
                if frozen.is_none() {
                    tx.execute("DELETE FROM owner_exports WHERE device=?", [device])?;
                }
                return Ok(Response::Current(head));
            }
            if *base < floor {
                return Ok(Response::Expired);
            }
            Some(*base)
        }
        Read::OwnerPart(c) => {
            if !(1..=VERSION).contains(&c.version)
                || c.offset == 0
                || c.offset >= c.total
                || c.total > OWNER_TRANSFER_BYTES
                || c.through > head
                || c.base.is_some_and(|base| base >= c.through)
            {
                return Err(Error::Invalid);
            }
            if c.through < floor || c.base.is_some_and(|v| v < floor) {
                return Ok(Response::Expired);
            }
            if let Some(export) = frozen {
                if c.through != head {
                    return Ok(Response::Expired);
                }
                let (cursor, body) = export.get(tx, &d.route, c.base, head, c.version)?;
                if cursor.total != c.total || cursor.digest != c.digest {
                    return Ok(Response::Expired);
                }
                return page(d, c.clone(), body.get(c.offset..).ok_or(Error::Invalid)?);
            }
            let chunk:Option<Vec<u8>>=tx.query_row(
                "SELECT substr(body,?,?) FROM owner_exports WHERE device=? AND digest=? AND base IS ? AND through=? AND length(body)=?",
                params![c.offset+1,CHUNK_BYTES,device,c.digest,c.base,c.through,c.total],|r|r.get(0)
            ).optional()?;
            let Some(chunk) = chunk else {
                return Ok(Response::Expired);
            };
            let text = match std::str::from_utf8(&chunk) {
                Ok(text) => text,
                Err(e) if e.error_len().is_none() => {
                    std::str::from_utf8(&chunk[..e.valid_up_to()]).map_err(|_| Error::Invalid)?
                }
                Err(_) => return Err(Error::Invalid),
            };
            return page(d, c.clone(), text);
        }
        _ => return Err(Error::Invalid),
    };
    let version = d.owner_format.unwrap_or(1).min(VERSION);
    if version == 0 {
        return Err(Error::Invalid);
    }
    let live = frozen.is_none();
    let mut temporary = FrozenExport::default();
    let (cursor, body) = frozen
        .unwrap_or(&mut temporary)
        .get(tx, &d.route, base, head, version)?;
    if live {
        tx.execute("DELETE FROM owner_exports WHERE device=?", [device])?;
        if body.len() > CHUNK_BYTES {
            tx.execute(
                "INSERT INTO owner_exports VALUES(?,?,?,?,?)",
                params![device, cursor.digest, base, head, body.as_bytes()],
            )?;
        }
    }
    page(d, cursor.clone(), body)
}

impl sync::Replica {
    pub(super) fn receive_owner(&mut self, d: &Dispatch, p: OwnerPage) -> Result<()> {
        let Some(snapshot) = &self.owner else {
            return Err(Error::Denied);
        };
        bounded(&p)?;
        let c = &p.cursor;
        if !(1..=VERSION).contains(&c.version) {
            return Err(Error::NewerSchema);
        }
        if c.total > OWNER_TRANSFER_BYTES || p.data.len() > CHUNK_BYTES {
            return Err(Error::PayloadTooLarge);
        }
        if p.data.is_empty()
            || c.offset
                .checked_add(p.data.len())
                .is_none_or(|end| end > c.total)
            || checksum(d, c, &p.data) != p.checksum
        {
            return Err(Error::Invalid);
        }
        let expected = match self.mode() {
            sync::Mode::Snapshot => None,
            sync::Mode::Ready => self.cursor(),
            _ => return Err(Error::Stale),
        };
        if c.base != expected
            || self.cursor().is_some_and(|v| c.through < v)
            || c.base == Some(c.through)
        {
            return Err(Error::Stale);
        }
        match (&d.request, &self.stage) {
            (outbox::Request::Pull(Read::Snapshot), None) if c.base.is_none() && c.offset == 0 => {}
            (
                outbox::Request::Pull(Read::Changes {
                    base,
                    through: None,
                }),
                None,
            ) if c.base == Some(*base) && c.offset == 0 => {}
            (outbox::Request::Pull(Read::OwnerPart(request)), Some(s))
                if request == c
                    && s.cursor == *c
                    && (s.data.is_empty() || s.data.len() == c.offset) => {}
            _ => return Err(Error::Stale),
        }
        let mut data = self
            .stage
            .as_ref()
            .map(|s| s.data.clone())
            .unwrap_or_default();
        data.push_str(&p.data);
        if !p.complete() {
            let mut cursor = p.cursor;
            cursor.offset += p.data.len();
            self.stage = Some(Stage { cursor, data });
            return Ok(());
        }
        if digest(c.version, self.route(), c.base, c.through, &data) != c.digest {
            return Err(Error::Invalid);
        }
        let records = if c.version == 1 {
            serde_json::from_str::<Vec<Record>>(&data)
                .map_err(|_| Error::Invalid)?
                .into_iter()
                .map(Record::from_v1)
                .collect::<Result<Vec<_>>>()?
        } else {
            decode_named(&data)?
        };
        let merged = snapshot.merge(records, c.base.is_none())?;
        if c.base.is_some() {
            self.expire(&d.route)?;
        }
        self.snapshot(&d.route, c.through, vec![])?;
        self.owner = Some(merged);
        self.stage = None;
        Ok(())
    }
}

#[test]
fn transfer_columns_are_matched_by_name_and_unknown_columns_stay_local() {
    let data = r#"[{"t":["areas",1,["future","assignment","operation_id","name","id"]]},{"r":[0,"[1]",["extra",null,"op","Home",1]]}]"#;
    let records = decode_named(data).unwrap();
    let row: serde_json::Value = serde_json::from_str(records[0].2.as_ref().unwrap()).unwrap();
    assert_eq!(row["name"], "Home");
    assert!(row.get("future").is_none());
    for invalid in [
        data.replace("future", "id"),
        data.replace("assignment", "missing"),
        data.replace("areas", "host"),
        data.replace("null,", ""),
        data.replace("1,[", "2,["),
    ] {
        assert!(decode_named(&invalid).is_err());
    }
}
