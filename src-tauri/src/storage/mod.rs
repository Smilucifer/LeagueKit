//! SQLite incremental match repository, 7-day ranked tier cache, and local player notes.

use crate::scoring::DataSourceKind;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

mod migration;
#[cfg(test)]
mod rehearsal;
mod schema;
mod write;

pub const ANNUAL_EXTRAS_SCHEMA_VER: u8 = 2;
pub(crate) const GAME_CREATION_MS: std::ops::Range<i64> = 1_000_000_000_000..10_000_000_000_000;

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

/// Both LCU platform IDs and SGP match IDs map to the same canonical key.
/// Old LCU rows may have no platform. Never use the bare game ID as their identity.
pub fn match_key(platform_or_match_id: &str, game_id: i64, game_creation_ms: i64) -> String {
    let platform = platform_or_match_id.trim().to_ascii_uppercase();
    if platform.is_empty() {
        format!("unknown:{game_id}:{game_creation_ms}")
    } else if platform.contains('_') {
        platform
    } else {
        format!("{platform}_{game_id}")
    }
}

impl NormalizedMatch {
    pub fn match_key(&self) -> String {
        match_key(&self.platform_match_id, self.game_id, self.game_creation_ms)
    }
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
    /// Effective source of this rank, including provisional legacy values.
    #[serde(default)]
    pub source_kind: String,
    #[serde(default)]
    pub parser_version: i64,
}

pub const RANK_PARSER_VERSION: i64 = 1;

impl RankedCacheEntry {
    pub(crate) fn needs_refresh(&self) -> bool {
        self.parser_version < RANK_PARSER_VERSION
            && matches!(self.source_kind.as_str(), "highest_prev" | "solo_prev" | "legacy")
    }

    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        let parser_version = row.get(8)?;
        let mut source_kind = row.get::<_, Option<String>>(7)?.unwrap_or_else(|| "legacy".into());
        // v0 conflated solo and unknown-queue season highs. Keep the on-disk
        // record untouched until a successful response resolves its provenance.
        if parser_version < RANK_PARSER_VERSION && source_kind == "solo_prev" {
            source_kind = "highest_prev".into();
        }
        Ok(Self {
            puuid: row.get(0)?,
            tier: row.get(1)?,
            division: row.get(2)?,
            lp: row.get(3)?,
            numeric_score: row.get(4)?,
            fetched_at_ms: row.get(5)?,
            games: row.get::<_, i64>(6).unwrap_or(0).max(0) as u32,
            source_kind,
            parser_version,
        })
    }
}

pub type FamiliarEncounterRowMap = std::collections::HashMap<String, (u32, u32, u32, u32, i64)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpsertOutcome {
    Inserted,
    Upgraded,
    Updated,
    SkippedDowngrade,
    SkippedIncomplete,
    SkippedAmbiguous,
}

pub struct MatchStorage {
    conn: Mutex<Connection>,
    lobby_invalidator: OnceLock<Box<dyn Fn(Vec<String>) + Send + Sync>>,
}

impl MatchStorage {
    fn from_connection(conn: Connection) -> Self {
        Self {
            conn: Mutex::new(conn),
            lobby_invalidator: OnceLock::new(),
        }
    }

    pub fn set_lobby_invalidator(&self, callback: impl Fn(Vec<String>) + Send + Sync + 'static) {
        let _ = self.lobby_invalidator.set(Box::new(callback));
    }

    pub fn open_default() -> Result<Self, String> {
        let path = db_file_path().ok_or_else(|| "无法解析本地数据库目录".to_string())?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let conn = migration::open(&path)?;
        Ok(Self::from_connection(conn))
    }

    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        let store = Self::from_connection(conn);
        store.init_schema()?;
        Ok(store)
    }

    #[cfg(test)]
    pub(crate) fn set_query_only_for_test(&self, enabled: bool) {
        self.conn.lock().unwrap().pragma_update(None, "query_only", enabled).unwrap();
    }

    fn init_schema(&self) -> Result<(), String> {
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        schema::initialize(&mut conn).map_err(|e| e.to_string())
    }

    pub fn existing_source(&self, match_key: &str) -> Option<DataSourceKind> {
        let conn = self.conn.lock().ok()?;
        let src: Option<String> = conn
            .query_row(
                "SELECT data_source FROM matches WHERE match_key = ?1",
                params![match_key],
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

    /// Check whether all given match keys already exist as `sgp` in a single lock acquisition.
    pub fn are_all_known_sgp(&self, match_keys: &[String]) -> bool {
        if match_keys.is_empty() {
            return false;
        }
        let Ok(conn) = self.conn.lock() else {
            return false;
        };
        let Ok(mut stmt) =
            conn.prepare_cached("SELECT data_source FROM matches WHERE match_key = ?1
                AND NOT EXISTS (SELECT 1 FROM pending_match_rosters WHERE match_key=?1)")
        else {
            return false;
        };
        for key in match_keys {
            let src: Option<String> = stmt
                .query_row(params![key], |row| row.get(0))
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
                SELECT match_key, team_id, win, game_creation_ms, game_duration_sec
                FROM match_participants
                WHERE puuid = ?1
                ORDER BY game_creation_ms DESC, match_key DESC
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
            JOIN match_participants p ON p.match_key = r.match_key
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
                SELECT match_key, team_id, game_duration_sec
                FROM match_participants
                WHERE puuid = ?1 {queue_clause}
                ORDER BY game_creation_ms DESC, match_key DESC
                LIMIT ?{lim_idx}
            )
            SELECT p.puuid, COUNT(*) AS ally_games
            FROM recent r
            JOIN match_participants p ON p.match_key = r.match_key AND p.team_id = r.team_id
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
        let champs: Vec<i64> = target_champ_ids
            .iter()
            .copied()
            .filter(|&id| id > 0)
            .collect();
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
                    SELECT match_key, champion_id, game_duration_sec
                    FROM match_participants
                    WHERE puuid = ?1 {queue_clause}
                    ORDER BY game_creation_ms DESC, match_key DESC
                    LIMIT ?{lim_idx}
                )
                SELECT m.match_json
                FROM recent r
                JOIN matches m ON m.match_key = r.match_key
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
                SELECT m.match_key
                FROM match_participants mp
                JOIN matches m ON m.match_key = mp.match_key
                WHERE mp.puuid = ?1
                  AND m.data_source = 'sgp'
                  AND m.match_key NOT GLOB 'unknown:*'
                ORDER BY mp.game_creation_ms DESC, mp.match_key DESC
                LIMIT 1
                "#,
            )
            .ok()?;
        stmt.query_row(params![puuid], |r| r.get(0)).ok()
    }

    fn build_queue_filter_binds(
        puuid: &str,
        queue_ids: &[i64],
        limit: Option<usize>,
    ) -> (String, Vec<rusqlite::types::Value>) {
        let placeholders: Vec<String> = (0..queue_ids.len())
            .map(|i| format!("?{}", i + 2))
            .collect();
        let mut bind_vals =
            Vec::with_capacity(queue_ids.len() + if limit.is_some() { 2 } else { 1 });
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
                        JOIN matches m ON m.match_key = mp.match_key
                        WHERE mp.puuid = ?1
                        ORDER BY mp.game_creation_ms DESC, mp.match_key DESC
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
                    JOIN matches m ON m.match_key = mp.match_key
                    WHERE mp.puuid = ?1 AND mp.queue_id IN ({in_clause})
                    ORDER BY mp.game_creation_ms DESC, mp.match_key DESC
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

    pub fn get_ranked_cache(
        &self,
        puuid: &str,
        min_fetched_at_ms: i64,
        now: i64,
    ) -> Option<RankedCacheEntry> {
        let conn = self.conn.lock().ok()?;
        conn.query_row(
            r#"
            SELECT puuid, tier, division, lp, numeric_score, fetched_at_ms, games, source_kind, parser_version
            FROM ranked_tier_cache
            WHERE puuid = ?1 AND fetched_at_ms BETWEEN ?2 AND ?3
            "#,
            params![puuid, min_fetched_at_ms, now],
            RankedCacheEntry::from_row,
        )
        .optional()
        .ok()
        .flatten()
    }

    /// Read fresh MMR anchors with their source and sample size in one query.
    pub fn list_fresh_ranked_entries(&self, min_ts: i64, now: i64) -> HashMap<String, RankedCacheEntry> {
        let Ok(conn) = self.conn.lock() else {
            return HashMap::new();
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT puuid, tier, division, lp, numeric_score, fetched_at_ms, games, source_kind, parser_version
             FROM ranked_tier_cache WHERE fetched_at_ms BETWEEN ?1 AND ?2",
        ) else {
            return HashMap::new();
        };
        let Ok(rows) = stmt.query_map([min_ts, now], RankedCacheEntry::from_row) else {
            return HashMap::new();
        };
        rows.flatten()
            .map(|entry| (entry.puuid.clone(), entry))
            .collect()
    }

    pub fn upsert_ranked_cache(&self, entry: &RankedCacheEntry) -> Result<(), String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        conn.execute(
            r#"
            INSERT INTO ranked_tier_cache (puuid, tier, division, lp, numeric_score, fetched_at_ms, games, source_kind, parser_version)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(puuid) DO UPDATE SET
                tier = excluded.tier,
                division = excluded.division,
                lp = excluded.lp,
                numeric_score = excluded.numeric_score,
                fetched_at_ms = excluded.fetched_at_ms,
                games = excluded.games,
                source_kind = excluded.source_kind,
                parser_version = excluded.parser_version
            "#,
            params![
                &entry.puuid,
                &entry.tier,
                &entry.division,
                entry.lp,
                entry.numeric_score,
                entry.fetched_at_ms,
                entry.games as i64,
                &entry.source_kind,
                entry.parser_version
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

    pub fn set_player_note(
        &self,
        puuid: &str,
        note: &str,
        updated_at_ms: i64,
    ) -> Result<(), String> {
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
                        INNER JOIN matches m ON m.match_key = mp.match_key
                        WHERE mp.puuid = ?1
                          AND mp.game_creation_ms >= ?2
                          AND mp.game_creation_ms < ?3
                          AND mp.game_duration_sec >= ?4
                        ORDER BY mp.game_creation_ms DESC, mp.match_key DESC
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
                let placeholders: Vec<String> = (0..queue_ids.len())
                    .map(|i| format!("?{}", i + 6))
                    .collect();
                let in_clause = placeholders.join(", ");
                let sql = format!(
                    r#"
                    SELECT m.match_json
                    FROM match_participants mp
                    INNER JOIN matches m ON m.match_key = mp.match_key
                    WHERE mp.puuid = ?1
                      AND mp.queue_id IN ({in_clause})
                      AND mp.game_creation_ms >= ?2
                      AND mp.game_creation_ms < ?3
                      AND mp.game_duration_sec >= ?4
                    ORDER BY mp.game_creation_ms DESC, mp.match_key DESC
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

    /// Lightweight scan of `(match_key, game_creation_ms, upgraded_for_annual)` for matches in range
    /// without allocating full `NormalizedMatch` vectors when checking sync coverage.
    pub fn list_player_match_keys_in_range(
        &self,
        puuid: &str,
        queue_ids: &[i64],
        start_ms: i64,
        end_ms: i64,
        min_duration_sec: u32,
        limit: usize,
    ) -> Result<Vec<(String, i64, bool)>, String> {
        let conn = self.conn.lock().map_err(|e| e.to_string())?;
        let lim = limit.clamp(1, 2000) as i64;
        let mut out = Vec::new();
        let schema_needle = format!("\"schemaVer\":{ANNUAL_EXTRAS_SCHEMA_VER}");

        let placeholders: Vec<String> = (0..queue_ids.len())
            .map(|i| format!("?{}", i + 7))
            .collect();
        let in_clause = placeholders.join(", ");
        let sql = if queue_ids.is_empty() {
            r#"
            SELECT mp.match_key, mp.game_creation_ms, INSTR(m.match_json, ?6) > 0
                AND NOT EXISTS (SELECT 1 FROM pending_match_rosters WHERE match_key=m.match_key)
            FROM match_participants mp
            INNER JOIN matches m ON m.match_key = mp.match_key
            WHERE mp.puuid = ?1
              AND mp.game_creation_ms >= ?2
              AND mp.game_creation_ms < ?3
              AND mp.game_duration_sec >= ?4
            ORDER BY mp.game_creation_ms DESC, mp.match_key DESC
            LIMIT ?5
            "#
            .to_string()
        } else {
            format!(
                r#"
                SELECT mp.match_key, mp.game_creation_ms, INSTR(m.match_json, ?6) > 0
                    AND NOT EXISTS (SELECT 1 FROM pending_match_rosters WHERE match_key=m.match_key)
                FROM match_participants mp
                INNER JOIN matches m ON m.match_key = mp.match_key
                WHERE mp.puuid = ?1
                  AND mp.queue_id IN ({in_clause})
                  AND mp.game_creation_ms >= ?2
                  AND mp.game_creation_ms < ?3
                  AND mp.game_duration_sec >= ?4
                ORDER BY mp.game_creation_ms DESC, mp.match_key DESC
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
                let key: String = row.get(0)?;
                let cms: i64 = row.get(1)?;
                let upgraded: bool = row.get::<_, i64>(2)? != 0;
                Ok((key, cms, upgraded))
            })
            .map_err(|e| e.to_string())?;
        for item in rows.flatten() {
            out.push(item);
        }
        out.reverse();
        Ok(out)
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

    pub(super) fn mk_match(game_id: i64, queue_id: i64, src: DataSourceKind) -> NormalizedMatch {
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
    fn migrates_legacy_matches_without_stale_players_or_losing_user_data() {
        let store = legacy_store();
        store.init_schema().unwrap();
        store.init_schema().unwrap();
        assert_eq!(store.count_player_matches("stale", &[]), 0);
        assert_eq!(store.get_player_note("p-1").as_deref(), Some("keep"));
        assert_eq!(store.get_ranked_cache("p-1", 100, 1_200_000).unwrap().tier, "GOLD");
        let mut other = mk_match(123, 2400, DataSourceKind::SgpFull);
        other.platform_match_id = "HN10_123".into();
        other.game_creation_ms += 1000;
        assert_eq!(
            store.upsert_match(&other, 200).unwrap(),
            UpsertOutcome::Inserted
        );
        let list = store.list_player_matches("p-1", &[2400], 10).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].platform_match_id, "HN10_123");
        assert_eq!(list[1].platform_match_id, "HN1_123");
    }

    pub(super) fn legacy_store() -> MatchStorage {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE matches (
                game_id INTEGER PRIMARY KEY, queue_id INTEGER, game_creation_ms INTEGER,
                game_duration_sec INTEGER, game_mode TEXT, data_source TEXT,
                match_json TEXT, fetched_at_ms INTEGER
            );
            CREATE TABLE match_participants (
                game_id INTEGER, puuid TEXT, queue_id INTEGER, game_creation_ms INTEGER,
                game_duration_sec INTEGER, champion_id INTEGER, team_id INTEGER, win INTEGER,
                kills INTEGER, deaths INTEGER, assists INTEGER, spell1_id INTEGER, spell2_id INTEGER,
                PRIMARY KEY (game_id, puuid)
            );
            CREATE INDEX idx_mp_puuid_time ON match_participants (puuid, game_creation_ms DESC);
            INSERT INTO match_participants VALUES
                (123, 'p-1', 2400, 1770000000123, 1100, 25, 100, 1, 10, 4, 22, 32, 4),
                (123, 'stale', 2400, 1770000000000, 1100, 25, 100, 1, 10, 4, 22, 32, 4);
            CREATE TABLE player_notes (puuid TEXT PRIMARY KEY, note TEXT, updated_at_ms INTEGER);
            INSERT INTO player_notes VALUES ('p-1', 'keep', 100);
            CREATE TABLE ranked_tier_cache (
                puuid TEXT PRIMARY KEY, tier TEXT, division TEXT, lp INTEGER,
                numeric_score REAL, fetched_at_ms INTEGER
            );
            INSERT INTO ranked_tier_cache VALUES ('p-1', 'GOLD', 'I', 20, 1500, 100);
            "#,
        )
        .unwrap();
        let old = mk_match(123, 2400, DataSourceKind::SgpFull);
        conn.execute(
            "INSERT INTO matches VALUES (123, 2400, ?1, 1100, 'KIWI', 'sgp', ?2, 100)",
            params![old.game_creation_ms, serde_json::to_string(&old).unwrap()],
        )
        .unwrap();
        MatchStorage::from_connection(conn)
    }

    #[test]
    fn migration_does_not_prune_an_index_from_unusable_roster_evidence() {
        for roster in ["[]", "[{}]", "[null]", r#"[{"puuid":"p-1"},{"puuid":""}]"#] {
            let store = legacy_store();
            store.conn.lock().unwrap().execute(
                "UPDATE matches SET match_json = json_set(match_json, '$.participants', json(?1))",
                [roster],
            ).unwrap();
            store.init_schema().unwrap();
            assert_eq!(store.count_player_matches("p-1", &[]), 1);
            assert_eq!(store.count_player_matches("stale", &[]), 1);
        }
    }

    #[test]
    fn only_a_verified_refetch_can_repair_a_mixed_legacy_index() {
        let store = legacy_store();
        let mut complete = mk_match(123, 2400, DataSourceKind::SgpFull);
        complete.participants[0].annual_extras.schema_ver = ANNUAL_EXTRAS_SCHEMA_VER;
        let template = complete.participants[0].clone();
        for n in 2..=10 {
            let mut participant = template.clone();
            participant.puuid = format!("p-{n}");
            if n > 5 {
                participant.team_id = 200;
            }
            complete.participants.push(participant);
        }
        let mut incomplete = complete.clone();
        incomplete.participants[9].puuid.clear();
        let original = serde_json::to_string(&incomplete).unwrap();
        {
            let conn = store.conn.lock().unwrap();
            conn.execute("UPDATE matches SET match_json=?1", [&original])
                .unwrap();
            for id in (2..=9)
                .map(|n| format!("p-{n}"))
                .chain((1..=9).map(|n| format!("other-{n}")))
            {
                conn.execute(
                    "INSERT INTO match_participants VALUES
                     (123, ?1, 2400, 1770000000123, 1100, 25, 200, 0, 10, 4, 22, 32, 4)",
                    [id],
                )
                .unwrap();
            }
        }
        store.init_schema().unwrap();
        // A previous match_key installation can predate the pending marker.
        store.conn.lock().unwrap().execute_batch("DROP TABLE pending_match_rosters").unwrap();
        store.init_schema().unwrap();
        let ready = || store.list_player_match_keys_in_range("p-1", &[2400], 0, i64::MAX, 300, 1).unwrap()[0].2;
        assert!(!ready(), "annual extras alone cannot certify a mixed roster");
        for change in [
            |g: &mut NormalizedMatch| g.participants.truncate(9),
            |g: &mut NormalizedMatch| g.participants[9].team_id = 100,
            |g: &mut NormalizedMatch| g.participants[0].puuid = "other-1".into(),
            |g: &mut NormalizedMatch| g.game_creation_ms += 1,
            |g: &mut NormalizedMatch| g.platform_match_id.clear(),
        ] {
            let mut unverified = complete.clone();
            change(&mut unverified);
            assert_eq!(store.upsert_matches_batch(&[unverified], 2).unwrap(), 0);
        }
        let saved: String = store
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT match_json FROM matches", [], |r| r.get(0))
            .unwrap();
        assert_eq!(saved, original);
        assert_eq!(store.count_player_matches("stale", &[]), 1);
        assert_eq!(
            store.upsert_match(&complete, 3).unwrap(),
            UpsertOutcome::Updated
        );
        store.init_schema().unwrap();
        assert!(ready());
        let restored = store.list_player_matches("p-10", &[], 1).unwrap();
        assert_eq!(
            serde_json::to_string(&restored).unwrap(),
            serde_json::to_string(&[complete.clone()]).unwrap()
        );
        for player in &complete.participants {
            assert_eq!(store.count_player_matches(&player.puuid, &[]), 1);
        }
        assert_eq!(store.count_player_matches("stale", &[]), 0);
        assert_eq!(store.count_player_matches("other-1", &[]), 0);
        complete.participants.pop();
        assert_eq!(
            store.upsert_match(&complete, 4).unwrap(),
            UpsertOutcome::SkippedIncomplete
        );
    }

    #[test]
    fn failed_migration_preserves_the_original_tables_and_rows() {
        let store = legacy_store();
        store
            .conn
            .lock()
            .unwrap()
            .execute("UPDATE matches SET queue_id = NULL", [])
            .unwrap();
        assert!(store.init_schema().is_err());
        let conn = store.conn.lock().unwrap();
        let legacy_rows: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM matches JOIN match_participants USING(game_id)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(legacy_rows, 2);
    }

    #[test]
    fn same_game_id_on_two_platforms_keeps_histories_and_participants_separate() {
        let store = MatchStorage::open_in_memory().unwrap();
        let hn1 = mk_match(123, 2400, DataSourceKind::SgpFull);
        let mut hn10 = hn1.clone();
        hn10.platform_match_id = "HN10_123".into();
        hn10.participants[0].puuid = "p-10".into();
        hn10.participants[0].champion_id = 99;

        let counts = store
            .upsert_matches_batch_counts(&[hn1, hn10], 100)
            .unwrap();
        assert_eq!(counts, (2, 2));
        for (puuid, platform) in [("p-1", "HN1_123"), ("p-10", "HN10_123")] {
            let list = store.list_player_matches(puuid, &[], 10).unwrap();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].game_id, 123);
            assert_eq!(list[0].platform_match_id, platform);
            assert_eq!(list[0].participants[0].puuid, puuid);
            assert_eq!(
                store.latest_player_platform_match_id(puuid).as_deref(),
                Some(platform)
            );
        }
        let targets = ["p-10".to_string()];
        assert!(store
            .query_familiar_encounters_sql("p-1", &targets, 300, 20)
            .unwrap()
            .is_empty());
        assert!(store
            .query_recent_teammate_counts_sql("p-1", &[2400], &targets, 300, 20)
            .unwrap()
            .is_empty());
        let filtered = store
            .list_player_champion_matches_filtered("p-1", &[], &[25], 300, 20)
            .unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].platform_match_id, "HN1_123");
    }

    #[test]
    fn tied_times_use_the_same_match_key_order_for_both_range_queries() {
        let store = MatchStorage::open_in_memory().unwrap();
        let hn1 = mk_match(123, 2400, DataSourceKind::SgpFull);
        let mut hn10 = hn1.clone();
        hn10.platform_match_id = "HN10_123".into();
        store.upsert_matches_batch(&[hn10, hn1], 100).unwrap();
        // Lexicographically HN1_123 sorts after HN10_123.
        for queues in [&[][..], &[2400][..], &[2400, 3270][..]] {
            let games = store
                .list_player_matches_in_range("p-1", queues, 0, i64::MAX, 300, 1)
                .unwrap();
            let keys = store
                .list_player_match_keys_in_range("p-1", queues, 0, i64::MAX, 300, 1)
                .unwrap();
            assert_eq!(games[0].match_key(), "HN1_123");
            assert_eq!(keys[0].0, games[0].match_key());
            assert_eq!(
                store.list_player_matches("p-1", queues, 1).unwrap()[0].match_key(),
                games[0].match_key()
            );
        }
    }

    #[test]
    fn canonical_platform_lookup_skips_newer_unknown_matches() {
        let store = MatchStorage::open_in_memory().unwrap();
        let mut known = mk_match(123, 2400, DataSourceKind::SgpFull);
        known.platform_match_id = " hn10_123 ".into();
        assert_eq!(
            known.match_key(),
            match_key("HN10", 123, known.game_creation_ms)
        );
        let mut unknown = mk_match(124, 2400, DataSourceKind::SgpFull);
        unknown.platform_match_id.clear();
        store.upsert_matches_batch(&[known, unknown], 100).unwrap();
        assert_eq!(
            store.latest_player_platform_match_id("p-1").as_deref(),
            Some("HN10_123")
        );
    }

    #[test]
    fn failed_roster_insert_rolls_back_batch_and_restores_original_match() {
        let store = MatchStorage::open_in_memory().unwrap();
        let mut game = mk_match(123, 2400, DataSourceKind::SgpFull);
        store.upsert_match(&game, 100).unwrap();
        store
            .conn
            .lock()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TRIGGER fail_new_players BEFORE INSERT ON match_participants
             WHEN NEW.puuid = 'fail' BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
            )
            .unwrap();
        game.participants[0].puuid = "fail".into();
        let new = mk_match(124, 2400, DataSourceKind::SgpFull);
        assert!(store.upsert_matches_batch(&[new, game], 200).is_err());
        let remaining = store.list_player_matches("p-1", &[], 10).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].game_id, 123);
        assert_eq!(remaining[0].participants[0].puuid, "p-1");
    }

    #[test]
    fn legacy_json_without_platform_can_still_upgrade() {
        let store = legacy_store();
        store
            .conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE matches SET data_source = 'lcu', match_json = json_set(
                 json_remove(match_json, '$.platformMatchId'), '$.dataSource', 'lcuDetailFallback'
             )",
                [],
            )
            .unwrap();
        store.init_schema().unwrap();
        let known = mk_match(123, 2400, DataSourceKind::SgpFull);
        assert_eq!(
            store.upsert_match(&known, 200).unwrap(),
            UpsertOutcome::Upgraded
        );
        assert_eq!(store.count_player_matches("p-1", &[]), 1);
        assert_eq!(
            store.existing_source("HN1_123"),
            Some(DataSourceKind::SgpFull)
        );
    }

    #[test]
    fn replacing_the_same_source_drops_stale_participants() {
        let store = MatchStorage::open_in_memory().unwrap();
        let mut game = mk_match(123, 2400, DataSourceKind::SgpFull);
        store.upsert_match(&game, 100).unwrap();
        game.participants[0].puuid = "p-new".into();
        assert_eq!(
            store.upsert_match(&game, 200).unwrap(),
            UpsertOutcome::Updated
        );
        assert_eq!(store.count_player_matches("p-1", &[]), 0);
        assert_eq!(store.count_player_matches("p-new", &[]), 1);
    }

    #[test]
    fn platformless_lcu_upgrades_only_with_matching_time_and_participant() {
        let store = MatchStorage::open_in_memory().unwrap();
        let mut lcu = mk_match(123, 2400, DataSourceKind::LcuDetailFallback);
        lcu.platform_match_id.clear();
        store.upsert_match(&lcu, 100).unwrap();
        let sgp = mk_match(123, 2400, DataSourceKind::SgpFull);
        let mut other = sgp.clone();
        other.platform_match_id = "HN10_123".into();
        other.participants[0].puuid = "p-10".into();
        assert_eq!(
            store.upsert_match(&other, 200).unwrap(),
            UpsertOutcome::Inserted
        );
        assert_eq!(
            store.upsert_match(&sgp, 300).unwrap(),
            UpsertOutcome::Upgraded
        );
        assert_eq!(
            store.upsert_match(&lcu, 400).unwrap(),
            UpsertOutcome::SkippedDowngrade
        );
        assert_eq!(store.count_player_matches("p-1", &[]), 1);
        assert_eq!(store.count_player_matches("p-10", &[]), 1);
        lcu.game_creation_ms += 1000;
        assert_eq!(
            store.upsert_match(&lcu, 500).unwrap(),
            UpsertOutcome::Inserted
        );
        assert_eq!(store.count_player_matches("p-1", &[]), 2);
    }

    #[test]
    fn upgrades_lcu_to_sgp_and_never_downgrades_sgp_to_lcu() {
        let store = MatchStorage::open_in_memory().unwrap();
        let lcu_m = mk_match(1001, 2400, DataSourceKind::LcuDetailFallback);
        store.upsert_match(&lcu_m, 100).unwrap();
        assert_eq!(
            store.existing_source("HN1_1001"),
            Some(DataSourceKind::LcuDetailFallback)
        );

        let sgp_m = mk_match(1001, 2400, DataSourceKind::SgpFull);
        store.upsert_match(&sgp_m, 200).unwrap();
        assert_eq!(
            store.existing_source("HN1_1001"),
            Some(DataSourceKind::SgpFull)
        );

        // Attempt downgrade must be ignored
        store.upsert_match(&lcu_m, 300).unwrap();
        assert_eq!(
            store.existing_source("HN1_1001"),
            Some(DataSourceKind::SgpFull)
        );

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
            parser_version: RANK_PARSER_VERSION,
        };
        store.upsert_ranked_cache(&entry).unwrap();
        let got = store.get_ranked_cache("p-1", 900_000, 1_200_000).unwrap();
        assert_eq!(got.games, 80);
        assert_eq!(got.parser_version, RANK_PARSER_VERSION);
        assert!(store.get_ranked_cache("p-1", 0, 999_999).is_none());
        assert!(store.list_fresh_ranked_entries(0, 999_999).is_empty());
        assert_eq!(got.source_kind, "solo_current");
        assert!(store.get_ranked_cache("p-1", 1_100_000, 1_200_000).is_none());
        store
            .upsert_ranked_cache(&RankedCacheEntry {
                puuid: "stale".into(),
                fetched_at_ms: 999_999,
                ..entry
            })
            .unwrap();
        let fresh = store.list_fresh_ranked_entries(1_000_000, 1_200_000);
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh["p-1"].numeric_score, Some(2645.0));
        assert_eq!(fresh["p-1"].source_kind, "solo_current");
        assert_eq!(fresh["p-1"].games, 80);

        store.set_player_note("p-1", "海斗神级辅助", 500).unwrap();
        assert_eq!(
            store.get_player_note("p-1").as_deref(),
            Some("海斗神级辅助")
        );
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

        assert!(store.are_all_known_sgp(&["HN1_2001".into(), "HN10_2002".into()]));
        assert!(!store.are_all_known_sgp(&["HN1_2001".into(), "HN1_2002".into()]));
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
        assert_eq!(
            fam.get("p-ally").map(|v| (v.0, v.1, v.2, v.3)),
            Some((2, 2, 0, 0))
        );
        assert_eq!(
            fam.get("p-enemy").map(|v| (v.0, v.1, v.2, v.3)),
            Some((0, 0, 2, 2))
        );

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
        let (w2, ins2) = store
            .upsert_matches_batch_counts(&[m1.clone()], 600)
            .unwrap();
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
            .list_player_match_keys_in_range(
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
        assert_eq!(meta[0], ("HN10_3001".into(), 1_750_000_000_000, true));
        assert_eq!(
            meta[1],
            (
                "unknown:3002:1750000010000".into(),
                1_750_000_010_000,
                false
            )
        );

        // Verify EXPLAIN QUERY PLAN uses idx_mp_puuid_time without TEMP B-TREE for empty-queue range & latest platform ID
        let conn = store.conn.lock().unwrap();
        let mut explain = conn
            .prepare(
                r#"
                EXPLAIN QUERY PLAN
                SELECT m.match_json
                FROM match_participants mp
                INNER JOIN matches m ON m.match_key = mp.match_key
                WHERE mp.puuid = ?1
                  AND mp.game_creation_ms >= ?2
                  AND mp.game_creation_ms < ?3
                  AND mp.game_duration_sec >= ?4
                ORDER BY mp.game_creation_ms DESC, mp.match_key DESC
                LIMIT ?5
                "#,
            )
            .unwrap();
        let details: Vec<String> = explain
            .query_map(
                params![
                    "p-1",
                    1_749_000_000_000i64,
                    1_760_000_000_000i64,
                    300i64,
                    100i64
                ],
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
