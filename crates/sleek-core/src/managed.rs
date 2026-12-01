//! Plan edits to a Sleek-owned Markdown section without filesystem side effects.
//!
//! Embedded SHA-256 detects accidental edits; it does not authenticate a file
//! against someone who can also rewrite its marker.

use sha2::{Digest, Sha256};
use std::fmt;

const MARKER: &str = "<!-- sleek:";
const BEGIN: &str = "<!-- sleek:begin ";
const END: &str = "<!-- sleek:end ";
const SUFFIX: &str = " -->";

/// State of the target file and requested section before any edit is applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedState {
    MissingFile,
    MissingSection,
    Current,
    Outdated,
    Conflict,
}

/// An invalid caller input, rather than an unsafe or edited existing section.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedError {
    InvalidKey,
    ReservedMarkerInBody,
}

impl fmt::Display for ManagedError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey => out.write_str("managed section key must contain only ASCII letters, digits, dots, dashes, or underscores"),
            Self::ReservedMarkerInBody => out.write_str("desired section contains a reserved Sleek marker"),
        }
    }
}

impl std::error::Error for ManagedError {}

/// Reasons an existing file cannot be automatically reconciled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ManagedConflict {
    MalformedMarker,
    NestedMarkers,
    UnmatchedMarker,
    DuplicateSection,
    ModifiedBody,
}

impl fmt::Display for ManagedConflict {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::MalformedMarker => "malformed Sleek marker",
            Self::NestedMarkers => "nested Sleek markers",
            Self::UnmatchedMarker => "unmatched or mismatched Sleek marker",
            Self::DuplicateSection => "duplicated Sleek section",
            Self::ModifiedBody => "the Sleek section was edited after generation",
        })
    }
}

/// A proposed edit. No content is returned for unchanged or conflicting inputs.
#[derive(Debug, Eq, PartialEq)]
pub struct ManagedEdit {
    pub state: ManagedState,
    pub content: Option<String>,
    pub conflict: Option<ManagedConflict>,
}

/// Classify the requested section without producing replacement text.
///
/// An existing file with neither marker is unowned. Only the caller can know
/// whether both markers were removed from a file previously installed by Sleek.
pub fn inspect(
    current: Option<&str>,
    key: &str,
    desired: &str,
) -> Result<ManagedState, ManagedError> {
    Ok(evaluate(current, key, desired)?.1.state())
}

/// Build a create, append or replace plan. This function never applies an edit.
/// Bytes outside a verified owned section are preserved exactly.
pub fn reconcile(
    current: Option<&str>,
    key: &str,
    desired: &str,
) -> Result<ManagedEdit, ManagedError> {
    let (body, found) = evaluate(current, key, desired)?;
    let (content, conflict) = match &found {
        Found::MissingFile => (Some(render(key, &body, "\n")), None),
        Found::MissingSection => {
            let text = current.unwrap_or_default();
            let eol = line_ending(text);
            let mut new = text.to_owned();
            if !new.is_empty() {
                if !new.ends_with('\n') {
                    new.push_str(eol);
                }
                // Add separation without trimming or replacing any user text.
                new.push_str(eol);
            }
            new.push_str(&render(key, &body, eol));
            (Some(new), None)
        }
        Found::Outdated(section) => {
            let text = current.unwrap_or_default();
            let mut new = String::new();
            new.push_str(&text[..section.start]);
            new.push_str(&render(key, &body, section.eol));
            new.push_str(&text[section.end..]);
            (Some(new), None)
        }
        Found::Current => (None, None),
        Found::Conflict(reason) => (None, Some(*reason)),
    };
    Ok(ManagedEdit {
        state: found.state(),
        content,
        conflict,
    })
}

struct Section<'a> {
    start: usize,
    end: usize,
    eol: &'static str,
    body: &'a str,
    digest: &'a str,
}

struct OpenSection<'a> {
    key: &'a str,
    start: usize,
    body_start: usize,
    eol: &'static str,
    digest: &'a str,
}

enum Found<'a> {
    MissingFile,
    MissingSection,
    Current,
    Outdated(Section<'a>),
    Conflict(ManagedConflict),
}

impl Found<'_> {
    fn state(&self) -> ManagedState {
        match self {
            Self::MissingFile => ManagedState::MissingFile,
            Self::MissingSection => ManagedState::MissingSection,
            Self::Current => ManagedState::Current,
            Self::Outdated(_) => ManagedState::Outdated,
            Self::Conflict(_) => ManagedState::Conflict,
        }
    }
}

fn evaluate<'a>(
    current: Option<&'a str>,
    key: &str,
    desired: &str,
) -> Result<(String, Found<'a>), ManagedError> {
    if !valid_key(key) {
        return Err(ManagedError::InvalidKey);
    }
    if desired.lines().any(reserved_marker) {
        return Err(ManagedError::ReservedMarkerInBody);
    }

    let mut body = normalize(desired);
    if !body.is_empty() && !body.ends_with('\n') {
        // A terminal CR becomes part of the line ending we are adding.
        if body.ends_with('\r') {
            body.pop();
        }
        body.push('\n');
    }

    let found = match current {
        None => Found::MissingFile,
        Some(text) => match scan(text, key) {
            Err(conflict) => Found::Conflict(conflict),
            Ok(None) => Found::MissingSection,
            Ok(Some(section)) => {
                let installed = normalize(section.body);
                if sha256(&installed) != section.digest {
                    Found::Conflict(ManagedConflict::ModifiedBody)
                } else if installed == body {
                    Found::Current
                } else {
                    Found::Outdated(section)
                }
            }
        },
    };
    Ok((body, found))
}

fn scan<'a>(text: &'a str, target: &str) -> Result<Option<Section<'a>>, ManagedConflict> {
    let mut open: Option<OpenSection<'a>> = None;
    let mut result = None;
    let mut offset = 0;
    for raw in text.split_inclusive('\n') {
        let start = offset;
        offset += raw.len();
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !reserved_marker(line) {
            continue;
        }
        if let Some(marker) = line
            .strip_prefix(BEGIN)
            .and_then(|s| s.strip_suffix(SUFFIX))
        {
            let (key, digest) = marker
                .split_once(" sha256:")
                .filter(|(key, digest)| valid_key(key) && valid_digest(digest))
                .ok_or(ManagedConflict::MalformedMarker)?;
            if open.is_some() {
                return Err(ManagedConflict::NestedMarkers);
            }
            open = Some(OpenSection {
                key,
                start,
                body_start: offset,
                eol: if raw.ends_with("\r\n") { "\r\n" } else { "\n" },
                digest,
            });
        } else if let Some(key) = line.strip_prefix(END).and_then(|s| s.strip_suffix(SUFFIX)) {
            if !valid_key(key) {
                return Err(ManagedConflict::MalformedMarker);
            }
            let section = open.take().ok_or(ManagedConflict::UnmatchedMarker)?;
            if section.key != key {
                return Err(ManagedConflict::UnmatchedMarker);
            }
            if key == target {
                if result.is_some() {
                    return Err(ManagedConflict::DuplicateSection);
                }
                result = Some(Section {
                    start: section.start,
                    end: offset,
                    eol: section.eol,
                    body: &text[section.body_start..start],
                    digest: section.digest,
                });
            }
        } else {
            return Err(ManagedConflict::MalformedMarker);
        }
    }
    if open.is_some() {
        return Err(ManagedConflict::UnmatchedMarker);
    }
    Ok(result)
}

fn reserved_marker(line: &str) -> bool {
    line.trim_start().starts_with(MARKER)
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'-' | b'_'))
}

fn valid_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, b'a'..=b'f'))
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn sha256(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn line_ending(text: &str) -> &'static str {
    match text.find('\n') {
        Some(index) if index > 0 && text.as_bytes()[index - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

fn render(key: &str, body: &str, eol: &str) -> String {
    let digest = sha256(body);
    format!("{BEGIN}{key} sha256:{digest}{SUFFIX}\n{body}{END}{key}{SUFFIX}\n").replace('\n', eol)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "workflow";

    fn created(key: &str, body: &str) -> String {
        reconcile(None, key, body).unwrap().content.unwrap()
    }

    #[test]
    fn creation_and_exact_content_are_idempotent() {
        let edit = reconcile(None, KEY, "abc").unwrap();
        assert_eq!(edit.state, ManagedState::MissingFile);
        let text = edit.content.unwrap();
        assert!(text
            .contains("sha256:edeaaff3f1774ad2888673770c6d64097e391bc362d7d6fb34982ddf0efd18cb"));
        assert_eq!(inspect(Some(&text), KEY, "abc"), Ok(ManagedState::Current));
        assert_eq!(reconcile(Some(&text), KEY, "abc\n").unwrap().content, None);
        assert_eq!(created(KEY, "abc\r"), text);
    }

    #[test]
    fn appending_preserves_all_unmanaged_bytes() {
        let original = "안녕하세요\r\n\r\n[custom]: elsewhere  ";
        let edit = reconcile(Some(original), KEY, "agent instructions").unwrap();
        let text = edit.content.unwrap();
        assert_eq!(edit.state, ManagedState::MissingSection);
        assert!(text.starts_with(original));
        assert!(text.contains("\r\nagent instructions\r\n"));
        assert_eq!(
            inspect(Some(&text), KEY, "agent instructions"),
            Ok(ManagedState::Current)
        );
    }

    #[test]
    fn refreshing_changes_only_the_requested_owned_span() {
        let left = format!("prefix\n\n{}", created("other", "other rules"));
        let right = "\ntrailing notes  \r\n";
        let initial = format!("{left}{}{right}", created(KEY, "old"));
        let result = reconcile(Some(&initial), KEY, "new").unwrap();
        assert_eq!(result.state, ManagedState::Outdated);
        assert_eq!(
            result.content.unwrap(),
            format!("{left}{}{right}", created(KEY, "new"))
        );
    }

    #[test]
    fn local_edits_are_conflicts_even_if_they_match_new_output() {
        let edited = created(KEY, "old").replace("\nold\n", "\nnew\n");
        let result = reconcile(Some(&edited), KEY, "new").unwrap();
        assert_eq!(result.state, ManagedState::Conflict);
        assert_eq!(result.conflict, Some(ManagedConflict::ModifiedBody));
        assert_eq!(result.content, None);
    }

    #[test]
    fn ambiguous_markers_do_not_propose_a_write() {
        let block = created(KEY, "old");
        let examples = [
            (format!("{block}{block}"), ManagedConflict::DuplicateSection),
            (
                block.lines().take(2).collect::<Vec<_>>().join("\n"),
                ManagedConflict::UnmatchedMarker,
            ),
            (
                format!("{END}{KEY}{SUFFIX}\n"),
                ManagedConflict::UnmatchedMarker,
            ),
            (
                block.replace("sha256:", "sha1:"),
                ManagedConflict::MalformedMarker,
            ),
            (
                block.replace("\nold\n", &format!("\n{}\n", created("other", "nested"))),
                ManagedConflict::NestedMarkers,
            ),
        ];
        for (file, reason) in examples {
            let result = reconcile(Some(&file), KEY, "new").unwrap();
            assert_eq!(result.state, ManagedState::Conflict);
            assert_eq!(result.conflict, Some(reason));
            assert!(result.content.is_none());
        }
    }

    #[test]
    fn invalid_keys_and_reserved_markers_in_desired_text_are_rejected() {
        assert_eq!(
            inspect(None, "invalid key", "text"),
            Err(ManagedError::InvalidKey)
        );
        assert_eq!(
            reconcile(None, KEY, "  <!-- sleek:end workflow -->"),
            Err(ManagedError::ReservedMarkerInBody)
        );
    }
}
