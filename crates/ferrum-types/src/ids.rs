use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

static COUNTER: AtomicU64 = AtomicU64::new(1);

fn next_uuid_string() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed) as u128;
    let pid = std::process::id() as u128;

    let mut mixed = nanos ^ (seq.wrapping_mul(0x9E37_79B9_7F4A_7C15_9E37_79B9_7F4A_7C15));
    mixed ^= pid.rotate_left(48);
    // SplitMix-style avalanche so consecutive IDs stay well-distributed.
    let mut bytes = mixed.to_le_bytes();
    let hi = ((seq as u64) ^ (nanos as u64)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    bytes[8..16].copy_from_slice(&hi.to_le_bytes());

    // Set RFC 4122 version 4 & variant bits.
    bytes[6] = (bytes[6] & 0x0F) | 0x40;
    bytes[8] = (bytes[8] & 0x3F) | 0x80;

    Uuid::from_bytes(bytes).to_string()
}

macro_rules! define_id {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            /// Creates a new unique identifier.
            pub fn new() -> Self {
                Self(next_uuid_string())
            }

            pub fn from_string(value: impl Into<String>) -> Self {
                Self(value.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
    };
}

define_id!(CollectionId);
define_id!(DocumentId);
define_id!(GenerationId);
define_id!(ChunkId);
define_id!(JobId);
define_id!(ConversationId);
define_id!(MessageId);
define_id!(RunId);
define_id!(EvalRunId);
define_id!(SpecId);
define_id!(RequestId);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_valid_uuid_text() {
        let a = DocumentId::new();
        let b = DocumentId::new();
        assert_ne!(a, b);
        assert_eq!(a.as_str().len(), 36);
        assert!(Uuid::parse_str(a.as_str()).is_ok());
    }
}
