use super::*;
use crate::storage::tests::mk_match;

fn two_teams(id: i64) -> NormalizedMatch {
    let mut game = mk_match(id, 2400, DataSourceKind::SgpFull);
    let mut opponent = game.participants[0].clone();
    opponent.puuid = "opponent".into();
    opponent.team_id = 200;
    game.participants.push(opponent);
    game
}

#[test]
fn exact_platform_key_does_not_authorize_a_disjoint_multi_player_roster() {
    for source in [DataSourceKind::SgpFull, DataSourceKind::LcuDetailFallback] {
        let store = MatchStorage::open_in_memory().unwrap();
        let mut original = two_teams(123);
        original.data_source = source;
        for i in 2..10 {
            let mut member = original.participants[i % 2].clone();
            member.puuid = format!("original-{i}");
            original.participants.push(member);
        }
        store.upsert_match(&original, 1).unwrap();
        let mut unrelated = original.clone();
        for p in &mut unrelated.participants {
            p.puuid.push_str("-other");
        }
        assert_eq!(
            store.upsert_match(&unrelated, 2).unwrap(),
            UpsertOutcome::SkippedAmbiguous
        );
        assert_eq!(store.count_player_matches("p-1-other", &[]), 0);
        let mut corrected = original.clone();
        corrected.participants[0].puuid = "p-1-new".into();
        assert_eq!(
            store.upsert_match(&corrected, 3).unwrap(),
            UpsertOutcome::Updated
        );
    }
}

#[test]
fn lobby_notices_cover_old_and_new_players_only_after_commit() {
    use std::sync::{Arc, Mutex};
    let store = Arc::new(MatchStorage::open_in_memory().unwrap());
    let weak = Arc::downgrade(&store);
    let notices = Arc::new(Mutex::new(Vec::new()));
    let received = notices.clone();
    store.set_lobby_invalidator(move |mut ids| {
        let db = weak.upgrade().unwrap();
        assert!(db.conn.try_lock().unwrap().is_autocommit());
        ids.sort();
        received.lock().unwrap().push(ids);
    });
    let mut game = two_teams(1);
    game.data_source = DataSourceKind::LcuDetailFallback;
    store.upsert_match(&game, 1).unwrap();
    store.upsert_match(&game, 2).unwrap();
    game.data_source = DataSourceKind::SgpFull;
    store.upsert_match(&game, 3).unwrap();
    game.participants[1].puuid = "new".into();
    let mut other = two_teams(2);
    other.queue_id = 3270;
    store
        .upsert_matches_batch(&[game.clone(), other], 4)
        .unwrap();
    game.queue_id = 420;
    store.upsert_match(&game, 5).unwrap();
    game.participants[0].kills += 1;
    store.upsert_match(&game, 6).unwrap();
    store
        .conn
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TEMP TRIGGER reject_match BEFORE INSERT ON matches WHEN NEW.game_id=4
         BEGIN SELECT RAISE(ABORT, 'abort batch'); END;",
        )
        .unwrap();
    assert!(store
        .upsert_matches_batch(&[two_teams(3), two_teams(4)], 7)
        .is_err());
    assert_eq!(
        *notices.lock().unwrap(),
        vec![
            vec!["opponent", "p-1"],
            vec!["opponent", "p-1"],
            vec!["new", "opponent", "p-1"],
            vec!["new", "p-1"],
        ]
    );
}

#[test]
fn missing_metadata_and_conflicting_ids_cannot_replace_a_match() {
    let store = MatchStorage::open_in_memory().unwrap();
    let original = two_teams(123);
    store.upsert_match(&original, 1).unwrap();
    for change in [
        |g: &mut NormalizedMatch| g.game_duration_sec = 0,
        |g: &mut NormalizedMatch| g.queue_id = 0,
        |g: &mut NormalizedMatch| g.game_creation_ms = 0,
        |g: &mut NormalizedMatch| g.game_creation_ms /= 1000,
        |g: &mut NormalizedMatch| g.game_id = 999,
    ] {
        let mut partial = original.clone();
        change(&mut partial);
        assert_eq!(store.upsert_matches_batch(&[partial], 2).unwrap(), 0);
    }
    let (payload, ts): (String, i64) = store
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT match_json, fetched_at_ms FROM matches", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    assert_eq!(payload, serde_json::to_string(&original).unwrap());
    assert_eq!(ts, 1);
    let mut short = two_teams(124);
    short.queue_id = 0;
    short.game_duration_sec = 1;
    assert_eq!(
        store.upsert_match(&short, 3).unwrap(),
        UpsertOutcome::Inserted
    );
    assert_eq!(
        store.upsert_match(&short, 4).unwrap(),
        UpsertOutcome::Updated
    );
}

#[test]
fn incomplete_refresh_keeps_the_original_payload_and_index() {
    let store = MatchStorage::open_in_memory().unwrap();
    let original = two_teams(1);
    store.upsert_match(&original, 100).unwrap();
    for change in [
        |game: &mut NormalizedMatch| game.participants.clear(),
        |game: &mut NormalizedMatch| {
            game.participants.remove(0);
        },
        |game: &mut NormalizedMatch| game.participants[1].puuid = " ".into(),
        |game: &mut NormalizedMatch| game.participants[1].puuid = "p-1".into(),
        |game: &mut NormalizedMatch| game.participants[1].team_id = 0,
        |game: &mut NormalizedMatch| game.participants[1].team_id = 100,
    ] {
        let mut partial = original.clone();
        change(&mut partial);
        assert_eq!(
            store.upsert_match(&partial, 200).unwrap(),
            UpsertOutcome::SkippedIncomplete
        );
    }
    for player in ["p-1", "opponent"] {
        let history = store.list_player_matches(player, &[], 10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(
            serde_json::to_value(&history[0]).unwrap(),
            serde_json::to_value(&original).unwrap()
        );
    }
    let mut corrected = original;
    corrected.participants[1].puuid = "new-opponent".into();
    assert_eq!(
        store.upsert_match(&corrected, 300).unwrap(),
        UpsertOutcome::Updated
    );
    assert_eq!(store.count_player_matches("opponent", &[]), 0);
    assert_eq!(store.count_player_matches("new-opponent", &[]), 1);
}

#[test]
fn platformless_refresh_requires_player_overlap_and_a_positive_time() {
    for time in [100, 0, -1] {
        let store = MatchStorage::open_in_memory().unwrap();
        let mut old = mk_match(1, 2400, DataSourceKind::LcuDetailFallback);
        old.platform_match_id.clear();
        old.game_creation_ms = time;
        assert_eq!(
            store.upsert_match(&old, 100).unwrap(),
            UpsertOutcome::Inserted
        );
        let mut other = old.clone();
        other.participants[0].puuid = "other".into();
        assert_eq!(
            store.upsert_match(&other, 200).unwrap(),
            UpsertOutcome::SkippedAmbiguous
        );
        old.participants[0].kills += 1;
        let expected = if time > 0 {
            UpsertOutcome::Updated
        } else {
            UpsertOutcome::SkippedAmbiguous
        };
        assert_eq!(store.upsert_match(&old, 300).unwrap(), expected);
        assert_eq!(store.count_player_matches("p-1", &[]), 1);
        assert_eq!(store.count_player_matches("other", &[]), 0);
        if time <= 0 {
            old.platform_match_id = "HN1_1".into();
            assert_eq!(
                store.upsert_match(&old, 400).unwrap(),
                UpsertOutcome::Inserted
            );
            assert_eq!(store.count_player_matches("p-1", &[]), 2);
        }
    }
}

#[test]
fn batch_results_preserve_order_and_reject_multiple_platform_candidates() {
    let store = MatchStorage::open_in_memory().unwrap();
    let hn1 = two_teams(1);
    let mut hn10 = hn1.clone();
    hn10.platform_match_id = "HN10_1".into();
    let mut unknown = hn1.clone();
    unknown.platform_match_id.clear();
    unknown.participants[0].kills = 0;
    let mut empty = two_teams(2);
    empty.participants.clear();
    let outcomes = store
        .upsert_matches_batch_outcomes(&[hn1, empty, hn10, unknown], 100)
        .unwrap();
    assert_eq!(
        outcomes,
        [
            UpsertOutcome::Inserted,
            UpsertOutcome::SkippedIncomplete,
            UpsertOutcome::Inserted,
            UpsertOutcome::SkippedAmbiguous,
        ]
    );
    let history = store.list_player_matches("p-1", &[], 10).unwrap();
    assert_eq!(history.len(), 2);
    assert!(history.iter().all(|g| g.participants[0].kills > 0));
}

#[test]
fn batch_skips_partial_upgrade_and_collision_but_accepts_a_later_retry() {
    let store = MatchStorage::open_in_memory().unwrap();
    let sgp = two_teams(1);
    let mut lcu = sgp.clone();
    lcu.data_source = DataSourceKind::LcuDetailFallback;
    lcu.platform_match_id.clear();
    let mut collision = lcu.clone();
    for player in &mut collision.participants {
        player.puuid.push_str("-other");
    }
    let mut partial = sgp.clone();
    partial.participants.truncate(1);
    let counts = store
        .upsert_matches_batch_counts(&[lcu.clone(), partial, collision, two_teams(2)], 100)
        .unwrap();
    assert_eq!(counts, (2, 2));
    assert_eq!(
        store.existing_source(&lcu.match_key()),
        Some(DataSourceKind::LcuDetailFallback)
    );
    assert_eq!(store.existing_source(&sgp.match_key()), None);
    assert_eq!(store.count_player_matches("opponent", &[]), 2);
    assert_eq!(
        store.upsert_match(&sgp, 200).unwrap(),
        UpsertOutcome::Upgraded
    );
    assert_eq!(store.count_player_matches("opponent", &[]), 2);
}
