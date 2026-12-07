//! Local, bounded JSONL journal. Only fixed-schema completion events are serialized.
mod codex;

pub use codex::is_bash_completion;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use sleek_core::observability::{CodexBashCompleted, Event, JournalEvent, Operation, Outcome};
use sleek_core::workspace::CloseBlocker;
use std::cmp::Reverse;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

const SCHEMA_VERSION: u8 = 1;
const DAY_MS: u64 = 86_400_000;
pub const DEFAULT_RETENTION_DAYS: u64 = 30;
pub const MAX_RETENTION_DAYS: u64 = 90;
const SEGMENT_BYTES: u64 = 256 * 1024;
const JOURNAL_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SEGMENTS: usize = 64;
const MAX_ROW_BYTES: u64 = 512;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CliRecord {
    schema_version: u8,
    timestamp_unix_ms: u64,
    sleek_version: String,
    operation: String,
    outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    duration_ms: u64,
}

impl From<Event> for CliRecord {
    fn from(event: Event) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            timestamp_unix_ms: event.timestamp_unix_ms,
            sleek_version: event.sleek_version,
            operation: event.operation.as_str().into(),
            outcome: event.outcome.as_str().into(),
            reason: match event.outcome {
                Outcome::Blocked(reason) => Some(reason.as_str().into()),
                _ => None,
            },
            duration_ms: event.duration_ms,
        }
    }
}

impl CliRecord {
    fn into_event(self) -> Option<Event> {
        if self.schema_version != SCHEMA_VERSION || !valid_version(&self.sleek_version) {
            return None;
        }
        let operation = Operation::parse(&self.operation)?;
        let outcome = match (self.outcome.as_str(), self.reason) {
            ("blocked", Some(reason))
                if matches!(
                    operation,
                    Operation::WorkspaceClose | Operation::WorkspaceClosePreview
                ) =>
            {
                Outcome::Blocked(CloseBlocker::parse(&reason)?)
            }
            (outcome, None) => Outcome::parse(outcome)?,
            _ => return None,
        };
        Some(Event {
            timestamp_unix_ms: self.timestamp_unix_ms,
            sleek_version: self.sleek_version,
            operation,
            outcome,
            duration_ms: self.duration_ms,
        })
    }
}

fn valid_version(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+'))
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CodexRecord {
    schema_version: u8,
    timestamp_unix_ms: u64,
    sleek_version: String,
    event: String,
    source: String,
    tool_family: String,
}

impl From<CodexBashCompleted> for CodexRecord {
    fn from(event: CodexBashCompleted) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            timestamp_unix_ms: event.timestamp_unix_ms,
            sleek_version: event.sleek_version,
            event: "tool.completed".into(),
            source: "codex_hook".into(),
            tool_family: "shell".into(),
        }
    }
}

impl CodexRecord {
    fn into_event(self) -> Option<CodexBashCompleted> {
        if self.schema_version != SCHEMA_VERSION
            || !valid_version(&self.sleek_version)
            || self.event != "tool.completed"
            || self.source != "codex_hook"
            || self.tool_family != "shell"
        {
            return None;
        }
        Some(CodexBashCompleted {
            timestamp_unix_ms: self.timestamp_unix_ms,
            sleek_version: self.sleek_version,
        })
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Record(WireRecord);

#[derive(Debug, Deserialize, Serialize)]
#[serde(untagged)]
enum WireRecord {
    Cli(CliRecord),
    Codex(CodexRecord),
}

impl From<JournalEvent> for Record {
    fn from(event: JournalEvent) -> Self {
        Self(match event {
            JournalEvent::Cli(event) => WireRecord::Cli(event.into()),
            JournalEvent::CodexBash(event) => WireRecord::Codex(event.into()),
        })
    }
}

impl Record {
    fn into_event(self) -> Option<JournalEvent> {
        match self.0 {
            WireRecord::Cli(event) => event.into_event().map(JournalEvent::Cli),
            WireRecord::Codex(event) => event.into_event().map(JournalEvent::CodexBash),
        }
    }
}

pub struct Snapshot {
    pub events: Vec<JournalEvent>,
    pub malformed_rows: usize,
}

pub struct LocalJournal {
    home: PathBuf,
    retention_days: u64,
}

struct Segment {
    name: String,
    bytes: u64,
}

impl LocalJournal {
    pub fn new(home: PathBuf, retention_days: u64) -> Self {
        let retention_days = if (1..=MAX_RETENTION_DAYS).contains(&retention_days) {
            retention_days
        } else {
            DEFAULT_RETENTION_DAYS
        };
        Self {
            home,
            retention_days,
        }
    }

    pub fn append(&self, event: impl Into<JournalEvent>) -> io::Result<()> {
        let event = event.into();
        let root = self
            .root(true)?
            .ok_or_else(|| io::Error::other("journal directory missing"))?;
        let _guard = lock(&root)?;
        let day = event.timestamp_unix_ms() / DAY_MS;
        let today = iso_date(day);
        let cutoff = iso_date(day.saturating_sub(self.retention_days - 1));
        prune(&root, &cutoff)?;
        let segments = segments(&root)?;
        let bytes = row(event)?;
        let mut sequence = 0;
        let mut reused = false;
        if let Some(latest) = segments
            .iter()
            .rev()
            .find(|segment| segment.name.starts_with(&today))
        {
            sequence = latest.name[11..17]
                .parse::<u32>()
                .map_err(io::Error::other)?;
            if latest.bytes <= SEGMENT_BYTES {
                let mut file = open_regular(&root.join(&latest.name), true, false)?;
                if let Some(end) = repair_tail(&mut file)? {
                    if end + bytes.len() as u64 <= SEGMENT_BYTES {
                        enforce_limits(&root, &latest.name, bytes.len() as u64, 0)?;
                        file.write_all(&bytes)?;
                        reused = true;
                    }
                }
            }
            if !reused {
                sequence += 1;
            }
        }
        if !reused {
            if sequence > 999_999 {
                return Err(io::Error::other("journal segment sequence exhausted"));
            }
            let name = format!("{today}-{sequence:06}.jsonl");
            enforce_limits(&root, &name, bytes.len() as u64, 1)?;
            open_regular(&root.join(&name), true, true)?.write_all(&bytes)?;
        }
        Ok(())
    }

    /// Query does not create a journal or mutate segment contents.
    pub fn snapshot(&self, now_unix_ms: u64) -> io::Result<Snapshot> {
        let mut result = Snapshot {
            events: Vec::new(),
            malformed_rows: 0,
        };
        let Some(root) = self.root(false)? else {
            return Ok(result);
        };
        let captured = {
            let _guard = lock(&root)?;
            let mut captured = Vec::new();
            let day = now_unix_ms / DAY_MS;
            let cutoff = iso_date(day.saturating_sub(self.retention_days - 1));
            let mut bytes_available = JOURNAL_BYTES;
            for segment in segments(&root)?.into_iter().rev().take(MAX_SEGMENTS) {
                if segment.name[..10] < cutoff[..] {
                    break;
                }
                if segment.bytes > SEGMENT_BYTES || segment.bytes > bytes_available {
                    result.malformed_rows += 1;
                    continue;
                }
                bytes_available -= segment.bytes;
                let mut bytes = Vec::new();
                open_regular(&root.join(&segment.name), false, false)?
                    .take(segment.bytes + 1)
                    .read_to_end(&mut bytes)?;
                captured.push((segment, bytes));
            }
            captured
        };
        // Decode fixed-schema records from an immutable bounded copy so writers
        // need not wait on JSON parsing and timestamp sorting.
        for (segment, bytes) in captured {
            // Reverse lines so identical-time records preserve append order (newest first).
            let (body, tail) = match bytes.iter().rposition(|byte| *byte == b'\n') {
                Some(last) => (&bytes[..last], &bytes[last + 1..]),
                None => (&[][..], &bytes[..]),
            };
            result.malformed_rows += usize::from(!tail.is_empty());
            if bytes.contains(&b'\n') {
                for line in body.rsplit(|byte| *byte == b'\n') {
                    let event = (line.len() as u64 <= MAX_ROW_BYTES)
                        .then(|| serde_json::from_slice::<Record>(line).ok())
                        .flatten()
                        .and_then(Record::into_event)
                        .filter(|event| {
                            iso_date(event.timestamp_unix_ms() / DAY_MS) == segment.name[..10]
                        });
                    if let Some(event) = event {
                        result.events.push(event);
                    } else {
                        result.malformed_rows += 1;
                    }
                }
            }
        }
        result
            .events
            .sort_by_key(|event| Reverse(event.timestamp_unix_ms()));
        Ok(result)
    }

    fn root(&self, create: bool) -> io::Result<Option<PathBuf>> {
        if !real_dir(&self.home)? {
            if !create {
                return Ok(None);
            }
            let mut builder = private_dir_builder();
            builder.recursive(true).create(&self.home)?;
            real_dir(&self.home)?;
        }
        let state = self.home.join("state");
        let root = state.join("events");
        for dir in [&state, &root] {
            if !real_dir(dir)? {
                if !create {
                    return Ok(None);
                }
                match private_dir_builder().create(dir) {
                    Ok(()) => {}
                    Err(error)
                        if error.kind() == io::ErrorKind::AlreadyExists && real_dir(dir)? => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(Some(root))
    }
}

fn row(event: JournalEvent) -> io::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(&Record::from(event)).map_err(io::Error::other)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn real_dir(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(true),
        Ok(_) => Err(io::Error::other(
            "journal directory cannot be a symlink or file",
        )),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn private_dir_builder() -> DirBuilder {
    let mut builder = DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
}

fn open_regular(path: &Path, write: bool, fresh: bool) -> io::Result<File> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => {
            return Err(io::Error::other("journal path is not a regular file"))
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut options = OpenOptions::new();
    options.read(true).write(write).create_new(fresh);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("journal path is not a regular file"));
    }
    Ok(file)
}

struct JournalLock(File);

impl Drop for JournalLock {
    fn drop(&mut self) {
        // Windows can defer releasing a lock when its handle is only closed.
        // Unlock before closing so the next writer can proceed immediately.
        let _ = FileExt::unlock(&self.0);
    }
}

fn lock(root: &Path) -> io::Result<JournalLock> {
    let path = root.join("journal.lock");
    let file = match open_regular(&path, true, true) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            open_regular(&path, true, false)?
        }
        Err(error) => return Err(error),
    };
    let contended = fs2::lock_contended_error().raw_os_error();
    for _ in 0..25 {
        match FileExt::try_lock_exclusive(&file) {
            Ok(()) => return Ok(JournalLock(file)),
            Err(error) if error.raw_os_error() == contended => {
                thread::sleep(Duration::from_millis(10))
            }
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(io::ErrorKind::WouldBlock, "journal is busy"))
}

fn repair_tail(file: &mut File) -> io::Result<Option<u64>> {
    let end = file.seek(SeekFrom::End(0))?;
    if end == 0 {
        return Ok(Some(0));
    }
    let start = end.saturating_sub(MAX_ROW_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut tail = Vec::new();
    file.take(end - start).read_to_end(&mut tail)?;
    let len = if let Some(last) = tail.iter().rposition(|byte| *byte == b'\n') {
        start + last as u64 + 1
    } else if start == 0 {
        0
    } else {
        return Ok(None);
    };
    if len != end {
        file.set_len(len)?;
    }
    file.seek(SeekFrom::Start(len))?;
    Ok(Some(len))
}

fn segments(root: &Path) -> io::Result<Vec<Segment>> {
    let mut segments = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !segment_name(&name) || !entry.file_type()?.is_file() {
            continue;
        }
        segments.push(Segment {
            name,
            bytes: entry.metadata()?.len(),
        });
    }
    segments.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(segments)
}

fn segment_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    bytes.len() == 23
        && bytes.ends_with(b".jsonl")
        && bytes[..17].iter().enumerate().all(|(i, byte)| {
            if matches!(i, 4 | 7 | 10) {
                *byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
}

fn prune(root: &Path, cutoff: &str) -> io::Result<()> {
    for segment in segments(root)? {
        if &segment.name[..10] < cutoff {
            fs::remove_file(root.join(segment.name))?;
        } else {
            break;
        }
    }
    Ok(())
}

fn enforce_limits(
    root: &Path,
    newest: &str,
    additional_bytes: u64,
    additional_segments: usize,
) -> io::Result<()> {
    let segments = segments(root)?;
    let mut bytes = segments.iter().fold(additional_bytes, |sum, segment| {
        sum.saturating_add(segment.bytes)
    });
    let mut count = segments.len() + additional_segments;
    for segment in segments {
        if bytes <= JOURNAL_BYTES && count <= MAX_SEGMENTS {
            break;
        }
        if segment.name != newest {
            fs::remove_file(root.join(segment.name))?;
            bytes = bytes.saturating_sub(segment.bytes);
            count -= 1;
        }
    }
    Ok(())
}

/// Convert a Unix day number to UTC calendar date without platform-local timezone state.
fn iso_date(unix_day: u64) -> String {
    let z = i64::try_from(unix_day).unwrap_or(i64::MAX - 719_468) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "sleek-journal-test-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT.fetch_add(1, Ordering::Relaxed),
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn journal(&self) -> LocalJournal {
            LocalJournal::new(self.0.clone(), DEFAULT_RETENTION_DAYS)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn event(day: u64, duration_ms: u64) -> Event {
        Event {
            timestamp_unix_ms: day * DAY_MS,
            sleek_version: "0.2.0".into(),
            operation: Operation::WorkspaceClosePreview,
            outcome: Outcome::Blocked(CloseBlocker::LocalFiles),
            duration_ms,
        }
    }

    #[test]
    fn reads_an_unchanged_v030_record_alongside_a_codex_record() {
        let fixture = Fixture::new();
        let journal = fixture.journal();
        let day = 20_000;
        let timestamp = day * DAY_MS;
        let root = journal.root(true).unwrap().unwrap();
        let original = format!(
            r#"{{"schema_version":1,"timestamp_unix_ms":{timestamp},"sleek_version":"0.3.0","operation":"workspace_close_preview","outcome":"blocked","reason":"local_files","duration_ms":42}}"#
        );
        let path = root.join(format!("{}-000000.jsonl", iso_date(day)));
        fs::write(&path, format!("{original}\n")).unwrap();
        journal
            .append(JournalEvent::CodexBash(CodexBashCompleted {
                timestamp_unix_ms: timestamp,
                sleek_version: "0.3.0".into(),
            }))
            .unwrap();
        let snapshot = journal.snapshot(timestamp).unwrap();
        assert_eq!(snapshot.malformed_rows, 0);
        assert_eq!(snapshot.events.len(), 2);
        assert!(matches!(&snapshot.events[0], JournalEvent::CodexBash(_)));
        assert_eq!(
            snapshot.events[1],
            Event {
                sleek_version: "0.3.0".into(),
                ..event(day, 42)
            }
            .into()
        );
        assert!(fs::read_to_string(path)
            .unwrap()
            .starts_with(&format!("{original}\n")));
    }

    #[test]
    fn utc_date_format_covers_leap_year() {
        assert_eq!(iso_date(0), "1970-01-01");
        assert_eq!(iso_date(19_782), "2024-02-29");
        assert!(segment_name("2024-02-29-000001.jsonl"));
        assert!(!segment_name("2024-02-29-../../a.jsonl"));
    }

    #[test]
    fn append_repairs_torn_tail_and_query_skips_bad_full_row() {
        let fixture = Fixture::new();
        let journal = fixture.journal();
        let day = 20_000;
        assert!(journal.snapshot(day * DAY_MS).unwrap().events.is_empty());
        assert!(!fixture.0.join("state").exists());
        journal.append(event(day, 33)).unwrap();
        let root = journal.root(false).unwrap().unwrap();
        let first = root.join(format!("{}-000000.jsonl", iso_date(day)));
        OpenOptions::new()
            .append(true)
            .open(&first)
            .unwrap()
            .write_all(b"not-json\n{\"schema_version\":")
            .unwrap();
        let before = journal.snapshot(day * DAY_MS).unwrap();
        assert_eq!((before.events.len(), before.malformed_rows), (1, 2));
        journal.append(event(day, 44)).unwrap();
        let after = journal.snapshot(day * DAY_MS).unwrap();
        assert_eq!((after.events.len(), after.malformed_rows), (2, 1));
        assert_eq!(after.events[0], event(day, 44).into());
        assert_eq!(after.events[1], event(day, 33).into());
    }

    #[test]
    fn unreadable_tail_rotates_and_caps_total_segment_bytes() {
        let fixture = Fixture::new();
        let journal = fixture.journal();
        let day = 20_000;
        journal.append(event(day, 1)).unwrap();
        let root = journal.root(false).unwrap().unwrap();
        let first = root.join(format!("{}-000000.jsonl", iso_date(day)));
        OpenOptions::new()
            .append(true)
            .open(first)
            .unwrap()
            .write_all(&[b'x'; MAX_ROW_BYTES as usize + 1])
            .unwrap();
        journal.append(event(day, 2)).unwrap();
        assert!(root
            .join(format!("{}-000001.jsonl", iso_date(day)))
            .exists());
        for sequence in 2..=33 {
            let full = root.join(format!("{}-{sequence:06}.jsonl", iso_date(day)));
            File::create(full).unwrap().set_len(SEGMENT_BYTES).unwrap();
        }
        journal.append(event(day, 3)).unwrap();
        let present = segments(&root).unwrap();
        assert!(present.iter().map(|segment| segment.bytes).sum::<u64>() <= JOURNAL_BYTES);
        assert_eq!(
            present.last().unwrap().name,
            format!("{}-000034.jsonl", iso_date(day))
        );
    }

    #[test]
    fn retention_prunes_only_owned_files_on_write() {
        let fixture = Fixture::new();
        let journal = LocalJournal::new(fixture.0.clone(), 2);
        let day = 20_000;
        journal.append(event(day - 2, 11)).unwrap();
        journal.append(event(day - 1, 12)).unwrap();
        let root = journal.root(false).unwrap().unwrap();
        let neighbor = root.join("notes.jsonl");
        fs::write(&neighbor, "user data").unwrap();
        assert_eq!(journal.snapshot(day * DAY_MS).unwrap().events.len(), 1);
        assert!(root
            .join(format!("{}-000000.jsonl", iso_date(day - 2)))
            .is_file());
        journal.append(event(day, 13)).unwrap();
        assert!(neighbor.is_file());
        assert_eq!(segments(&root).unwrap().len(), 2);
    }

    #[test]
    fn concurrent_appends_remain_separate_complete_rows() {
        let fixture = Fixture::new();
        let day = 20_000;
        let start = std::sync::Barrier::new(5);
        std::thread::scope(|scope| {
            for worker in 0..5 {
                let journal = fixture.journal();
                let start = &start;
                scope.spawn(move || {
                    start.wait();
                    for i in 0..5 {
                        journal.append(event(day, worker * 5 + i)).unwrap();
                    }
                });
            }
        });
        let snapshot = fixture.journal().snapshot(day * DAY_MS).unwrap();
        assert_eq!(snapshot.malformed_rows, 0);
        let mut values: Vec<_> = snapshot
            .events
            .iter()
            .map(|event| match event {
                JournalEvent::Cli(event) => event.duration_ms,
                _ => panic!("unexpected host event"),
            })
            .collect();
        values.sort_unstable();
        assert_eq!(values, (0..25).collect::<Vec<_>>());
    }
}
