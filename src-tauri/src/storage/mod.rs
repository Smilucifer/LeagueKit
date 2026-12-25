//! SQLite incremental match repository, 7-day ranked tier cache, and local player notes.

use crate::scoring::DataSourceKind;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

pub const ANNUAL_EXTRAS_SCHEMA_VER: u8 = 2;

/// Extended SGP telemetry fields for Annual Report (all `#[serde(default)]` for zero-migration backward compatibility).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualParticipantExtras {
    #[serde(default)]
    pub schema_ver: u8,
    #[serde(default)]
    pub largest_critical_strike: u32,
    #[serde(default)]
    pub longest_time_spent_living: u32,
    #[serde(default)]
    pub largest_killing_spree: u32,
    #[serde(default)]
    pub spell1_casts: u32,
    #[serde(default)]
    pub spell2_casts: u32,
    #[serde(default)]
    pub spell3_casts: u32,
    #[serde(default)]
    pub spell4_casts: u32,
    #[serde(default)]
    pub summoner1_casts: u32,
    #[serde(default)]
    pub summoner2_casts: u32,
    #[serde(default)]
    pub snowballs_hit: u32,
    #[serde(default)]
    pub skillshots_dodged: u32,
    #[serde(default)]
    pub skillshots_hit: u32,
    #[serde(default)]
    pub survived_single_digit_hp: u32,
    #[serde(default)]
    pub survived_three_immobilizes: u32,
    #[serde(default)]
    pub outnumbered_kills: u32,
    #[serde(default)]
    pub multikills_after_aggressive_flash: u32,
    #[serde(default)]
    pub flawless_aces: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnualSyncQuotaState {
    pub last_sync_ms: Option<i64>,
    pub last_deep_sync_ms: Option<i64>,
    pub today_deep_sync_players: usize,
    pub already_counted_today: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedParticipant {
    pub puuid: String,
    pub game_name: String,
    pub tag_line: String,
    pub champion_id: i64,
    pub team_id: u32,
    pub win: bool,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub champ_level: u32,
    pub damage_to_champions: f64,
    pub damage_taken: f64,
    pub damage_self_mitigated: f64,
    pub damage_to_turrets: f64,
    pub time_ccing_others: f64,
    pub enemy_champion_immobilizations: Option<f64>,
    pub heals_on_teammates: Option<f64>,
    pub shielded_on_teammates: Option<f64>,
    pub gold_earned: f64,
    pub gold_spent: f64,
    pub total_time_spent_dead_sec: f64,
    pub spell1_id: u32,
    pub spell2_id: u32,
    pub items: [u32; 7],
    pub augments: Vec<u32>,
    #[serde(default)]
    pub cs: u32,
    #[serde(default)]
    pub vision_score: f64,
    #[serde(default)]
    pub damage_to_objectives: f64,
    #[serde(default)]
    pub team_position: String,
    #[serde(default)]
    pub penta_kills: u32,
    #[serde(default)]
    pub quadra_kills: u32,
    #[serde(default)]
    pub first_blood_kill: bool,
    #[serde(default)]
    pub double_kills: u32,
    #[serde(default)]
    pub triple_kills: u32,
    #[serde(default)]
    pub total_heal: f64,
    #[serde(default)]
    pub magic_damage_to_champions: f64,
    #[serde(default)]
    pub physical_damage_to_champions: f64,
    #[serde(default)]
    pub true_damage_to_champions: f64,
    #[serde(default)]
    pub solo_kills: u32,
    #[serde(default)]
    pub knock_enemy_into_team_and_kill: u32,
    #[serde(default)]
    pub kills_near_enemy_turret: u32,
    #[serde(default)]
    pub kills_under_own_turret: u32,
    #[serde(default)]
    pub annual_extras: AnnualParticipantExtras,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedMatch {
    pub game_id: i64,
    #[serde(default)]
    pub platform_match_id: String,
    pub queue_id: i64,
    pub game_creation_ms: i64,
    pub game_duration_sec: u32,
    pub game_mode: String,
    pub data_source: DataSourceKind,
    pub participants: Vec<NormalizedParticipant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RankedCacheEntry {
    pub puuid: String,
    pub tier: String,
    pub division: String,
    pub lp: i32,
    pub numeric_score: Option<f64>,
    pub fetched_at_ms: i64,
    #[serde(default)]
    pub games: u32,
    /// Origin of anchor: "solo_current" | "solo_prev" | "flex_current" | "flex_prev" | "unranked" | "legacy"
    #[serde(default)]
    pub source_kind: String,
}

pub type FamiliarEncounterRowMap =
    std::collections::HashMap<String, (u32, u32, u32, u32, i64)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpsertOutcome {
    Inserted,
    Upgraded,
    Updated,
    SkippedDowngrade,
}

pub struct MatchStorage {
    conn: Mutex<Connection>,
}

impl MatchStorage {
    pub fn open_default() -> Result<Self, String> {
        let path = db_file_path().ok_or_else(|| "无法解析本地数据库目录".to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let store = Self {
            conn: Mutex::new(conn),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS matches (
                game_id INTEGER PRIMARY KEY,
                queue_id INTEGER NOT NULL,
                game_creation_ms INTEGER NOT NULL,
                game_duration_sec INTEGER NOT NULL,
                game_mode TEXT NOT NULL,
                data_source TEXT NOT NULL,
                match_json TEXT NOT NULL,
                fetched_at_ms INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS match_participants (
                game_id INTEGER NOT NULL,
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
                PRIMARY KEY (game_id, puuid)
            );

            CREATE INDEX IF NOT EXISTS idx_mp_puuid_queue_time
                ON match_participants (puuid, queue_id, game_creation_ms DESC);

            CREATE INDEX IF NOT EXISTS idx_mp_puuid_time
                ON match_participants (puuid, game_creation_ms DESC);

            CREATE TABLE IF NOT EXISTS ranked_tier_cache (
                puuid TEXT PRIMARY KEY,
                tier TEXT NOT NULL,
                division TEXT NOT NULL,
                lp INTEGER NOT NULL,
                numeric_score REAL,
                fetched_at_ms INTEGER NOT NULL,
                games INTEGER NOT NULL DEFAULT 0,
                source_kind TEXT NOT NULL DEFAULT 'legacy'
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
        )
        .map_err(|e| e.to_string())?;

        // Safe backward-compatible migrations for existing local SQLite databases
        let mut has_games = false;
        let mut has_source_kind = false;
        if let Ok(mut stmt) = conn.prepare("PRAGMA table_info(ranked_tier_cache)") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(1)) {
                for col in rows.flatten() {
                    if col == "games" {
                        has_games = true;
                    } else if col == "source_kind" {
                        has_source_kind = true;
                    }
                }
            }
        }
        if !has_games {
            let _ = conn.execute(
                "ALTER TABLE ranked_tier_cache ADD COLUMN games INTEGER NOT NULL DEFAULT 0",
                [],
            );
        }
        if !has_source_kind {
            let _ = conn.execute(
                "ALTER TABLE ranked_tier_cache ADD COLUMN source_kind TEXT NOT NULL DEFAULT 'legacy'",
                [],
            );
        }
        Ok(())
    }

    pub fn existing_source(&self, game_id: i64) -> Option<DataSourceKind> {
        let conn = self.conn.lock().ok()?;
        let src: Option<String> = conn
            .query_row(
                "SELECT data_source FROM matches WHERE game_id = ?1",
                params![game_id],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten();
        match src.as_deref() {
            Some("sgp") => Some(DataSourceKind::SgpFull),
            Some("lcu") => Some(DataSourceKind::LcuDetailFallback),
            _ => None,
        }
    }

    /// Atomically upsert a normalized match. Upgrades an existing LCU record to SGP when richer SGP data arrives,
    /// and never downgrades an existing SGP record to LCU (checked inside one SQLite transaction).
    pub fn upsert_match(&self, m: &NormalizedMatch, fetched_at_ms: i64) -> Result<UpsertOutcome, String> {
        let source_str = match m.data_source {
            DataSourceKind::SgpFull => "sgp",
            DataSourceKind::LcuDetailFallback => "lcu",
        };
        let json = serde_json::to_string(m).map_err(|e| e.to_string())?;

        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let existing: Option<String> = tx
            .query_row(
                "SELECT data_source FROM matches WHERE game_id = ?1",
                params![m.game_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let outcome = match (existing.as_deref(), m.data_source) {
            (Some("sgp"), DataSourceKind::LcuDetailFallback) => {
                return Ok(UpsertOutcome::SkippedDowngrade);
            }
            (None, _) => UpsertOutcome::Inserted,
            (Some("lcu"), DataSourceKind::SgpFull) => UpsertOutcome::Upgraded,
            _ => UpsertOutcome::Updated,
        };
        tx.execute(
            r#"
            INSERT INTO matches (game_id, queue_id, game_creation_ms, game_duration_sec, game_mode, data_source, match_json, fetched_at_ms)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(game_id) DO UPDATE SET
                queue_id = excluded.queue_id,
                game_creation_ms = excluded.game_creation_ms,
                game_duration_sec = excluded.game_duration_sec,
                game_mode = excluded.game_mode,
                data_source = excluded.data_source,
                match_json = excluded.match_json,
                fetched_at_ms = excluded.fetched_at_ms
            WHERE matches.data_source != 'sgp' OR excluded.data_source = 'sgp'
            "#,
            params![
                m.game_id,
                m.queue_id,
                m.game_creation_ms,
                m.game_duration_sec as i64,
                &m.game_mode,
                source_str,
                &json,
                fetched_at_ms
            ],
        )
        .map_err(|e| e.to_string())?;

        if outcome == UpsertOutcome::Upgraded {
            tx.execute(
                "DELETE FROM match_participants WHERE game_id = ?1",
                params![m.game_id],
            )
            .map_err(|e| e.to_string())?;
        }

        {
            let mut stmt = tx
                .prepare_cached(
                    r#"
                    INSERT INTO match_participants (
                        game_id, puuid, queue_id, game_creation_ms, game_duration_sec,
                        champion_id, team_id, win, kills, deaths, assists, spell1_id, spell2_id
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                    ON CONFLICT(game_id, puuid) DO UPDATE SET
                        queue_id = excluded.queue_id,
                        game_creation_ms = excluded.game_creation_ms,
                        game_duration_sec = excluded.game_duration_sec,
                        champion_id = excluded.champion_id,
                        team_id = excluded.team_id,
                        win = excluded.win,
                        kills = excluded.kills,
                        deaths = excluded.deaths,
                        assists = excluded.assists,
                        spell1_id = excluded.spell1_id,
                        spell2_id = excluded.spell2_id
                    "#,
                )
                .map_err(|e| e.to_string())?;
            for p in &m.participants {
                if p.puuid.is_empty() {
                    continue;
                }
                stmt.execute(params![
                    m.game_id,
                    &p.puuid,
                    m.queue_id,
                    m.game_creation_ms,
                    m.game_duration_sec as i64,
                    p.champion_id,
                    p.team_id as i64,
                    if p.win { 1i64 } else { 0i64 },
                    p.kills as i64,
                    p.deaths as i64,
                    p.assists as i64,
                    p.spell1_id as i64,
                    p.spell2_id as i64,
                ])
                .map_err(|e| e.to_string())?;
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok(outcome)
    }

    /// Atomically upsert a batch of normalized matches inside a SINGLE SQLite transaction.
    /// Pre-serializes JSON strings before acquiring the mutex so lock hold time is minimal
    /// and 40–80 matches commit in 1 fsync instead of 40–80 separate transactions.
    pub fn upsert_matches_batch(
        &self,
        games: &[NormalizedMatch],
        fetched_at_ms: i64,
    ) -> Result<usize, String> {
        let (written, _) = self.upsert_matches_batch_counts(games, fetched_at_ms)?;
        Ok(written)
    }

    /// Like [`Self::upsert_matches_batch`], returning `(written_total, inserted_or_upgraded)`.
    pub fn upsert_matches_batch_counts(
        &self,
        games: &[NormalizedMatch],
        fetched_at_ms: i64,
    ) -> Result<(usize, usize), String> {
        if games.is_empty() {
            return Ok((0, 0));
        }
        let prepared: Vec<(&NormalizedMatch, &'static str, String)> = games
            .iter()
            .filter_map(|m| {
                let source_str = match m.data_source {
                    DataSourceKind::SgpFull => "sgp",
                    DataSourceKind::LcuDetailFallback => "lcu",
                };
                serde_json::to_string(m).ok().map(|json| (m, source_str, json))
            })
            .collect();
        if prepared.is_empty() {
            return Ok((0, 0));
        }

        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut written = 0usize;
        let mut inserted_or_upgraded = 0usize;

        {
            let mut check_stmt = tx
                .prepare_cached("SELECT data_source FROM matches WHERE game_id = ?1")
                .map_err(|e| e.to_string())?;
            let mut match_stmt = tx
                .prepare_cached(
                    r#"
                    INSERT INTO matches (game_id, queue_id, game_creation_ms, game_duration_sec, game_mode, data_source, match_json, fetched_at_ms)
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                    ON CONFLICT(game_id) DO UPDATE SET
                        queue_id = excluded.queue_id,
                        game_creation_ms = excluded.game_creation_ms,
                        game_duration_sec = excluded.game_duration_sec,
                        game_mode = excluded.game_mode,
                        data_source = excluded.data_source,
                        match_json = excluded.match_json,
                        fetched_at_ms = excluded.fetched_at_ms
                    WHERE matches.data_source != 'sgp' OR excluded.data_source = 'sgp'
                    "#,
                )
                .map_err(|e| e.to_string())?;
            let mut del_part_stmt = tx
                .prepare_cached("DELETE FROM match_participants WHERE game_id = ?1")
                .map_err(|e| e.to_string())?;
            let mut part_stmt = tx
                .prepare_cached(
                    r#"
                    INSERT INTO match_participants (
                        game_id, puuid, queue_id, game_creation_ms, game_duration_sec,
                        champion_id, team_id, win, kills, deaths, assists, spell1_id, spell2_id
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                    ON CONFLICT(game_id, puuid) DO UPDATE SET
                        queue_id = excluded.queue_id,
                        game_creation_ms = excluded.game_creation_ms,
                        game_duration_sec = excluded.game_duration_sec,
                        champion_id = excluded.champion_id,
                        team_id = excluded.team_id,
                        win = excluded.win,
                        kills = excluded.kills,
                        deaths = excluded.deaths,
                        assists = excluded.assists,
                        spell1_id = excluded.spell1_id,
                        spell2_id = excluded.spell2_id
                    "#,
                )
                .map_err(|e| e.to_string())?;

            for (m, source_str, json) in &prepared {
                let existing: Option<String> = check_stmt
                    .query_row(params![m.game_id], |row| row.get(0))
                    .optional()
                    .map_err(|e| e.to_string())?;
                let outcome = match (existing.as_deref(), m.data_source) {
                    (Some("sgp"), DataSourceKind::LcuDetailFallback) => {
                        continue;
                    }
                    (None, _) => UpsertOutcome::Inserted,
                    (Some("lcu"), DataSourceKind::SgpFull) => UpsertOutcome::Upgraded,
                    _ => UpsertOutcome::Updated,
                };
                match_stmt
                    .execute(params![
                        m.game_id,
                        m.queue_id,
                        m.game_creation_ms,
                        m.game_duration_sec as i64,
                        &m.game_mode,
                        *source_str,
                        json,
                        fetched_at_ms
                    ])
                    .map_err(|e| e.to_string())?;

                if outcome == UpsertOutcome::Upgraded {
                    del_part_stmt
                        .execute(params![m.game_id])
                        .map_err(|e| e.to_string())?;
                }

                for p in &m.participants {
                    if p.puuid.is_empty() {
                        continue;
                    }
                    part_stmt
                        .execute(params![
                            m.game_id,
                            &p.puuid,
                            m.queue_id,
                            m.game_creation_ms,
                            m.game_duration_sec as i64,
                            p.champion_id,
                            p.team_id as i64,
                            if p.win { 1i64 } else { 0i64 },
                            p.kills as i64,
                            p.deaths as i64,
                            p.assists as i64,
                            p.spell1_id as i64,
                            p.spell2_id as i64,
                        ])
                        .map_err(|e| e.to_string())?;
                }
                written += 1;
                if matches!(outcome, UpsertOutcome::Inserted | UpsertOutcome::Upgraded) {
                    inserted_or_upgraded += 1;
                }
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        Ok((written, inserted_or_upgraded))
    }

    /// Check whether all given `game_id`s already exist as `sgp` in a single lock acquisition.
    pub fn are_all_known_sgp(&self, game_ids: &[i64]) -> bool {
        if game_ids.is_empty() {
            return false;
        }
        let Ok(conn) = self.conn.lock() else {
            return false;
        };
        let Ok(mut stmt) = conn.prepare_cached("SELECT data_source FROM matches WHERE game_id = ?1")
        else {
            return false;
        };
        for &gid in game_ids {
            let src: Option<String> = stmt
                .query_row(params![gid], |row| row.get(0))
                .optional()
                .ok()
                .flatten();
            if src.as_deref() != Some("sgp") {
                return false;
            }
        }
        true
    }

    /// Pure indexed SQL self-join over `match_participants` for familiar-player radar (<1ms, zero JSON parse).
    /// Returns `puuid -> (ally_games, ally_wins, enemy_games, enemy_wins, last_seen_ms)`.
    pub fn query_familiar_encounters_sql(
        &self,
        local_puuid: &str,
        target_puuids: &[String],
        min_duration_sec: u32,
        recent_limit: usize,
    ) -> Result<FamiliarEncounterRowMap, String> {
        let mut out = std::collections::HashMap::new();
        let targets: Vec<&str> = target_puuids
            .iter()
            .map(|s| s.as_str())
            .filter(|s| !s.is_empty() && *s != local_puuid)
            .collect();
        if local_puuid.trim().is_empty() || targets.is_empty() {
            return Ok(out);
        }

        let placeholders: Vec<String> = (0..targets.len()).map(|i| format!("?{}", i + 4)).collect();
        let in_clause = placeholders.join(",");
        let sql = format!(
            r#"
            WITH recent AS (
                SELECT game_id, team_id, win, game_creation_ms, game_duration_sec
                FROM match_participants
                WHERE puuid = ?1
                ORDER BY game_creation_ms DESC
                LIMIT ?2
            )
            SELECT
                p.puuid,
                SUM(CASE WHEN p.team_id = r.team_id THEN 1 ELSE 0 END) AS ally_games,
                SUM(CASE WHEN p.team_id = r.team_id AND r.win = 1 THEN 1 ELSE 0 END) AS ally_wins,
                SUM(CASE WHEN p.team_id != r.team_id THEN 1 ELSE 0 END) AS enemy_games,
                SUM(CASE WHEN p.team_id != r.team_id AND r.win = 1 THEN 1 ELSE 0 END) AS enemy_wins,
                MAX(r.game_creation_ms) AS last_seen_ms
            FROM recent r
            JOIN match_participants p ON p.game_id = r.game_id
            WHERE r.game_duration_sec >= ?3
              AND p.puuid IN ({in_clause})
            GROUP BY p.puuid
            "#
        );

        let mut bind_vals = Vec::with_capacity(3 + targets.len());
        bind_vals.push(rusqlite::types::Value::Text(local_puuid.to_string()));
        bind_vals.push(rusqlite::types::Value::Integer(recent_limit as i64));
        bind_vals.push(rusqlite::types::Value::Integer(min_duration_sec as i64));
        for t in targets {
            bind_vals.push(rusqlite::types::Value::Text(t.to_string()));
        }

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_vals), |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)? as u32,
                    row.get::<_, i64>(2)? as u32,
                    row.get::<_, i64>(3)? as u32,
                    row.get::<_, i64>(4)? as u32,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        for r in rows.flatten() {
            out.insert(r.0, (r.1, r.2, r.3, r.4, r.5));
        }
        Ok(out)
    }

    /// Pure indexed SQL same-team recent co-occurrence count for premade reconstruction (<0.3ms, zero JSON parse).
    /// Matches the `list_player_matches(puuid, queue_ids, recent_limit)` window & remake filter.
    pub fn query_recent_teammate_counts_sql(
        &self,
        puuid: &str,
        queue_ids: &[i64],
        target_puuids: &[String],
        min_duration_sec: u32,
        recent_limit: usize,
    ) -> Result<std::collections::HashMap<String, usize>, String> {
        let mut out = std::collections::HashMap::new();
        let targets: Vec<&str> = target_puuids
            .iter()
            .map(|s| s.as_str())
            .filter(|s| !s.is_empty() && *s != puuid)
            .collect();
        if puuid.trim().is_empty() || targets.is_empty() {
            return Ok(out);
        }

        let mut bind_vals: Vec<rusqlite::types::Value> = Vec::new();
        bind_vals.push(rusqlite::types::Value::Text(puuid.to_string())); // ?1

        let queue_clause = if queue_ids.is_empty() {
            String::new()
        } else {
            let start = bind_vals.len() + 1;
            let ph: Vec<String> = (0..queue_ids.len())
                .map(|i| format!("?{}", start + i))
                .collect();
            for &q in queue_ids {
                bind_vals.push(rusqlite::types::Value::Integer(q));
            }
            format!("AND queue_id IN ({})", ph.join(","))
        };

        let lim_idx = bind_vals.len() + 1;
        bind_vals.push(rusqlite::types::Value::Integer(recent_limit as i64));

        let dur_idx = bind_vals.len() + 1;
        bind_vals.push(rusqlite::types::Value::Integer(min_duration_sec as i64));

        let target_start = bind_vals.len() + 1;
        let target_ph: Vec<String> = (0..targets.len())
            .map(|i| format!("?{}", target_start + i))
            .collect();
        for t in targets {
            bind_vals.push(rusqlite::types::Value::Text(t.to_string()));
        }

        let sql = format!(
            r#"
            WITH recent AS (
                SELECT game_id, team_id, game_duration_sec
                FROM match_participants
                WHERE puuid = ?1 {queue_clause}
                ORDER BY game_creation_ms DESC
                LIMIT ?{lim_idx}
            )
            SELECT p.puuid, COUNT(*) AS ally_games
            FROM recent r
            JOIN match_participants p ON p.game_id = r.game_id AND p.team_id = r.team_id
            WHERE r.game_duration_sec >= ?{dur_idx}
              AND p.puuid IN ({})
            GROUP BY p.puuid
            "#,
            target_ph.join(",")
        );

        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_vals), |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as usize))
            })
            .map_err(|e| e.to_string())?;
        for r in rows.flatten() {
            out.insert(r.0, r.1);
        }
        Ok(out)
    }

    /// Filter a player's recent `recent_limit` matches by `target_champ_ids` & `min_duration_sec`
    /// in SQL BEFORE reading `match_json`, cutting JSON deserialization by ~95% in ChampSelect.
    pub fn list_player_champion_matches_filtered(
        &self,
        puuid: &str,
        queue_ids: &[i64],
        target_champ_ids: &[i64],
        min_duration_sec: u32,
        recent_limit: usize,
    ) -> Result<Vec<NormalizedMatch>, String> {
        let champs: Vec<i64> = target_champ_ids.iter().copied().filter(|&id| id > 0).collect();
        if puuid.trim().is_empty() || champs.is_empty() {
            return Ok(Vec::new());
        }

        let raw_jsons: Vec<String> = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            let mut bind_vals: Vec<rusqlite::types::Value> = Vec::new();
            bind_vals.push(rusqlite::types::Value::Text(puuid.to_string())); // ?1

            let queue_clause = if queue_ids.is_empty() {
                String::new()
            } else {
                let start = bind_vals.len() + 1;
                let ph: Vec<String> = (0..queue_ids.len()).map(|i| format!("?{}", start + i)).collect();
                for &q in queue_ids {
                    bind_vals.push(rusqlite::types::Value::Integer(q));
                }
                format!("AND queue_id IN ({})", ph.join(","))
            };

            let lim_idx = bind_vals.len() + 1;
            bind_vals.push(rusqlite::types::Value::Integer(recent_limit as i64));

            let dur_idx = bind_vals.len() + 1;
            bind_vals.push(rusqlite::types::Value::Integer(min_duration_sec as i64));

            let champ_start = bind_vals.len() + 1;
            let champ_ph: Vec<String> = (0..champs.len())
                .map(|i| format!("?{}", champ_start + i))
                .collect();
            for &cid in &champs {
                bind_vals.push(rusqlite::types::Value::Integer(cid));
            }

            let sql = format!(
                r#"
                WITH recent AS (
                    SELECT game_id, champion_id, game_duration_sec
                    FROM match_participants
                    WHERE puuid = ?1 {queue_clause}
                    ORDER BY game_creation_ms DESC
                    LIMIT ?{lim_idx}
                )
                SELECT m.match_json
                FROM recent r
                JOIN matches m ON m.game_id = r.game_id
                WHERE r.game_duration_sec >= ?{dur_idx}
                  AND r.champion_id IN ({})
                "#,
                champ_ph.join(",")
            );

            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(bind_vals), |row| {
                    row.get::<_, String>(0)
                })
                .map_err(|e| e.to_string())?;
            rows.flatten().collect()
        };

        let mut out = Vec::with_capacity(raw_jsons.len());
        for row in raw_jsons {
            if let Ok(m) = serde_json::from_str::<NormalizedMatch>(&row) {
                out.push(m);
            }
        }
        Ok(out)
    }

    /// Return the newest non-empty SGP `platformMatchId` (e.g. `HN10_9130345612`) for a player across all queues.
    /// Uses `idx_mp_puuid_time` and skips LCU fallback records whose `platformMatchId` is empty.
    pub fn latest_player_platform_match_id(&self, puuid: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        let mut stmt = conn
            .prepare_cached(
                r#"
                SELECT json_extract(m.match_json, '$.platformMatchId')
                FROM match_participants mp
                JOIN matches m ON m.game_id = mp.game_id
                WHERE mp.puuid = ?1
                  AND m.data_source = 'sgp'
                  AND COALESCE(json_extract(m.match_json, '$.platformMatchId'), '') != ''
                ORDER BY mp.game_creation_ms DESC
                LIMIT 1
                "#,
            )
            .ok()?;
        let raw: Option<String> = stmt.query_row(params![puuid], |r| r.get(0)).ok().flatten();
        raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    fn build_queue_filter_binds(
        puuid: &str,
        queue_ids: &[i64],
        limit: Option<usize>,
    ) -> (String, Vec<rusqlite::types::Value>) {
        let placeholders: Vec<String> = (0..queue_ids.len())
            .map(|i| format!("?{}", i + 2))
            .collect();
        let mut bind_vals = Vec::with_capacity(queue_ids.len() + if limit.is_some() { 2 } else { 1 });
        bind_vals.push(rusqlite::types::Value::Text(puuid.to_string()));
        for &q in queue_ids {
            bind_vals.push(rusqlite::types::Value::Integer(q));
        }
        if let Some(lim) = limit {
            bind_vals.push(rusqlite::types::Value::Integer(lim as i64));
        }
        (placeholders.join(","), bind_vals)
    }

    pub fn list_player_matches(
        &self,
        puuid: &str,
        queue_ids: &[i64],
        limit: usize,
    ) -> Result<Vec<NormalizedMatch>, String> {
        // Hold SQLite mutex ONLY while reading raw JSON strings; deserialize after releasing the lock
        let raw_jsons: Vec<String> = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            if queue_ids.is_empty() {
                let mut stmt = conn
                    .prepare_cached(
                        r#"
                        SELECT m.match_json
                        FROM match_participants mp
                        JOIN matches m ON m.game_id = mp.game_id
                        WHERE mp.puuid = ?1
                        ORDER BY mp.game_creation_ms DESC
                        LIMIT ?2
                        "#,
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params![puuid, limit as i64], |row| row.get::<_, String>(0))
                    .map_err(|e| e.to_string())?;
                rows.flatten().collect()
            } else {
                let (in_clause, bind_vals) =
                    Self::build_queue_filter_binds(puuid, queue_ids, Some(limit));
                let sql = format!(
                    r#"
                    SELECT m.match_json
                    FROM match_participants mp
                    JOIN matches m ON m.game_id = mp.game_id
                    WHERE mp.puuid = ?1 AND mp.queue_id IN ({in_clause})
                    ORDER BY mp.game_creation_ms DESC
                    LIMIT ?{}
                    "#,
                    queue_ids.len() + 2
                );
                let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(rusqlite::params_from_iter(bind_vals), |row| {
                        row.get::<_, String>(0)
                    })
                    .map_err(|e| e.to_string())?;
                rows.flatten().collect()
            }
        };

        let mut out = Vec::with_capacity(raw_jsons.len());
        for row in raw_jsons {
            if let Ok(m) = serde_json::from_str::<NormalizedMatch>(&row) {
                out.push(m);
            }
        }
        Ok(out)
    }

    pub fn count_player_matches(&self, puuid: &str, queue_ids: &[i64]) -> usize {
        let Ok(conn) = self.conn.lock() else {
            return 0;
        };
        if queue_ids.is_empty() {
            conn.query_row(
                "SELECT COUNT(*) FROM match_participants WHERE puuid = ?1",
                params![puuid],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0) as usize
        } else {
            let (in_clause, bind_vals) = Self::build_queue_filter_binds(puuid, queue_ids, None);
            let sql = format!(
                "SELECT COUNT(*) FROM match_participants WHERE puuid = ?1 AND queue_id IN ({in_clause})"
            );
            conn.query_row(&sql, rusqlite::params_from_iter(bind_vals), |row| {
                row.get::<_, i64>(0)
            })
            .unwrap_or(0) as usize
        }
    }

    pub fn get_ranked_cache(&self, puuid: &str, min_fetched_at_ms: i64) -> Option<RankedCacheEntry> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            r#"
            SELECT puuid, tier, division, lp, numeric_score, fetched_at_ms, games, source_kind
            FROM ranked_tier_cache
            WHERE puuid = ?1 AND fetched_at_ms >= ?2
            "#,
            params![puuid, min_fetched_at_ms],
            |row| {
                Ok(RankedCacheEntry {
                    puuid: row.get(0)?,
                    tier: row.get(1)?,
                    division: row.get(2)?,
                    lp: row.get(3)?,
                    numeric_score: row.get(4)?,
                    fetched_at_ms: row.get(5)?,
                    games: row.get::<_, i64>(6).unwrap_or(0).max(0) as u32,
                    source_kind: row.get::<_, String>(7).unwrap_or_else(|_| "legacy".to_string()),
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn upsert_ranked_cache(&self, entry: &RankedCacheEntry) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            r#"
            INSERT INTO ranked_tier_cache (puuid, tier, division, lp, numeric_score, fetched_at_ms, games, source_kind)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT(puuid) DO UPDATE SET
                tier = excluded.tier,
                division = excluded.division,
                lp = excluded.lp,
                numeric_score = excluded.numeric_score,
                fetched_at_ms = excluded.fetched_at_ms,
                games = excluded.games,
                source_kind = excluded.source_kind
            "#,
            params![
                &entry.puuid,
                &entry.tier,
                &entry.division,
                entry.lp,
                entry.numeric_score,
                entry.fetched_at_ms,
                entry.games as i64,
                &entry.source_kind
            ],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn get_player_note(&self, puuid: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            "SELECT note FROM player_notes WHERE puuid = ?1",
            params![puuid],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_player_note(&self, puuid: &str, note: &str, updated_at_ms: i64) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        if note.trim().is_empty() {
            conn.execute("DELETE FROM player_notes WHERE puuid = ?1", params![puuid])
                .map_err(|e| e.to_string())?;
        } else {
            conn.execute(
                r#"
                INSERT INTO player_notes (puuid, note, updated_at_ms)
                VALUES (?1, ?2, ?3)
                ON CONFLICT(puuid) DO UPDATE SET
                    note = excluded.note,
                    updated_at_ms = excluded.updated_at_ms
                "#,
                params![puuid, note.trim(), updated_at_ms],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Load all matches for `puuid` in `queue_ids` within `[start_ms, end_ms)` and duration >= `min_duration_sec`,
    /// ordered chronologically (`game_creation_ms ASC`), capped at `limit`.
    pub fn list_player_matches_in_range(
        &self,
        puuid: &str,
        queue_ids: &[i64],
        start_ms: i64,
        end_ms: i64,
        min_duration_sec: u32,
        limit: usize,
    ) -> Result<Vec<NormalizedMatch>, String> {
        let lim = limit.clamp(1, 2000) as i64;

        // Hold SQLite mutex ONLY while reading raw JSON strings; deserialize after releasing lock.
        // Filter/order on `mp.game_creation_ms` so SQLite uses `idx_mp_puuid_queue_time` / `idx_mp_puuid_time`.
        let raw_jsons: Vec<String> = {
            let conn = self.conn.lock().map_err(|e| e.to_string())?;
            if queue_ids.is_empty() {
                let mut stmt = conn
                    .prepare_cached(
                        r#"
                        SELECT m.match_json
                        FROM match_participants mp
                        INNER JOIN matches m ON m.game_id = mp.game_id
                        WHERE mp.puuid = ?1
                          AND mp.game_creation_ms >= ?2
                          AND mp.game_creation_ms < ?3
                          AND mp.game_duration_sec >= ?4
                        ORDER BY mp.game_creation_ms DESC
                        LIMIT ?5
                        "#,
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(
                        params![puuid, start_ms, end_ms, min_duration_sec as i64, lim],
                        |row| row.get::<_, String>(0),
                    )
                    .map_err(|e| e.to_string())?;
                rows.flatten().collect()
            } else {
                let placeholders: Vec<String> =
                    (0..queue_ids.len()).map(|i| format!("?{}", i + 6)).collect();
                let in_clause = placeholders.join(", ");
                let sql = format!(
                    r#"
                    SELECT m.match_json
                    FROM match_participants mp
                    INNER JOIN matches m ON m.game_id = mp.game_id
                    WHERE mp.puuid = ?1
                      AND mp.queue_id IN ({in_clause})
                      AND mp.game_creation_ms >= ?2
                      AND mp.game_creation_ms < ?3
                      AND mp.game_duration_sec >= ?4
                    ORDER BY mp.game_creation_ms DESC
                    LIMIT ?5
                    "#
                );
                let mut bind_vals: Vec<rusqlite::types::Value> =
                    Vec::with_capacity(queue_ids.len() + 5);
                bind_vals.push(rusqlite::types::Value::Text(puuid.to_string()));
                bind_vals.push(rusqlite::types::Value::Integer(start_ms));
                bind_vals.push(rusqlite::types::Value::Integer(end_ms));
                bind_vals.push(rusqlite::types::Value::Integer(min_duration_sec as i64));
                bind_vals.push(rusqlite::types::Value::Integer(lim));
                for &qid in queue_ids {
                    bind_vals.push(rusqlite::types::Value::Integer(qid));
                }
                let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(rusqlite::params_from_iter(bind_vals), |row| {
                        row.get::<_, String>(0)
                    })
                    .map_err(|e| e.to_string())?;
                rows.flatten().collect()
            }
        };

        let mut out = Vec::with_capacity(raw_jsons.len());
        for raw in raw_jsons {
            if let Ok(m) = serde_json::from_str::<NormalizedMatch>(&raw) {
                out.push(m);
            }
        }
        // Reverse so callers receive chronological ASC order (oldest -> newest) while LIMIT takes the most recent N matches of the year
        out.reverse();
        Ok(out)
    }

    /// Lightweight scan of `(game_id, game_creation_ms, upgraded_for_annual)` for matches in range
    /// without allocating full `NormalizedMatch` vectors when checking sync coverage.
    pub fn list_player_year_match_meta(
        &self,
        puuid: &str,
        queue_ids: &[i64],
        start_ms: i64,
        end_ms: i64,
        min_duration_sec: u32,
        limit: usize,
    ) -> Result<Vec<(i64, i64, bool)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let lim = limit.clamp(1, 2000) as i64;
        let mut out = Vec::new();
        let schema_needle = format!("\"schemaVer\":{ANNUAL_EXTRAS_SCHEMA_VER}");

        let placeholders: Vec<String> =
            (0..queue_ids.len()).map(|i| format!("?{}", i + 7)).collect();
        let in_clause = placeholders.join(", ");
        let sql = if queue_ids.is_empty() {
            r#"
            SELECT mp.game_id, mp.game_creation_ms, INSTR(m.match_json, ?6) > 0
            FROM match_participants mp
            INNER JOIN matches m ON m.game_id = mp.game_id
            WHERE mp.puuid = ?1
              AND mp.game_creation_ms >= ?2
              AND mp.game_creation_ms < ?3
              AND mp.game_duration_sec >= ?4
            ORDER BY mp.game_creation_ms DESC
            LIMIT ?5
            "#
            .to_string()
        } else {
            format!(
                r#"
                SELECT mp.game_id, mp.game_creation_ms, INSTR(m.match_json, ?6) > 0
                FROM match_participants mp
                INNER JOIN matches m ON m.game_id = mp.game_id
                WHERE mp.puuid = ?1
                  AND mp.queue_id IN ({in_clause})
                  AND mp.game_creation_ms >= ?2
                  AND mp.game_creation_ms < ?3
                  AND mp.game_duration_sec >= ?4
                ORDER BY mp.game_creation_ms DESC
                LIMIT ?5
                "#
            )
        };

        let mut bind_vals: Vec<rusqlite::types::Value> = Vec::with_capacity(queue_ids.len() + 6);
        bind_vals.push(rusqlite::types::Value::Text(puuid.to_string()));
        bind_vals.push(rusqlite::types::Value::Integer(start_ms));
        bind_vals.push(rusqlite::types::Value::Integer(end_ms));
        bind_vals.push(rusqlite::types::Value::Integer(min_duration_sec as i64));
        bind_vals.push(rusqlite::types::Value::Integer(lim));
        bind_vals.push(rusqlite::types::Value::Text(schema_needle));
        for &qid in queue_ids {
            bind_vals.push(rusqlite::types::Value::Integer(qid));
        }

        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(bind_vals), |row| {
                let gid: i64 = row.get(0)?;
                let cms: i64 = row.get(1)?;
                let upgraded: bool = row.get::<_, i64>(2)? != 0;
                Ok((gid, cms, upgraded))
            })
            .map_err(|e| e.to_string())?;
        for item in rows.flatten() {
            out.push(item);
        }
        out.reverse();
        Ok(out)
    }

    /// Load all cached numeric ranked scores (puuid -> score) in one query for local MMR anchor estimation.
    pub fn list_ranked_scores_map(&self) -> HashMap<String, f64> {
        let Ok(conn) = self.conn.lock() else {
            return HashMap::new();
        };
        let mut map = HashMap::new();
        let Ok(mut stmt) = conn.prepare(
            "SELECT puuid, numeric_score FROM ranked_tier_cache WHERE numeric_score IS NOT NULL",
        ) else {
            return map;
        };
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        }) {
            for (p, s) in rows.flatten() {
                map.insert(p, s);
            }
        }
        map
    }

    pub fn get_annual_sync_quota(
        &self,
        day_key: &str,
        puuid: &str,
        year: i32,
    ) -> AnnualSyncQuotaState {
        let Ok(conn) = self.conn.lock() else {
            return AnnualSyncQuotaState::default();
        };
        let (last_sync_ms, last_deep_sync_ms) = conn
            .query_row(
                "SELECT last_sync_ms, last_deep_sync_ms FROM annual_sync_log WHERE puuid = ?1 AND year = ?2",
                params![puuid, year],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
            .map(|(s, d)| (Some(s), if d > 0 { Some(d) } else { None }))
            .unwrap_or((None, None));

        let today_deep_sync_players = conn
            .query_row(
                "SELECT COUNT(*) FROM annual_daily_quota WHERE day_key = ?1",
                params![day_key],
                |row| row.get::<_, i64>(0),
            )
            .unwrap_or(0)
            .max(0) as usize;

        let already_counted_today = conn
            .query_row(
                "SELECT 1 FROM annual_daily_quota WHERE day_key = ?1 AND puuid = ?2",
                params![day_key, puuid],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()
            .is_some();

        AnnualSyncQuotaState {
            last_sync_ms,
            last_deep_sync_ms,
            today_deep_sync_players,
            already_counted_today,
        }
    }

    pub fn record_annual_sync(
        &self,
        day_key: &str,
        puuid: &str,
        year: i32,
        now_ms: i64,
        is_deep_sync: bool,
        count_daily_quota: bool,
    ) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let deep_val = if is_deep_sync { now_ms } else { 0 };
        conn.execute(
            r#"
            INSERT INTO annual_sync_log (puuid, year, last_sync_ms, last_deep_sync_ms)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(puuid, year) DO UPDATE SET
                last_sync_ms = excluded.last_sync_ms,
                last_deep_sync_ms = CASE
                    WHEN excluded.last_deep_sync_ms > 0 THEN excluded.last_deep_sync_ms
                    ELSE annual_sync_log.last_deep_sync_ms
                END
            "#,
            params![puuid, year, now_ms, deep_val],
        )
        .map_err(|e| e.to_string())?;

        if is_deep_sync && count_daily_quota {
            conn.execute(
                r#"
                INSERT OR IGNORE INTO annual_daily_quota (day_key, puuid, recorded_at_ms)
                VALUES (?1, ?2, ?3)
                "#,
                params![day_key, puuid, now_ms],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

fn db_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("LeagueKit").join("leaguekit.db"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_match(game_id: i64, queue_id: i64, src: DataSourceKind) -> NormalizedMatch {
        NormalizedMatch {
            game_id,
            platform_match_id: format!("HN1_{game_id}"),
            queue_id,
            game_creation_ms: 1_770_000_000_000 + game_id,
            game_duration_sec: 1100,
            game_mode: "KIWI".to_string(),
            data_source: src,
            participants: vec![NormalizedParticipant {
                puuid: "p-1".to_string(),
                game_name: "Faker".to_string(),
                tag_line: "86543".to_string(),
                champion_id: 25,
                team_id: 100,
                win: true,
                kills: 10,
                deaths: 4,
                assists: 22,
                champ_level: 18,
                damage_to_champions: 42000.0,
                damage_taken: 28000.0,
                damage_self_mitigated: 16000.0,
                damage_to_turrets: 2400.0,
                time_ccing_others: 40.0,
                enemy_champion_immobilizations: Some(15.0),
                heals_on_teammates: Some(2500.0),
                shielded_on_teammates: Some(8000.0),
                gold_earned: 18000.0,
                gold_spent: 17500.0,
                total_time_spent_dead_sec: 90.0,
                spell1_id: 32,
                spell2_id: 4,
                items: [3504, 3157, 3020, 0, 0, 0, 0],
                augments: vec![101, 202],
                cs: 42,
                vision_score: 0.0,
                damage_to_objectives: 1200.0,
                team_position: String::new(),
                penta_kills: 0,
                quadra_kills: 0,
                first_blood_kill: false,
                double_kills: 0,
                triple_kills: 0,
                total_heal: 0.0,
                magic_damage_to_champions: 20000.0,
                physical_damage_to_champions: 18000.0,
                true_damage_to_champions: 4000.0,
                solo_kills: 0,
                knock_enemy_into_team_and_kill: 0,
                kills_near_enemy_turret: 0,
                kills_under_own_turret: 0,
                annual_extras: AnnualParticipantExtras::default(),
            }],
        }
    }

    #[test]
    fn upgrades_lcu_to_sgp_and_never_downgrades_sgp_to_lcu() {
        let store = MatchStorage::open_in_memory().unwrap();
        let lcu_m = mk_match(1001, 2400, DataSourceKind::LcuDetailFallback);
        store.upsert_match(&lcu_m, 100).unwrap();
        assert_eq!(store.existing_source(1001), Some(DataSourceKind::LcuDetailFallback));

        let sgp_m = mk_match(1001, 2400, DataSourceKind::SgpFull);
        store.upsert_match(&sgp_m, 200).unwrap();
        assert_eq!(store.existing_source(1001), Some(DataSourceKind::SgpFull));

        // Attempt downgrade must be ignored
        store.upsert_match(&lcu_m, 300).unwrap();
        assert_eq!(store.existing_source(1001), Some(DataSourceKind::SgpFull));

        let list = store.list_player_matches("p-1", &[2400, 3270], 20).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].data_source, DataSourceKind::SgpFull);
        assert_eq!(store.count_player_matches("p-1", &[2400, 3270]), 1);
    }

    #[test]
    fn ranked_cache_and_player_notes_roundtrip() {
        let store = MatchStorage::open_in_memory().unwrap();
        let entry = RankedCacheEntry {
            puuid: "p-1".to_string(),
            tier: "DIAMOND".to_string(),
            division: "II".to_string(),
            lp: 45,
            numeric_score: Some(2645.0),
            fetched_at_ms: 1_000_000,
            games: 80,
            source_kind: "solo_current".to_string(),
        };
        store.upsert_ranked_cache(&entry).unwrap();
        let got = store.get_ranked_cache("p-1", 900_000).unwrap();
        assert_eq!(got.games, 80);
        assert_eq!(got.source_kind, "solo_current");
        assert!(store.get_ranked_cache("p-1", 1_100_000).is_none());

        store.set_player_note("p-1", "海斗神级辅助", 500).unwrap();
        assert_eq!(store.get_player_note("p-1").as_deref(), Some("海斗神级辅助"));
        store.set_player_note("p-1", "   ", 600).unwrap();
        assert_eq!(store.get_player_note("p-1"), None);
    }

    #[test]
    fn batch_upsert_and_pure_sql_familiar_and_champion_queries() {
        let store = MatchStorage::open_in_memory().unwrap();
        let mut m1 = mk_match(2001, 2400, DataSourceKind::SgpFull);
        let mut ally = m1.participants[0].clone();
        ally.puuid = "p-ally".to_string();
        ally.champion_id = 103;
        let mut enemy = m1.participants[0].clone();
        enemy.puuid = "p-enemy".to_string();
        enemy.team_id = 200;
        enemy.win = false;
        enemy.champion_id = 222;
        m1.participants.push(ally);
        m1.participants.push(enemy);

        let mut m2 = m1.clone();
        m2.game_id = 2002;
        m2.platform_match_id = "HN10_2002".to_string();
        m2.game_creation_ms = m1.game_creation_ms + 1_000;
        m2.participants[0].champion_id = 99; // Lux in game 2

        let written = store.upsert_matches_batch(&[m1, m2], 500).unwrap();
        assert_eq!(written, 2);

        assert!(store.are_all_known_sgp(&[2001, 2002]));
        assert!(!store.are_all_known_sgp(&[2001, 9999]));
        assert_eq!(
            store.latest_player_platform_match_id("p-1").as_deref(),
            Some("HN10_2002")
        );
        assert_eq!(store.latest_player_platform_match_id("unknown"), None);

        let fam = store
            .query_familiar_encounters_sql(
                "p-1",
                &["p-ally".to_string(), "p-enemy".to_string()],
                300,
                350,
            )
            .unwrap();
        assert_eq!(fam.get("p-ally").map(|v| (v.0, v.1, v.2, v.3)), Some((2, 2, 0, 0)));
        assert_eq!(fam.get("p-enemy").map(|v| (v.0, v.1, v.2, v.3)), Some((0, 0, 2, 2)));

        // Champion filter returns ONLY the 1 match where p-1 played champion 99
        let filtered = store
            .list_player_champion_matches_filtered("p-1", &[2400, 3270], &[99], 300, 400)
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].game_id, 2002);

        // Recent teammate counts (same-team only, respects queue_ids filter)
        let mates = store
            .query_recent_teammate_counts_sql(
                "p-1",
                &[2400, 3270],
                &["p-ally".to_string(), "p-enemy".to_string()],
                300,
                36,
            )
            .unwrap();
        assert_eq!(mates.get("p-ally").copied(), Some(2));
        assert_eq!(mates.get("p-enemy").copied(), None);
        let mates_empty_q = store
            .query_recent_teammate_counts_sql(
                "p-1",
                &[],
                &["p-ally".to_string(), "p-enemy".to_string()],
                300,
                36,
            )
            .unwrap();
        assert_eq!(mates_empty_q.get("p-ally").copied(), Some(2));
    }

    #[test]
    fn latest_platform_id_skips_lcu_and_range_queries_use_index() {
        let store = MatchStorage::open_in_memory().unwrap();
        let mut m1 = mk_match(3001, 2400, DataSourceKind::SgpFull);
        m1.platform_match_id = "HN10_3001".to_string();
        m1.game_creation_ms = 1_750_000_000_000;
        m1.game_duration_sec = 900;
        m1.participants[0].annual_extras.schema_ver = ANNUAL_EXTRAS_SCHEMA_VER;

        let mut m2_lcu = mk_match(3002, 2400, DataSourceKind::LcuDetailFallback);
        m2_lcu.platform_match_id = String::new();
        m2_lcu.game_creation_ms = 1_750_000_010_000;
        m2_lcu.game_duration_sec = 900;

        let (w1, ins1) = store
            .upsert_matches_batch_counts(&[m1.clone(), m2_lcu.clone()], 500)
            .unwrap();
        assert_eq!((w1, ins1), (2, 2));
        // Re-upserting same SGP row updates without counting as inserted/upgraded
        let (w2, ins2) = store.upsert_matches_batch_counts(&[m1.clone()], 600).unwrap();
        assert_eq!((w2, ins2), (1, 0));

        // Newer LCU fallback match with empty platformMatchId must not mask earlier SGP shard prefix
        assert_eq!(
            store.latest_player_platform_match_id("p-1").as_deref(),
            Some("HN10_3001")
        );

        // Range queries return chronological ASC and accurately detect schemaVer upgrade via SQL INSTR
        let matches = store
            .list_player_matches_in_range(
                "p-1",
                &[2400, 3270],
                1_749_000_000_000,
                1_760_000_000_000,
                300,
                100,
            )
            .unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].game_id, 3001);
        assert_eq!(matches[1].game_id, 3002);

        let meta = store
            .list_player_year_match_meta(
                "p-1",
                &[2400, 3270],
                1_749_000_000_000,
                1_760_000_000_000,
                300,
                100,
            )
            .unwrap();
        assert_eq!(meta.len(), 2);
        // Ordered chronological ASC by game_creation_ms (so existing_meta.first() yields earliest_ms)
        assert_eq!(meta[0], (3001, 1_750_000_000_000, true));
        assert_eq!(meta[1], (3002, 1_750_000_010_000, false));

        // Verify EXPLAIN QUERY PLAN uses idx_mp_puuid_time without TEMP B-TREE for empty-queue range & latest platform ID
        let conn = store.conn.lock().unwrap();
        let mut explain = conn
            .prepare(
                r#"
                EXPLAIN QUERY PLAN
                SELECT m.match_json
                FROM match_participants mp
                INNER JOIN matches m ON m.game_id = mp.game_id
                WHERE mp.puuid = ?1
                  AND mp.game_creation_ms >= ?2
                  AND mp.game_creation_ms < ?3
                  AND mp.game_duration_sec >= ?4
                ORDER BY mp.game_creation_ms DESC
                LIMIT ?5
                "#,
            )
            .unwrap();
        let details: Vec<String> = explain
            .query_map(
                params!["p-1", 1_749_000_000_000i64, 1_760_000_000_000i64, 300i64, 100i64],
                |row| row.get::<_, String>(3),
            )
            .unwrap()
            .flatten()
            .collect();
        let joined = details.join(" | ");
        assert!(
            joined.contains("idx_mp_puuid_time"),
            "expected idx_mp_puuid_time in plan: {joined}"
        );
        assert!(
            !joined.contains("TEMP B-TREE"),
            "unexpected TEMP B-TREE in plan: {joined}"
        );
    }
}
