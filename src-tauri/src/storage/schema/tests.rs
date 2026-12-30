use crate::storage::{
    tests::{legacy_store, mk_match},
    DataSourceKind, MatchStorage, NormalizedParticipant, UpsertOutcome, ANNUAL_EXTRAS_SCHEMA_VER,
};
use rusqlite::params;

#[test]
fn same_time_index_survives_truncated_and_duplicate_legacy_rosters() {
    for duplicate in [false, true] {
        let store = legacy_store();
        let mut game = mk_match(123, 2400, DataSourceKind::SgpFull);
        game.participants[0].annual_extras.schema_ver = ANNUAL_EXTRAS_SCHEMA_VER;
        let other = game.participants[0].clone();
        if duplicate {
            game.participants.push(other.clone());
        }
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE matches SET match_json=?1",
                [serde_json::to_string(&game).unwrap()],
            )
            .unwrap();
            conn.execute(
                "UPDATE match_participants SET game_creation_ms=?1",
                [game.game_creation_ms],
            )
            .unwrap();
        }
        store.init_schema().unwrap();
        store.init_schema().unwrap();
        assert_eq!(store.count_player_matches("stale", &[]), 1);
        let familiar = store
            .query_familiar_encounters_sql("p-1", &["stale".into()], 300, 50)
            .unwrap();
        assert_eq!(familiar["stale"].0, 1);
        let ready = || {
            store
                .list_player_match_keys_in_range("p-1", &[], 0, i64::MAX, 300, 1)
                .unwrap()[0]
                .2
        };
        assert!(!ready());
        game.participants.truncate(1);
        assert_eq!(
            store
                .upsert_matches_batch(std::slice::from_ref(&game), 3)
                .unwrap(),
            0
        );
        game.participants.push(NormalizedParticipant {
            puuid: "stale".into(),
            ..other
        });
        assert_eq!(
            store.upsert_match(&game, 4).unwrap(),
            UpsertOutcome::Updated
        );
        assert!(ready());
    }
}

#[test]
fn conflicting_legacy_ids_are_archived_even_without_a_competing_row() {
    for competing in [false, true] {
        let store = legacy_store();
        let mut bad = mk_match(999, 2400, DataSourceKind::SgpFull);
        bad.platform_match_id = "HN1_123".into();
        bad.participants[0].puuid = "quarantined".into();
        let raw = serde_json::to_string(&bad).unwrap();
        {
            let conn = store.conn.lock().unwrap();
            if !competing {
                conn.execute_batch("DELETE FROM match_participants; DELETE FROM matches;")
                    .unwrap();
            }
            conn.execute(
                "INSERT INTO matches VALUES (999,2400,?1,1100,'KIWI','sgp',?2,100)",
                params![bad.game_creation_ms, raw],
            )
            .unwrap();
            conn.execute("INSERT INTO match_participants VALUES (999,'quarantined',2400,?1,1100,25,100,1,10,4,22,32,4)", [bad.game_creation_ms]).unwrap();
        }
        store.init_schema().unwrap();
        store.init_schema().unwrap();
        assert_eq!(store.count_player_matches("quarantined", &[]), 0);
        assert_eq!(store.latest_player_platform_match_id("quarantined"), None);
        assert_eq!(
            store.count_player_matches("p-1", &[]),
            usize::from(competing)
        );
        let good = mk_match(123, 2400, DataSourceKind::SgpFull);
        assert_eq!(store.upsert_matches_batch(&[good], 200).unwrap(), 1);
        bad.platform_match_id = "HN1_999".into();
        assert_eq!(
            store.upsert_match(&bad, 201).unwrap(),
            UpsertOutcome::Inserted
        );
        let preserved: String = store.conn.lock().unwrap().query_row(
            "SELECT match_json FROM quarantined_matches JOIN quarantined_participants USING (game_id)
             WHERE game_id=999 AND puuid='quarantined'", [], |row| row.get(0)).unwrap();
        assert_eq!(preserved, raw);
    }
}

#[test]
fn previous_match_key_libraries_isolate_conflicts_and_flag_equal_length_duplicates() {
    let store = MatchStorage::open_in_memory().unwrap();
    let mut good = mk_match(123, 2400, DataSourceKind::SgpFull);
    good.participants[0].annual_extras.schema_ver = ANNUAL_EXTRAS_SCHEMA_VER;
    let mut other = good.participants[0].clone();
    other.puuid = "other".into();
    good.participants.push(other);
    let mut conflict = mk_match(456, 2400, DataSourceKind::SgpFull);
    conflict.participants[0].puuid = "bad".into();
    store
        .upsert_matches_batch(&[good.clone(), conflict.clone()], 100)
        .unwrap();
    {
        let conn = store.conn.lock().unwrap();
        conn.execute_batch(
            "DROP TABLE pending_match_rosters;
             UPDATE matches SET game_id=999, match_json=json_set(match_json,'$.gameId',999)
               WHERE match_key='HN1_456';
             UPDATE matches SET match_json=json_set(match_json,'$.participants[1].puuid','p-1')
               WHERE match_key='HN1_123';",
        )
        .unwrap();
    }
    store.init_schema().unwrap();
    store.init_schema().unwrap();
    assert_eq!(store.count_player_matches("bad", &[]), 0);
    assert_eq!(store.existing_source("HN1_456"), None);
    assert!(!store.are_all_known_sgp(&[good.match_key()]));
    assert_eq!(store.count_player_matches("other", &[]), 1);
    assert_eq!(
        store.upsert_match(&good, 200).unwrap(),
        UpsertOutcome::Updated
    );
    assert!(store.are_all_known_sgp(&[good.match_key()]));
    assert_eq!(
        store.upsert_match(&conflict, 200).unwrap(),
        UpsertOutcome::Inserted
    );
    let saved: String = store
        .conn
        .lock()
        .unwrap()
        .query_row(
            "SELECT puuid FROM quarantined_participants WHERE game_id=999",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(saved, "bad");
}

#[test]
fn platformless_legacy_slots_require_every_indexed_player_before_upgrade() {
    for stale_index in [true, false] {
        let store = legacy_store();
        let mut previous = mk_match(123, 2400, DataSourceKind::LcuDetailFallback);
        previous.platform_match_id.clear();
        let mut missing = previous.participants[0].clone();
        missing.puuid.clear();
        missing.team_id = 200;
        previous.participants.push(missing);
        {
            let conn = store.conn.lock().unwrap();
            conn.execute(
                "UPDATE matches SET match_json=?1, data_source='lcu'",
                [serde_json::to_string(&previous).unwrap()],
            )
            .unwrap();
            if !stale_index {
                conn.execute("DELETE FROM match_participants WHERE puuid='stale'", [])
                    .unwrap();
            }
        }
        store.init_schema().unwrap();
        let mut incoming = previous;
        incoming.platform_match_id = "HN1_123".to_owned();
        incoming.data_source = DataSourceKind::SgpFull;
        incoming.participants[1].puuid = "other".into();
        let outcome = store.upsert_match(&incoming, 2).unwrap();
        if stale_index {
            assert_eq!(outcome, UpsertOutcome::SkippedIncomplete);
            assert_eq!(store.count_player_matches("stale", &[]), 1);
        } else {
            assert_eq!(outcome, UpsertOutcome::Upgraded);
            assert_eq!(store.count_player_matches("other", &[]), 1);
        }
    }
}

#[test]
fn unknown_team_on_a_known_player_cannot_fill_an_unidentified_slot() {
    let store = legacy_store();
    let mut previous = mk_match(123, 2400, DataSourceKind::SgpFull);
    let mut missing = previous.participants[0].clone();
    missing.puuid.clear();
    missing.team_id = 200;
    previous.participants[0].team_id = 0;
    previous.participants.push(missing);
    store
        .conn
        .lock()
        .unwrap()
        .execute(
            "UPDATE matches SET match_json=?1",
            [serde_json::to_string(&previous).unwrap()],
        )
        .unwrap();
    store.init_schema().unwrap();
    let mut incoming = previous;
    incoming.participants[0].team_id = 200;
    incoming.participants[1].team_id = 100;
    incoming.participants[1].puuid = "other".into();
    assert_eq!(
        store.upsert_match(&incoming, 2).unwrap(),
        UpsertOutcome::SkippedIncomplete
    );
    incoming.participants[0].team_id = 100;
    incoming.participants[1].team_id = 200;
    assert_eq!(
        store.upsert_match(&incoming, 3).unwrap(),
        UpsertOutcome::Updated
    );
}
