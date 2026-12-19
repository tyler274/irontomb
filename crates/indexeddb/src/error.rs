use irontomb_core::operations::Error as CoreError;
use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StoreError {
    Stale { current: u64 },
    Quota,
    Upgrade,
    Missing,
    Corrupt,
    Core(CoreError),
    IndexedDb(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stale { current } => write!(f, "stale snapshot; current revision {current}"),
            Self::Quota => write!(f, "quota exceeded"),
            Self::Upgrade => write!(f, "schema upgrade failed"),
            Self::Missing => write!(f, "workspace not found"),
            Self::Corrupt => write!(f, "stored workspace is corrupt"),
            Self::Core(error) => write!(f, "workspace command rejected: {error:?}"),
            Self::IndexedDb(message) => write!(f, "indexeddb: {message}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<CoreError> for StoreError {
    fn from(error: CoreError) -> Self {
        match error {
            CoreError::Stale { current } => Self::Stale { current },
            other => Self::Core(other),
        }
    }
}
