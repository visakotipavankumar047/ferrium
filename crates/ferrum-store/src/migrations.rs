use ferrum_types::FerrumError;
use rusqlite::Connection;

const MIGRATION_0001: &str = include_str!("../migrations/0001_initial.sql");

pub fn run_migrations(conn: &Connection) -> Result<(), FerrumError> {
    let version: u32 = conn
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| FerrumError::DbMigrationFailed(e.to_string()))?;

    if version < 1 {
        conn.execute_batch(MIGRATION_0001)
            .map_err(|e| FerrumError::DbMigrationFailed(e.to_string()))?;
        conn.pragma_update(None, "user_version", 1)
            .map_err(|e| FerrumError::DbMigrationFailed(e.to_string()))?;
    }
    Ok(())
}
