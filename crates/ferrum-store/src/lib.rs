//! SQLite persistence, schema migrations, generation staging/activation, and vector BLOB codec.

mod chunks;
mod conversations;
mod db;
mod documents;
mod evaluation;
mod jobs;
mod migrations;
mod vectors;

pub use db::{Store, map_sql_err, now_utc};
pub use vectors::{decode_vector, encode_vector};
