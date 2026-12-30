use super::*;

/// The optional columns of a scan. A column that was not asked for stays empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Want {
    pub first_token: bool,
    pub speed: bool,
    pub anchor: bool,
    pub own: bool,
    pub turn: bool,
    pub label: bool,
    pub purpose: bool,
    pub author: bool,
    pub file: bool,
    pub pos: bool,
}
impl Want {
    pub(super) const ALL: Self = Self {
        first_token: true,
        speed: true,
        anchor: true,
        own: true,
        turn: true,
        label: true,
        purpose: true,
        author: true,
        file: true,
        pos: true,
    };
}

/// The `core` columns of one segment. `read` replaces the content and keeps the buffers, so one
/// value serves a whole thread. Columns are either full, with one entry per row, or sparse, with
/// (row, value) in ascending row order.
#[derive(Clone, Debug, Default)]
pub struct Scan {
    // Always read, one entry per row.
    pub time: Vec<i64>,
    pub seq: Vec<u32>,
    pub kind: Vec<Kind>,
    pub class: Vec<u8>,
    pub bytes: Vec<Option<i64>>,
    /// Which list of profiles the row counts toward, for `profiles`. A filter needs to look at
    /// each list of a segment only once.
    pub linked: Vec<u32>,
    // Always read, sparse.
    pub usage: Vec<(u32, Usage)>,
    // Optional, sparse.
    pub first_token: Vec<(u32, i64)>,
    /// Row, output tokens, milliseconds.
    pub speed: Vec<(u32, i64, i64)>,
    pub purpose: Vec<(u32, Purpose)>,
    pub author: Vec<(u32, Author)>,
    // Optional, one entry per row.
    pub anchor: Vec<Anchor>,
    /// 0 when it was not recorded.
    pub own: Vec<u32>,
    /// 0 without a turn, else a number that stands for the same turn within this segment only.
    pub turn: Vec<u32>,
    pub label: Vec<u32>,
    pub file: Vec<i64>,
    pub pos: Vec<i64>,
    /// The distinct profile lists back to back, and where each one ends.
    lists: Vec<u32>,
    ends: Vec<usize>,
    /// The files of the segment, the place of each row's file among them, and the last position
    /// that was read for each file. Without rows when no file was recorded.
    files: Vec<i64>,
    pub(super) places: Vec<u32>,
    pub(super) last: Vec<i64>,
    raw: Vec<u8>,
}

fn full<T: Clone>(
    mut column: Reader,
    rows: usize,
    out: &mut Vec<T>,
    absent: T,
    mut read: impl FnMut(&mut Reader) -> T,
) -> Result<()> {
    out.clear();
    if column.is_empty() {
        out.resize(rows, absent);
    } else {
        out.extend((0..rows).map(|_| read(&mut column)));
    }
    column.finish()
}

fn some<T>(
    mut column: Reader,
    rows: usize,
    out: &mut Vec<T>,
    mut read: impl FnMut(u32, &mut Reader) -> Option<T>,
) -> Result<()> {
    out.clear();
    column.sparse(rows, |row, value| out.extend(read(row as u32, value)));
    column.finish()
}

impl Scan {
    /// Reads the `core` block of the segment in row `id`. On an error the content is undefined until
    /// the next successful call. Allocates only while the buffers still grow.
    pub fn read(
        &mut self,
        unpacker: &mut Unpacker,
        id: EventId,
        core: &[u8],
        want: Want,
    ) -> Result<()> {
        let seal = seal(Role::Core, id)?;
        let mut raw = mem::take(&mut self.raw);
        let result = unpacker
            .unpack(seal, core, &mut raw)
            .and_then(|columns| self.fill(&columns, id.day, want));
        self.raw = raw;
        result
    }

    pub(super) fn fill(&mut self, columns: &Columns, day: u32, want: Want) -> Result<()> {
        use core_tag::*;
        let rows = self.read_times(required(columns, TIME)?, day)?;
        self.read_kinds(required(columns, KIND)?, rows)?;
        self.read_linked(required(columns, LINKED)?, rows)?;
        let mut expected = 0;
        full(required(columns, SEQ)?, rows, &mut self.seq, 0, |column| {
            let seq = column.delta(expected);
            expected = seq.wrapping_add(1);
            u32::try_from(seq).unwrap_or_else(|_| {
                column.fail();
                0
            })
        })?;
        let bytes = columns.get(BYTES);
        full(bytes, rows, &mut self.bytes, None, |column| {
            column.optional()
        })?;
        let mut unknown = false;
        full(columns.get(CLASS), rows, &mut self.class, 0, |column| {
            let class = column.byte();
            unknown |= class >= CLASSES;
            class
        })?;
        ensure!(!unknown, "Unknown content class");
        self.read_usage(columns, rows)?;

        let wanted = |tag, want: bool| {
            if want {
                columns.get(tag)
            } else {
                Reader::default()
            }
        };
        some(
            wanted(FIRST_TOKEN, want.first_token),
            rows,
            &mut self.first_token,
            |row, value| Some((row, value.unsigned() as i64)),
        )?;
        some(
            wanted(SPEED, want.speed),
            rows,
            &mut self.speed,
            |row, value| Some((row, value.unsigned() as i64, value.unsigned() as i64)),
        )?;
        // A purpose of a newer version reads as none.
        some(
            wanted(PURPOSE, want.purpose),
            rows,
            &mut self.purpose,
            |row, value| Some((row, *PURPOSES.get(usize::from(value.byte()))?)),
        )?;
        // An author of a newer version reads as none.
        some(
            wanted(AUTHOR, want.author),
            rows,
            &mut self.author,
            |row, value| {
                let position = usize::from(value.byte()).checked_sub(1)?;
                Some((row, *AUTHORS.get(position)?))
            },
        )?;
        self.label.clear();
        if want.label {
            let mut column = columns.get(LABEL);
            column.dictionary(rows, &mut self.label);
            column.finish()?;
            self.label.resize(rows, 0);
        }
        self.turn.clear();
        if want.turn {
            let mut column = columns.get(TURN);
            column.runs(rows, |turn, count| {
                self.turn.resize(self.turn.len() + count, turn)
            });
            column.finish()?;
            self.turn.resize(rows, 0);
        }
        self.anchor.clear();
        if want.anchor {
            self.read_anchors(columns, day)?;
        }
        self.own.clear();
        if want.own {
            self.read_own(columns.get(OWN))?;
        }
        self.file.clear();
        self.pos.clear();
        if want.file || want.pos {
            self.read_files(columns.get(FILE), rows)?;
        }
        if want.file {
            let file = |place: &u32| self.files[*place as usize];
            self.file.extend(self.places.iter().map(file));
            self.file.resize(rows, 0);
        }
        if want.pos {
            self.read_positions(columns.get(POS))?;
        }
        Ok(())
    }

    fn read_times(&mut self, mut column: Reader, day: u32) -> Result<usize> {
        let rows = column.count(MAX_ROWS);
        let mut time = column.signed();
        self.time.clear();
        self.time.push(time);
        for _ in 1..rows {
            time = time.wrapping_add(column.unsigned() as i64);
            self.time.push(time);
        }
        column.finish()?;
        ensure!(
            rows > 0 && ids::day(self.time[0])? == day && ids::day(time)? == day,
            "The segment is not from day {day}"
        );
        Ok(rows)
    }

    fn read_kinds(&mut self, mut column: Reader, rows: usize) -> Result<()> {
        self.kind.clear();
        let known = column
            .take(rows)
            .iter()
            .map_while(|n| Kind::from_number(*n));
        self.kind.extend(known);
        column.finish()?;
        ensure!(self.kind.len() == rows, "Unknown kind of event");
        Ok(())
    }

    fn read_linked(&mut self, mut column: Reader, rows: usize) -> Result<()> {
        self.lists.clear();
        self.ends.clear();
        for _ in 0..column.count(rows) {
            let count = column.count(u32::MAX as usize);
            let mut profile = 0u32;
            for i in 0..count {
                let step = column.number();
                let next = profile.checked_add(step).filter(|_| i == 0 || step > 0);
                let Some(next) = next else {
                    column.fail();
                    break;
                };
                profile = next;
                self.lists.push(profile);
            }
            if count == 0 {
                column.fail();
            }
            self.ends.push(self.lists.len());
        }
        let lists = self.ends.len() as u32;
        let mut valid = true;
        self.linked.clear();
        column.runs(rows, |list, count| {
            valid &= list < lists;
            self.linked.resize(self.linked.len() + count, list);
        });
        column.finish()?;
        ensure!(valid && self.linked.len() == rows, "Damaged column");
        Ok(())
    }

    fn read_usage(&mut self, columns: &Columns, rows: usize) -> Result<()> {
        self.usage.clear();
        let mut column = columns.get(core_tag::USAGE);
        let recorded = !column.is_empty();
        for (row, kind) in self.kind.iter().enumerate() {
            if *kind == Kind::Usage {
                let usage = if recorded {
                    read_usage(&mut column)
                } else {
                    Usage::default()
                };
                self.usage.push((row as u32, usage));
            }
        }
        column.finish()?;
        let mut each = |tag, set: fn(&mut Usage, &mut Reader)| {
            let mut column = columns.get(tag);
            column.sparse(rows, |row, value| {
                let place = self
                    .usage
                    .binary_search_by_key(&(row as u32), |(row, _)| *row);
                match place {
                    Ok(at) => set(&mut self.usage[at].1, value),
                    // Only a response has these.
                    Err(_) => value.fail(),
                }
            });
            column.finish()
        };
        each(core_tag::WRITE_1H, |usage, value| {
            usage.write_1h = value.unsigned() as i64
        })?;
        each(core_tag::UNFINISHED, |usage, _| usage.unfinished = true)
    }

    fn read_anchors(&mut self, columns: &Columns, day: u32) -> Result<()> {
        let mut seqs = columns.get(core_tag::ANCHOR_SEQ);
        let recorded = !seqs.is_empty();
        for &own in &self.seq {
            let mut seq = own;
            if recorded {
                seq = u32::try_from(seqs.delta(own.into())).context("Damaged column")?;
            }
            self.anchor.push(Anchor { day, seq });
        }
        seqs.finish()?;
        let mut days = columns.get(core_tag::ANCHOR_DAY);
        days.sparse(self.anchor.len(), |row, column| {
            match u32::try_from(column.delta(day.into())) {
                Ok(other) => self.anchor[row].day = other,
                Err(_) => column.fail(),
            }
        });
        days.finish()
    }

    fn read_own(&mut self, mut column: Reader) -> Result<()> {
        if column.is_empty() {
            for row in 0..self.linked.len() {
                self.own.push(match self.profiles(self.linked[row]) {
                    [one] => *one,
                    _ => 0,
                });
            }
            return Ok(());
        }
        column.runs(self.linked.len(), |own, count| {
            self.own.resize(self.own.len() + count, own)
        });
        column.finish()
    }

    fn read_files(&mut self, mut column: Reader, rows: usize) -> Result<()> {
        self.files.clear();
        self.places.clear();
        self.last.clear();
        if column.is_empty() {
            return Ok(());
        }
        for _ in 0..column.count(rows) {
            if let Ok(number) = column.take(size_of::<i64>()).try_into() {
                self.files.push(i64::from_le_bytes(number));
            }
        }
        self.last.resize(self.files.len(), 0);
        let mut valid = true;
        column.runs(rows, |place, count| {
            valid &= (place as usize) < self.files.len();
            self.places.resize(self.places.len() + count, place);
        });
        column.finish()?;
        ensure!(valid && self.places.len() == rows, "Damaged column");
        Ok(())
    }

    /// Steps are per file, so without the files the positions are unknown too.
    fn read_positions(&mut self, mut column: Reader) -> Result<()> {
        if !column.is_empty() {
            for place in &self.places {
                let last = &mut self.last[*place as usize];
                *last = column.delta(*last);
                self.pos.push(*last);
            }
        }
        self.pos.resize(self.time.len(), 0);
        column.finish()
    }

    pub fn len(&self) -> usize {
        self.time.len()
    }
    pub fn is_empty(&self) -> bool {
        self.time.is_empty()
    }

    /// Number of distinct profile lists. Values in `linked` are below it.
    pub fn lists(&self) -> usize {
        self.ends.len()
    }
    /// The profiles of one list, sorted and never empty.
    pub fn profiles(&self, list: u32) -> &[u32] {
        let list = list as usize;
        let start = if list == 0 { 0 } else { self.ends[list - 1] };
        &self.lists[start..self.ends[list]]
    }
}

fn required<'a>(columns: &Columns<'a>, tag: u8) -> Result<Reader<'a>> {
    let column = columns.get(tag);
    ensure!(!column.is_empty(), "The segment has no column {tag}");
    Ok(column)
}
