//! Dedupe by Telegram's file unique id: one file forwarded through ten chats is copied once.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The unique ids already planned or copied.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dedupe {
    seen: BTreeSet<String>,
}

impl Dedupe {
    /// An empty set.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Remember `unique_id`; `true` when it was new.
    pub fn insert(&mut self, unique_id: &str) -> bool {
        self.seen.insert(unique_id.to_owned())
    }

    /// Whether `unique_id` was seen.
    #[must_use]
    pub fn contains(&self, unique_id: &str) -> bool {
        self.seen.contains(unique_id)
    }

    /// How many ids are remembered.
    #[must_use]
    pub fn len(&self) -> usize {
        self.seen.len()
    }

    /// No id yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_insert_of_the_same_id_is_a_duplicate() {
        let mut d = Dedupe::new();
        assert!(d.insert("AgAD1"));
        assert!(!d.insert("AgAD1"));
        assert!(d.insert("AgAD2"));
        assert_eq!(d.len(), 2);
        assert!(d.contains("AgAD2"));
    }
}
