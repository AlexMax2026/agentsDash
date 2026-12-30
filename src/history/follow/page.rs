use super::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WireRow {
    pub kind: i64,
    pub key: Vec<u8>,
    pub month: i64,
    pub life: i64,
    pub number: i64,
    pub format: u32,
    pub hash: Id,
    pub withdrawn: bool,
    #[serde(default)]
    pub bad: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub body: Option<Vec<u8>>,
}
impl WireRow {
    pub(super) fn digest(&self, uid: &Id) -> Id {
        facts::Row {
            kind: self.kind,
            key: &self.key,
            month: self.month,
            format: self.format,
            body: self.body.as_deref(),
        }
        .digest(uid, self.life, self.number)
    }
    pub(super) fn valid(&self, uid: &Id) -> bool {
        !self.bad
            && self.withdrawn == self.body.is_none()
            && self
                .body
                .as_ref()
                .is_none_or(|v| v.len() <= facts::MAX_BODY)
            && self.hash == self.digest(uid)
    }
    pub(super) fn check(&mut self, uid: &Id) {
        if !self.valid(uid) {
            self.bad = true;
            self.body = None;
        }
    }
    pub(super) fn cost(&self) -> usize {
        self.body.as_ref().map_or(0, Vec::len)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Follow,
    Repair,
    Compare,
    Index,
    Keys,
    Offer,
    Taking,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Page {
    pub book: Id,
    pub owner: Owner,
    pub life: i64,
    pub from: i64,
    pub to: i64,
    pub left: i64,
    pub last: bool,
    pub marks: Vec<Mark>,
    pub settled: Vec<(Id, i64)>,
    pub total: Option<Id>,
    pub coverage: Vec<Statement>,
    pub rows: Vec<WireRow>,
    pub(super) mode: Mode,
    pub(super) source: bool,
    pub(super) agreed: bool,
    #[serde(default)]
    pub(super) orphan: bool,
    pub(super) cursor: i64,
    pub(super) done: bool,
    pub(super) proofs: Vec<Cell>,
    pub(super) seen: Vec<Id>,
    pub(super) target: Option<Id>,
}
impl Page {
    pub(super) fn new(h: &Have, mode: Mode) -> Self {
        Self {
            book: h.book,
            owner: h.owner,
            life: h.life,
            to: h.to,
            mode,
            source: h.original,
            ..Self::default()
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        Ok(zstd::bulk::compress(&self.frame()?, 3)?)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        Self::parse(&facts::decompress(bytes)?)
    }
    /// Keeps binary bodies (including zero-length values) out of the JSON header,
    /// compressing them together with the header.
    pub(crate) fn frame(&self) -> Result<Vec<u8>> {
        let mut header = self.clone();
        let mut bodies = Vec::new();
        for r in &mut header.rows {
            r.size = r.body.as_ref().map(Vec::len);
            if let Some(body) = r.body.take() {
                ensure!(body.len() <= facts::MAX_BODY, "Oversized row");
                bodies.extend_from_slice(&body);
            }
        }
        let mut frame = vec![0; 4];
        serde_json::to_writer(&mut frame, &header)?;
        ensure!(frame.len() + bodies.len() <= 32 << 20, "Oversized exchange");
        let n = u32::try_from(frame.len() - 4)?;
        frame[..4].copy_from_slice(&n.to_le_bytes());
        frame.append(&mut bodies);
        Ok(frame)
    }
    pub(crate) fn parse(data: &[u8]) -> Result<Self> {
        let n = u32::from_le_bytes(data.get(..4).context("Short exchange")?.try_into()?) as usize;
        let mut page: Self = serde_json::from_slice(data.get(4..4 + n).context("Short header")?)?;
        let mut rest = &data[4 + n..];
        for r in &mut page.rows {
            ensure!(r.body.is_none(), "Inline row body");
            if let Some(n) = r.size.take() {
                ensure!(
                    n <= facts::MAX_BODY && n <= rest.len() && !r.bad && !r.withdrawn,
                    "Invalid exchange size"
                );
                r.body = Some(rest[..n].to_vec());
                rest = &rest[n..];
            }
        }
        ensure!(rest.is_empty(), "Trailing exchange bytes");
        Ok(page)
    }
}
