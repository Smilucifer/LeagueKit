use super::{match_key, write::consistent_id};
use rusqlite::{params, Connection, Result, Transaction, TransactionBehavior};
use std::collections::HashSet;

#[cfg(test)]
mod tests;

pub(super) fn initialize(conn: &mut Connection) -> Result<()> {
    initialize_with_backup(conn, |_| Ok(()))
}

pub(super) fn initialize_with_backup<E: From<rusqlite::Error>>(
    conn: &mut Connection,
    backup: impl FnOnce(&Transaction<'_>) -> Result<(), E>,
) -> Result<(), E> {
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;",
    )?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let legacy: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('matches') WHERE name = 'game_id' AND pk = 1)",
        [],
        |row| row.get(0),
    )?;
    if legacy {
        backup(&tx)?;
    }
    apply(&tx, legacy)?;
    tx.commit()?;
    conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")?;
    Ok(())
}

fn apply(tx: &Transaction<'_>, legacy: bool) -> Result<()> {
    if legacy {
        tx.execute_batch(
            "DROP INDEX IF EXISTS idx_mp_puuid_queue_time;
             DROP INDEX IF EXISTS idx_mp_puuid_time;
             ALTER TABLE matches RENAME TO legacy_matches;
             ALTER TABLE match_participants RENAME TO legacy_participants;",
        )?;
    }
    let needs_roster_check: bool = tx.query_row(
        "SELECT NOT EXISTS (SELECT 1 FROM sqlite_master WHERE name='pending_match_rosters')",
        [],
        |row| row.get(0),
    )?;
    tx.execute_batch(
        r#"
            CREATE TABLE IF NOT EXISTS matches (
                match_key TEXT NOT NULL PRIMARY KEY,
                game_id INTEGER NOT NULL,
                queue_id INTEGER NOT NULL,
                game_creation_ms INTEGER NOT NULL,
                game_duration_sec INTEGER NOT NULL,
                game_mode TEXT NOT NULL,
                data_source TEXT NOT NULL,
                match_json TEXT NOT NULL,
                fetched_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS match_participants (
                match_key TEXT NOT NULL REFERENCES matches(match_key) ON DELETE CASCADE,
                puuid TEXT NOT NULL,
                queue_id INTEGER NOT NULL,
                game_creation_ms INTEGER NOT NULL,
                game_duration_sec INTEGER NOT NULL,
                champion_id INTEGER NOT NULL,
                team_id INTEGER NOT NULL,
                win INTEGER NOT NULL,
                kills INTEGER NOT NULL,
                deaths INTEGER NOT NULL,
                assists INTEGER NOT NULL,
                spell1_id INTEGER NOT NULL,
                spell2_id INTEGER NOT NULL,
                PRIMARY KEY (match_key, puuid)
            );

            CREATE TABLE IF NOT EXISTS pending_match_rosters (
                match_key TEXT PRIMARY KEY REFERENCES matches(match_key) ON DELETE CASCADE
            );
        "#,
    )?;
    if legacy {
        migrate_matches(tx)?;
    } else if needs_roster_check {
        check_previous_match_keys(tx)?;
    }

    // Build indexes after dropping the legacy tables, which used the same index names.
    tx.execute_batch(
        r#"
            CREATE INDEX IF NOT EXISTS idx_matches_game_time
                ON matches (game_id, game_creation_ms);

            CREATE INDEX IF NOT EXISTS idx_mp_puuid_queue_time
                ON match_participants (puuid, queue_id, game_creation_ms DESC, match_key DESC);

            CREATE INDEX IF NOT EXISTS idx_mp_puuid_time
                ON match_participants (puuid, game_creation_ms DESC, match_key DESC);

            CREATE TABLE IF NOT EXISTS ranked_tier_cache (
                puuid TEXT PRIMARY KEY,
                tier TEXT NOT NULL,
                division TEXT NOT NULL,
                lp INTEGER NOT NULL,
                numeric_score REAL,
                fetched_at_ms INTEGER NOT NULL,
                games INTEGER NOT NULL DEFAULT 0,
                source_kind TEXT NOT NULL DEFAULT 'legacy',
                parser_version INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS player_notes (
                puuid TEXT PRIMARY KEY,
                note TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS annual_sync_log (
                puuid TEXT NOT NULL,
                year INTEGER NOT NULL,
                last_sync_ms INTEGER NOT NULL,
                last_deep_sync_ms INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (puuid, year)
            );

            CREATE TABLE IF NOT EXISTS annual_daily_quota (
                day_key TEXT NOT NULL,
                puuid TEXT NOT NULL,
                recorded_at_ms INTEGER NOT NULL,
                PRIMARY KEY (day_key, puuid)
            );
        "#,
    )?;

    for (column, definition) in [
        ("games", "INTEGER NOT NULL DEFAULT 0"),
        ("source_kind", "TEXT NOT NULL DEFAULT 'legacy'"),
        ("parser_version", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        let present: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('ranked_tier_cache') WHERE name = ?1)",
            [column],
            |row| row.get(0),
        )?;
        if !present {
            tx.execute_batch(&format!(
                "ALTER TABLE ranked_tier_cache ADD COLUMN {column} {definition}"
            ))?;
        }
    }
    Ok(())
}

// A mismatched platform suffix can claim another row's real match key.
// Keep the full source rows keyed by their original game_id, outside all live
// queries (including platformless candidate matching and player-only joins).
fn quarantine(tx: &Transaction<'_>, key: &str) -> Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS quarantined_matches AS SELECT * FROM matches WHERE 0;
         CREATE TABLE IF NOT EXISTS quarantined_participants AS
            SELECT m.game_id,p.* FROM matches m JOIN match_participants p USING(match_key) WHERE 0;",
    )?;
    tx.execute(
        "INSERT INTO quarantined_matches SELECT * FROM matches WHERE match_key=?1",
        [key],
    )?;
    tx.execute(
        "INSERT INTO quarantined_participants SELECT m.game_id,p.*
         FROM matches m JOIN match_participants p USING(match_key) WHERE m.match_key=?1",
        [key],
    )?;
    tx.execute("DELETE FROM match_participants WHERE match_key=?1", [key])?;
    tx.execute("DELETE FROM matches WHERE match_key=?1", [key])?;
    Ok(())
}

// SQLite projects just the identities, using null for unusable members. Do
// not deserialize the full historical payload or require newer optional fields.
const ROSTER_IDS: &str = "
    CASE WHEN json_valid(match_json) THEN
        CASE WHEN json_array_length(match_json, '$.participants') > 0 THEN (
            SELECT json_group_array(CASE WHEN type='object' THEN
                CASE WHEN json_type(value,'$.puuid')='text'
                      AND json_type(value,'$.teamId')='integer'
                      AND json_extract(value,'$.teamId')>0
                    THEN json_extract(value,'$.puuid') END END)
            FROM json_each(match_json, '$.participants')
        ) END
    END";

fn roster_size(ids: &str) -> Option<usize> {
    let players: Vec<String> = serde_json::from_str(ids).ok()?;
    let mut unique = HashSet::with_capacity(players.len());
    (!players.is_empty()
        && players
            .iter()
            .all(|p| !p.trim().is_empty() && unique.insert(p)))
    .then_some(players.len())
}

// Earlier match_key builds may have accepted a bad key or retained a mixed
// index without a marker. Run this scan once, never on an ordinary restart.
fn check_previous_match_keys(tx: &Transaction<'_>) -> Result<()> {
    let mut read = tx.prepare(&format!(
        "SELECT match_key, game_id, game_creation_ms, {ROSTER_IDS},
                (SELECT COUNT(*) FROM match_participants WHERE match_key=m.match_key)
         FROM matches AS m"
    ))?;
    let mut pending = tx.prepare("INSERT INTO pending_match_rosters VALUES (?1)")?;
    let mut conflicts = Vec::new();
    let mut rows = read.query([])?;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let game_id: i64 = row.get(1)?;
        let valid_key = if key.starts_with("unknown:") {
            key == match_key("", game_id, row.get(2)?)
        } else {
            consistent_id(&key, game_id)
        };
        if !valid_key {
            conflicts.push(key);
            continue;
        }
        let ids: Option<String> = row.get(3)?;
        if ids.as_deref().and_then(roster_size) != Some(row.get(4)?) {
            pending.execute([key])?;
        }
    }
    drop(rows);
    for key in conflicts {
        quarantine(tx, &key)?;
    }
    Ok(())
}

/// Preserve the original payload. Different shards can share game IDs, but
/// another indexed participant with the same time and queue may be evidence of
/// a truncated refresh on the same shard. Retain those links until verified.
fn migrate_matches(tx: &Transaction<'_>) -> Result<()> {
    let mut read = tx.prepare(&format!(
        "SELECT game_id, game_creation_ms,
                CASE WHEN json_valid(match_json) THEN json_extract(match_json, '$.platformMatchId') END,
                {ROSTER_IDS}, queue_id
         FROM legacy_matches ORDER BY game_id LIMIT 64",
    ))?;
    let mut copy_match = tx.prepare(
        "INSERT INTO matches (match_key, game_id, queue_id, game_creation_ms, game_duration_sec,
                              game_mode, data_source, match_json, fetched_at_ms)
         SELECT ?1, game_id, queue_id, game_creation_ms, game_duration_sec,
                game_mode, data_source, match_json, fetched_at_ms
         FROM legacy_matches WHERE game_id = ?2",
    )?;
    let mut copy_players = tx.prepare(
        "INSERT INTO match_participants (
             match_key, puuid, queue_id, game_creation_ms, game_duration_sec,
             champion_id, team_id, win, kills, deaths, assists, spell1_id, spell2_id
         )
         SELECT ?1, puuid, queue_id, game_creation_ms, game_duration_sec,
                champion_id, team_id, win, kills, deaths, assists, spell1_id, spell2_id
         FROM legacy_participants
         WHERE game_id = ?2 AND (?3 IS NULL OR (game_creation_ms=?4 AND queue_id=?5)
             OR puuid IN (SELECT value FROM json_each(?3)))",
    )?;
    let mut pending = tx.prepare("INSERT INTO pending_match_rosters VALUES (?1)")?;
    // Finish reading each batch before deleting from its source. Freed JSON pages
    // can then serve the next batch, while rollback still covers the entire upgrade.
    let mut release_players = tx.prepare("DELETE FROM legacy_participants WHERE game_id <= ?1")?;
    let mut release_matches = tx.prepare("DELETE FROM legacy_matches WHERE game_id <= ?1")?;
    loop {
        let mut rows = read.query([])?;
        let mut last = None;
        while let Some(row) = rows.next()? {
            let game_id: i64 = row.get(0)?;
            last = Some(game_id);
            let platform: Option<String> = row.get(2)?;
            let platform = platform.as_deref().unwrap_or_default();
            let creation: i64 = row.get(1)?;
            let conflict = !consistent_id(platform, game_id);
            let key = if conflict {
                format!("conflict:{game_id}")
            } else {
                match_key(platform, game_id, creation)
            };
            copy_match.execute(params![key, game_id])?;
            let ids: Option<String> = row.get(3)?;
            let count = ids.as_deref().filter(|_| !conflict).and_then(roster_size);
            let copied = copy_players.execute(params![
                key,
                game_id,
                ids.filter(|_| count.is_some()),
                creation,
                row.get::<_, i64>(4)?
            ])?;
            if conflict {
                quarantine(tx, &key)?;
            } else if count != Some(copied) {
                pending.execute([&key])?;
            }
        }
        drop(rows);
        let Some(last) = last else { break };
        release_players.execute([last])?;
        release_matches.execute([last])?;
    }
    tx.execute_batch("DROP TABLE legacy_participants; DROP TABLE legacy_matches;")
}
