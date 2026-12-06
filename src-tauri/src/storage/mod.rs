//! SQLite incremental match repository, 7-day ranked tier cache, and local player notes.

use crate::scoring::DataSourceKind;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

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
}
