use super::schema;
use rusqlite::{Connection, DatabaseName, OpenFlags};
use std::{error::Error, fs, io, path::Path};

pub(super) fn open(path: &Path) -> Result<Connection, String> {
    let mut conn = Connection::open(path).map_err(|e| e.to_string())?;
    upgrade(&mut conn, path, available_space)?;
    Ok(conn)
}

fn upgrade(
    conn: &mut Connection,
    path: &Path,
    available: impl FnOnce(&Path) -> io::Result<u64>,
) -> Result<(), String> {
    let mut saved_backup = None;
    schema::initialize_with_backup(conn, |tx| -> Result<(), Box<dyn Error>> {
        // BEGIN IMMEDIATE keeps other writers out until migration commits. Only
        // this owner may discard a staged copy left by a previous interruption.
        let backup = path.with_added_extension("pre-match-key.bak");
        let partial = backup.with_extension("partial");
        for suffix in ["partial-journal", "partial-wal", "partial-shm", "partial"] {
            match fs::remove_file(backup.with_extension(suffix)) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        }
        // page_count includes committed WAL pages absent from the main file.
        // Budget one snapshot, one journal/WAL and room for growth and index sorting.
        let bytes: u64 = tx.query_row(
            "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
            [],
            |row| row.get(0),
        )?;
        const MIB: u64 = 1024 * 1024;
        let required = bytes.saturating_mul(3).saturating_add(16 * MIB);
        let free = available(path).map_err(|e| format!("无法检查数据库磁盘空间：{e}"))?;
        if free < required {
            return Err(format!(
                "数据库升级空间不足，预计需要 {} MiB，当前可用 {} MiB。请释放空间后重试。",
                required.div_ceil(MIB),
                free / MIB
            )
            .into());
        }
        // Keep the last verified backup until its replacement is fully written
        // and checked. Retrying a rolled-back migration never stacks extra backups.
        let result = snapshot(path, &partial).and_then(|()| Ok(fs::rename(&partial, &backup)?));
        if let Err(e) = result {
            let _ = fs::remove_file(&partial);
            return Err(format!("数据库升级前备份失败（{}）：{e}", backup.display()).into());
        }
        saved_backup = Some(backup);
        Ok(())
    })
    .map_err(|e| match saved_backup {
        Some(path) => format!("{e}\n升级前的数据库备份已保存到 {}", path.display()),
        None => e.to_string(),
    })
}

fn snapshot(path: &Path, partial: &Path) -> Result<(), Box<dyn Error>> {
    // SQLite's backup API needs a reader separate from the reserved writer.
    // Copying the main file alone would omit recent commits still in the WAL.
    let reader = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    reader.backup(DatabaseName::Main, partial, None)?;
    let copy = Connection::open_with_flags(partial, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    copy.execute_batch("PRAGMA journal_mode = DELETE;")?;
    let check: String = copy.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if check != "ok" {
        return Err(format!("备份完整性检查失败：{check}").into());
    }
    Ok(())
}

#[cfg(windows)]
fn available_space(path: &Path) -> io::Result<u64> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let dir = path.parent().unwrap_or(Path::new("."));
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: wide is NUL-terminated and the output lives through the call.
    if unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, null_mut(), null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(free)
}

#[cfg(not(windows))]
fn available_space(path: &Path) -> io::Result<u64> {
    let path = path.canonicalize()?;
    sysinfo::Disks::new_with_refreshed_list()
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().components().count())
        .map(|disk| disk.available_space())
        .ok_or_else(|| io::Error::other("找不到数据库所在磁盘"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct TempDb(PathBuf);

    impl TempDb {
        fn new() -> Self {
            static ID: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "leaguekit-migration-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> PathBuf {
            self.0.join("leaguekit.db")
        }

        fn backup(&self) -> PathBuf {
            self.0.join("leaguekit.db.pre-match-key.bak")
        }

        fn legacy(&self, count: usize) -> Connection {
            let conn = Connection::open(self.path()).unwrap();
            conn.execute_batch(
                "PRAGMA journal_mode=WAL;
                 PRAGMA wal_autocheckpoint=0;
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
                 CREATE TABLE player_notes (puuid TEXT PRIMARY KEY, note TEXT, updated_at_ms INTEGER);
                 INSERT INTO player_notes VALUES ('p', 'from WAL', 1);",
            ).unwrap();
            conn.execute(
                "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n<?1)
                 INSERT INTO matches SELECT n,2400,n,600,'KIWI','sgp',
                    json_object('platformMatchId','HN1','padding',hex(zeroblob(4096))),1 FROM ids",
                [count],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO match_participants SELECT game_id,'p',2400,1,600,1,100,1,0,0,0,0,0 FROM matches",
                [],
            ).unwrap();
            conn
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn assert_legacy(conn: &Connection, count: usize) {
        let n: usize = conn
            .query_row(
                "SELECT COUNT(*) FROM matches JOIN match_participants USING (game_id)",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(n, count);
        let note: String = conn
            .query_row("SELECT note FROM player_notes", [], |row| row.get(0))
            .unwrap();
        assert_eq!(note, "from WAL");
    }

    #[test]
    fn backup_restores_uncheckpointed_wal_and_is_not_replaced_on_reopen() {
        let db = TempDb::new();
        let _writer = db.legacy(3);
        assert!(db.path().with_extension("db-wal").metadata().unwrap().len() > 0);
        drop(open(&db.path()).unwrap());
        let restored = db.0.join("restored.db");
        fs::copy(db.backup(), &restored).unwrap();
        assert_legacy(&Connection::open(restored).unwrap(), 3);
        drop(open(&db.path()).unwrap());
        assert_legacy(&Connection::open(db.backup()).unwrap(), 3);
    }

    #[test]
    fn insufficient_space_stops_before_copy_or_schema_change() {
        let db = TempDb::new();
        let mut conn = db.legacy(3);
        // Would pass if the calculation ignored committed pages still in the WAL.
        let file_only_budget = db.path().metadata().unwrap().len() * 3 + 16 * 1024 * 1024;
        let err = upgrade(&mut conn, &db.path(), |_| Ok(file_only_budget)).unwrap_err();
        assert!(err.contains("空间不足"));
        assert!(!db.backup().exists());
        assert_legacy(&conn, 3);
        drop(conn);
        drop(open(&db.path()).unwrap());
    }

    #[test]
    fn legacy_ranked_records_start_at_parser_version_zero() {
        let db = TempDb::new();
        let conn = db.legacy(1);
        conn.execute_batch(
            "CREATE TABLE ranked_tier_cache (puuid TEXT PRIMARY KEY, source_kind TEXT);
             INSERT INTO ranked_tier_cache VALUES ('p', 'solo_prev');",
        )
        .unwrap();
        let upgraded = open(&db.path()).unwrap();
        let cache: (String, i64) = upgraded
            .query_row(
                "SELECT source_kind, parser_version FROM ranked_tier_cache WHERE puuid='p'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(cache, ("solo_prev".to_string(), 0));
    }

    #[test]
    fn unfinished_backup_does_not_hide_a_failed_publish_or_prevent_retry() {
        let db = TempDb::new();
        let conn = db.legacy(3);
        fs::write(db.backup().with_extension("partial"), b"interrupted").unwrap();
        fs::create_dir(db.backup()).unwrap();
        assert!(open(&db.path()).is_err());
        assert_legacy(&conn, 3);
        fs::remove_dir(db.backup()).unwrap();
        drop(open(&db.path()).unwrap());
        assert_legacy(&Connection::open(db.backup()).unwrap(), 3);
    }

    #[test]
    fn disk_full_after_backup_rolls_back_and_retries() {
        let db = TempDb::new();
        let mut conn = db.legacy(300);
        let pages: u64 = conn
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .unwrap();
        conn.execute_batch(&format!("PRAGMA max_page_count={pages}"))
            .unwrap();
        let err = upgrade(&mut conn, &db.path(), |_| Ok(u64::MAX)).unwrap_err();
        assert!(err.contains("database or disk is full"), "{err}");
        assert!(err.contains("leaguekit.db.pre-match-key.bak"), "{err}");
        assert_legacy(&conn, 300);
        assert!(db.backup().is_file());
        assert_legacy(&Connection::open(db.backup()).unwrap(), 300);
        drop(conn);
        drop(open(&db.path()).unwrap());
    }

    #[test]
    fn failed_upgrade_rolls_back_quarantine_and_retry_preserves_original_rows() {
        let db = TempDb::new();
        let source = db.legacy(96);
        source.execute_batch(
            "UPDATE matches SET match_json=json_set(match_json,'$.platformMatchId','HN1_2') WHERE game_id=1;
             UPDATE matches SET queue_id=NULL WHERE game_id=96;",
        ).unwrap();
        let err = open(&db.path()).unwrap_err();
        assert!(err.contains("NOT NULL"), "{err}");
        assert_legacy(&source, 96);
        assert_legacy(&Connection::open(db.backup()).unwrap(), 96);
        let count: usize = source
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'quarantined_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        source
            .execute("UPDATE matches SET queue_id=2400 WHERE game_id=96", [])
            .unwrap();
        for _ in 0..2 {
            let upgraded = open(&db.path()).unwrap();
            let preserved: (i64, i64, i64) = upgraded.query_row(
                "SELECT (SELECT COUNT(*) FROM matches),
                        (SELECT COUNT(*) FROM match_participants),
                        (SELECT COUNT(*) FROM quarantined_matches JOIN quarantined_participants USING(game_id)
                         WHERE game_id=1 AND puuid='p' AND json_extract(match_json,'$.platformMatchId')='HN1_2')",
                [], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            ).unwrap();
            assert_eq!(preserved, (95, 95, 1));
        }
        assert_legacy(&Connection::open(db.backup()).unwrap(), 96);
    }

    #[test]
    fn late_failure_restores_earlier_batches_and_retry_backs_up_latest_data() {
        let db = TempDb::new();
        let conn = db.legacy(200);
        conn.execute("UPDATE matches SET queue_id=NULL WHERE game_id=200", [])
            .unwrap();
        let err = open(&db.path()).unwrap_err();
        assert!(err.contains("NOT NULL"), "{err}");
        assert_legacy(&conn, 200);
        conn.execute("UPDATE matches SET queue_id=2400 WHERE game_id=200", [])
            .unwrap();
        drop(open(&db.path()).unwrap());
        let saved = Connection::open(db.backup()).unwrap();
        assert_legacy(&saved, 200);
        let queue: i64 = saved
            .query_row("SELECT queue_id FROM matches WHERE game_id=200", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(queue, 2400);
    }

    #[test]
    fn migration_reuses_released_pages_instead_of_doubling_json_storage() {
        let db = TempDb::new();
        let source = db.legacy(1024);
        let pages: u64 = source
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .unwrap();
        let conn = open(&db.path()).unwrap();
        let after: u64 = conn
            .query_row("PRAGMA page_count", [], |row| row.get(0))
            .unwrap();
        assert!(after < pages * 3 / 2, "pages {pages} -> {after}");
        let n: usize = conn
            .query_row(
                "SELECT COUNT(*) FROM matches JOIN match_participants USING(match_key)
             WHERE json_extract(match_json,'$.padding') = hex(zeroblob(4096))",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(n, 1024);
    }
}
