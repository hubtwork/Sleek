//! Typed signals explicitly recorded for later review, never instructions.

use std::str::FromStr;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Category {
    ContextMissing,
    WorkflowMismatch,
    ToolFriction,
    VerificationGap,
    Other,
}

impl Category {
    pub const OPTIONS: &str =
        "context_missing, workflow_mismatch, tool_friction, verification_gap, other";

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ContextMissing => "context_missing",
            Self::WorkflowMismatch => "workflow_mismatch",
            Self::ToolFriction => "tool_friction",
            Self::VerificationGap => "verification_gap",
            Self::Other => "other",
        }
    }
}

impl FromStr for Category {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "context_missing" => Ok(Self::ContextMissing),
            "workflow_mismatch" => Ok(Self::WorkflowMismatch),
            "tool_friction" => Ok(Self::ToolFriction),
            "verification_gap" => Ok(Self::VerificationGap),
            "other" => Ok(Self::Other),
            _ => Err("unknown feedback category"),
        }
    }
}

/// A local review handle, unrelated to any host identifier.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Id(String);

impl Id {
    pub fn from_instant(unix_ns: u128) -> Self {
        Self(format!("{unix_ns:032x}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Id {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.len() == 32
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            Ok(Self(value.into()))
        } else {
            Err("invalid feedback ID")
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: Id,
    pub timestamp_unix_ms: u64,
    pub category: Category,
}

impl Entry {
    pub fn new(category: Category, unix_ms: u64, unix_ns: u128) -> Self {
        Self {
            id: Id::from_instant(unix_ns),
            timestamp_unix_ms: unix_ms,
            category,
        }
    }
}

/// Manual cleanup; do not silently evict explicit user input.
pub const MAX_ENTRIES: usize = 1_000;
