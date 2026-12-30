//! Explicit, local-only verification. No database file or row contents are exported.
use super::{db_file_path, schema, NormalizedMatch};
use rusqlite::{backup::Backup, Connection, DatabaseName, OpenFlags, Result};
use std::time::{Duration, Instant};

fn number(db: &Connection, sql: &str) -> Result<i64> {
    db.query_row(sql, [], |row| row.get(0))
}

fn compare_rows(old: &Connection, new: &Connection, before: &str, after: &str) -> Result<usize> {
    let mut left = old.prepare(before)?;
    let mut right = new.prepare(after)?;
    let columns = left.column_count();
    assert_eq!(columns, right.column_count());
    let mut a = left.query([])?;
    let mut b = right.query([])?;
    let mut count = 0;
    loop {
        match (a.next()?, b.next()?) {
            (Some(x), Some(y)) => {
                for column in 0..columns {
                    // Do not include player identifiers, JSON or notes in failure output.
                    assert!(
                        x.get_ref(column)? == y.get_ref(column)?,
                        "row {count}, column {column} differs"
                    );
                }
                count += 1;
            }
            (None, None) => return Ok(count),
            _ => panic!("row count differs after {count} rows"),
        }
    }
}

#[test]
#[ignore = "requires a local v1.8 database and enough RAM for an isolated snapshot"]
fn verify_read_only_legacy_snapshot() -> Result<()> {
    let path = db_file_path().expect("missing configuration directory");
    let old = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    old.execute_batch("PRAGMA query_only=ON; PRAGMA temp_store=MEMORY; BEGIN")?;
    assert!(old.is_readonly(DatabaseName::Main)?);
    assert_eq!(
        number(
            &old,
            "SELECT count(*) FROM pragma_table_info('matches') WHERE name='game_id' AND pk=1"
        )?,
        1
    );
    let mut new = Connection::open_in_memory()?;
    new.execute_batch("PRAGMA temp_store=MEMORY")?;
    Backup::new(&old, &mut new)?.run_to_completion(2048, Duration::from_millis(1), None)?;
    let start = Instant::now();
    schema::initialize(&mut new)?;
    let elapsed = start.elapsed();
    schema::initialize(&mut new)?;
    println!(
        "migration={elapsed:?} pages={} -> {} free_pages={} page_size={}",
        number(&old, "PRAGMA page_count")?,
        number(&new, "PRAGMA page_count")?,
        number(&new, "PRAGMA freelist_count")?,
        number(&new, "PRAGMA page_size")?
    );
    let check: String = new.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
    assert!(check == "ok");
    assert_eq!(
        number(&new, "SELECT count(*) FROM pragma_foreign_key_check")?,
        0
    );
    for (name, fields, order) in [
        ("matches", "game_id,queue_id,game_creation_ms,game_duration_sec,game_mode,data_source,match_json,fetched_at_ms", "game_id"),
        ("ranked_tier_cache", "puuid,tier,division,lp,numeric_score,fetched_at_ms,games,source_kind", "puuid"),
        ("player_notes", "puuid,note,updated_at_ms", "puuid"),
        ("annual_sync_log", "puuid,year,last_sync_ms,last_deep_sync_ms", "puuid,year"),
        ("annual_daily_quota", "day_key,puuid,recorded_at_ms", "day_key,puuid"),
    ] {
        let sql = format!("SELECT {fields} FROM {name} ORDER BY {order}");
        println!("{name} identical={}", compare_rows(&old, &new, &sql, &sql)?);
    }
    let fields = "p.puuid,p.queue_id,p.game_creation_ms,p.game_duration_sec,p.champion_id,p.team_id,p.win,p.kills,p.deaths,p.assists,p.spell1_id,p.spell2_id";
    let before =
        format!("SELECT p.game_id,{fields} FROM match_participants p ORDER BY p.game_id,p.puuid");
    let after = format!("SELECT m.game_id,{fields} FROM match_participants p JOIN matches m USING(match_key) ORDER BY m.game_id,p.puuid");
    println!(
        "participants identical={}",
        compare_rows(&old, &new, &before, &after)?
    );
    verify_rosters(&new)?;
    old.execute_batch("ROLLBACK")?;
    drop(old);
    compare_lobbies(new)
}

fn verify_rosters(new: &Connection) -> Result<()> {
    let mut games = new.prepare("SELECT match_key,match_json FROM matches")?;
    let mut rows = games.query([])?;
    let mut roster =
        new.prepare("SELECT puuid FROM match_participants WHERE match_key=?1 ORDER BY puuid")?;
    while let Some(row) = rows.next()? {
        let key: String = row.get(0)?;
        let game: NormalizedMatch = serde_json::from_str(&row.get::<_, String>(1)?)
            .unwrap_or_else(|_| panic!("match cannot be decoded"));
        assert!(game.match_key() == key);
        let mut players: Vec<_> = game.participants.into_iter().map(|p| p.puuid).collect();
        players.retain(|id| !id.is_empty());
        players.sort_unstable();
        players.dedup();
        let indexed = roster
            .query_map([key], |r| r.get::<_, String>(0))?
            .collect::<Result<Vec<_>>>()?;
        assert!(players == indexed, "participant index differs from roster");
    }
    Ok(())
}

// Exercise both production paths, including the annual aggregation. Restrict
// comparison to players whose last 20 matches fall in the same calendar year.
fn compare_lobbies(db: Connection) -> Result<()> {
    use crate::lcu::{
        annual_report::{build_annual_report, year_range_cst_ms, AnnualSyncMeta},
        matches::lobby,
    };
    use crate::scoring::REMAKE_DURATION_SEC;
    db.execute_batch("PRAGMA query_only=ON")?;
    let year = number(&db,
        "SELECT CAST(strftime('%Y', MAX(game_creation_ms)/1000, 'unixepoch', '+8 hours') AS INTEGER)
         FROM matches WHERE queue_id IN (2400,3270)")? as i32;
    let (start, end) = year_range_cst_ms(year);
    let ids = db
        .prepare(
            "SELECT puuid FROM match_participants
         WHERE queue_id IN (2400,3270) AND game_creation_ms>=? AND game_creation_ms<?
             AND game_duration_sec>=? AND team_id>0
         GROUP BY puuid HAVING COUNT(*)>=20",
        )?
        .query_map(rusqlite::params![start, end, REMAKE_DURATION_SEC], |r| {
            r.get::<_, String>(0)
        })?
        .collect::<Result<Vec<_>>>()?;
    let storage = super::MatchStorage::from_connection(db);
    let meta = AnnualSyncMeta {
        mode: "offline".into(),
        synced_count: 0,
        quota_limited: false,
        quota_unlimited: false,
        cancelled: false,
        hit_match_cap: false,
        notice: None,
        today_deep_sync_used: 0,
        daily_deep_sync_limit: 0,
    };
    let mut scored = 0;
    for id in &ids {
        let main = lobby::from_storage(&storage, id, (0, i64::MAX))
            .unwrap()
            .unwrap();
        // Check the two IPC read paths even for accounts without enough
        // ranked opponents. Compare the 20-game estimate, not the 60-game
        // teammate history, which can legitimately cross New Year.
        let by_year = lobby::from_storage(&storage, id, (start, end))
            .unwrap()
            .unwrap();
        assert_eq!(main.available, by_year.available);
        assert_eq!(main.estimated_score, by_year.estimated_score);
        assert_eq!(main.tier_label, by_year.tier_label);
        assert_eq!(main.valid_kiwi_games, by_year.valid_kiwi_games);
        assert_eq!(main.covered_games, by_year.covered_games);
        assert_eq!(main.total_opponents, by_year.total_opponents);
        assert_eq!(main.ranked_anchors, by_year.ranked_anchors);
        assert_eq!(main.pending_lookups, by_year.pending_lookups);
        if !main.available {
            continue;
        }
        let report = build_annual_report(
            &storage,
            &Default::default(),
            &Default::default(),
            id,
            year,
            "",
            "",
            meta.clone(),
        )
        .unwrap();
        let annual = report.mmr.estimate;
        assert_eq!(by_year, annual);
        scored += 1;
    }
    println!(
        "year={year} matching_windows={} scored_and_matching={scored}",
        ids.len()
    );
    Ok(())
}
