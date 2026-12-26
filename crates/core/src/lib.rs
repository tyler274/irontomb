#![forbid(unsafe_code)]

pub mod continuation;
pub mod cutover_verifier;
pub mod migration;
pub mod operations;
pub mod pr;
pub mod shadow;
pub mod shadow_reporter;

#[cfg(kani)]
mod pr_kani;

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Todo,
    InProgress,
    Done,
}

impl Status {
    pub const ALL: [Self; 3] = [Self::Todo, Self::InProgress, Self::Done];

    pub fn label(self) -> &'static str {
        match self {
            Self::Todo => "To do",
            Self::InProgress => "In progress",
            Self::Done => "Done",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Issue {
    pub id: u64,
    pub title: String,
    pub description: String,
    pub status: Status,
    pub comments: Vec<String>,
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Board {
    pub issues: Vec<Issue>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup<T> {
    version: u32,
    issues: T,
}

fn nonempty(text: &str) -> Result<&str, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        Err("Text cannot be blank".into())
    } else {
        Ok(trimmed)
    }
}

impl Board {
    fn issue_mut(&mut self, id: u64) -> Result<&mut Issue, String> {
        self.issues
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| format!("Unknown issue {id}"))
    }

    pub fn create(&mut self, title: &str) -> Result<u64, String> {
        let title = nonempty(title)?;
        let max = self
            .issues
            .iter()
            .map(|issue| issue.id)
            .max()
            .unwrap_or_default();
        let id = max.checked_add(1).ok_or("Issue identifiers exhausted")?;
        self.issues.push(Issue {
            id,
            title: title.into(),
            description: String::new(),
            status: Status::Todo,
            comments: Vec::new(),
        });
        Ok(id)
    }

    pub fn edit(&mut self, id: u64, title: &str, description: &str) -> Result<(), String> {
        let title = nonempty(title)?;
        let issue = self.issue_mut(id)?;
        issue.title = title.into();
        issue.description = description.into();
        Ok(())
    }

    pub fn move_to(&mut self, id: u64, status: Status) -> Result<(), String> {
        self.issue_mut(id)?.status = status;
        Ok(())
    }

    pub fn comment(&mut self, id: u64, body: &str) -> Result<(), String> {
        self.issue_mut(id)?.comments.push(nonempty(body)?.into());
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        let mut seen = BTreeSet::new();
        for issue in &self.issues {
            if issue.id == 0 || !seen.insert(issue.id) {
                return Err("Issue identifiers must be positive and unique".into());
            }
            nonempty(&issue.title)?;
            for body in &issue.comments {
                nonempty(body)?;
            }
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string(&Backup {
            version: 1,
            issues: &self.issues,
        })
        .map_err(|e| e.to_string())
    }

    pub fn from_json(text: &str) -> Result<Self, String> {
        let backup: Backup<Vec<Issue>> = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if backup.version != 1 {
            return Err(format!("Unsupported backup version {}", backup.version));
        }
        let board = Self {
            issues: backup.issues,
        };
        board.validate()?;
        Ok(board)
    }
}
