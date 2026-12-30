use super::*;
use serde_json::json;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
fn game(id: i64, platform: &str, player: &str) -> Value {
    json!({"metadata":{"match_id":format!("{platform}_{id}")},"json":{"gameId":id,"queueId":2400,"gameDuration":900,"gameCreation":1_770_000_000_000_i64 + id*1000,"participants":[{"puuid":player,"teamId":100,"championId":1,"win":true,"kills":5,"deaths":0,"assists":2}]}})
}
async fn serve(bodies: Vec<String>) -> String {
    serve_pages(bodies.into_iter().map(|body| (None, body)).collect()).await
}
async fn serve_pages(bodies: Vec<(Option<usize>, String)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        for (offset, body) in bodies {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut bytes = [0u8; 4096];
            let len = sock.read(&mut bytes).await.unwrap();
            assert!(len > 0);
            if let Some(offset) = offset {
                assert!(String::from_utf8_lossy(&bytes[..len])
                    .contains(&format!("?startIndex={offset}&")));
            }
            let reply=format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",body.len(),body);
            sock.write_all(reply.as_bytes()).await.unwrap();
        }
    });
    url
}
#[tokio::test]
async fn two_tags_failure() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let games: Vec<_> = (1..=40).map(|i| game(i, "HN1", "test-p1")).collect();
    let host = serve(vec![json!({"games":games}).to_string(), "{".into()]).await;
    let map = RwLock::new(HashMap::new());
    let result = fetch_via_sgp(
        &client,
        &map,
        &host,
        "test",
        &storage,
        "test-p1",
        "kiwi",
        SgpFetchOptions {
            start_index: 1,
            max_pages: 1,
            stop_on_known_page: false,
            page_size: Some(40),
        },
    )
    .await;
    let next = map
        .read()
        .await
        .get(&("test-p1".to_string(), "q_2400".to_string()))
        .map_or(0, |c| c.next_offset);
    assert!(result.is_err());
    assert_eq!(storage.count_player_matches("test-p1", &[2400]), 0);
    assert_eq!(next, 0);
}
#[tokio::test]
async fn invalid_row_in_page() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let mut games: Vec<_> = (1..=40).map(|i| game(i, "HN1", "test-p1")).collect();
    games[6] = json!({"json":null});
    games[7] = game(8, "HN1", "someone-else");
    games[8]["json"]["participants"][0]["teamId"] = json!(0);
    games[9]["json"]["participants"][0]["puuid"] = json!("");
    let host = serve(vec![
        json!({"games":games}).to_string(),
        json!({"games":[game(41,"HN1","test-p1")]}).to_string(),
    ])
    .await;
    let map = RwLock::new(HashMap::new());
    let sync = fetch_via_sgp(
        &client,
        &map,
        &host,
        "test",
        &storage,
        "test-p1",
        "all",
        SgpFetchOptions {
            start_index: 0,
            max_pages: 2,
            stop_on_known_page: false,
            page_size: Some(40),
        },
    )
    .await
    .unwrap();
    assert!(sync.can_load_more, "a partial page needs a bounded retry");
    assert_eq!(map.read().await.values().next().unwrap().next_offset, 41);
    assert_eq!(sync.inserted_or_upgraded, 37);
    assert_eq!(storage.count_player_matches("someone-else", &[]), 0);
    assert!(storage
        .list_player_matches("test-p1", &[2400], 50)
        .unwrap()
        .iter()
        .any(|m| m.game_id == 41));
}

#[tokio::test]
async fn unusable_deep_tail_can_be_retried_after_a_head_refresh() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let key = ("target".to_string(), "all".to_string());
    let previous = SgpTagCursor {
        next_offset: 120,
        ..Default::default()
    };
    let map = RwLock::new(HashMap::from([(key.clone(), previous)]));
    let mut bad = game(121, "HN1", "target");
    bad["json"]["participants"]
        .as_array_mut()
        .unwrap()
        .push(json!({"teamId":200,"puuid":""}));
    let host = serve_pages(vec![
        (Some(120), json!({"games":[bad]}).to_string()),
        (
            Some(0),
            json!({"games":[game(1,"HN1","target")]}).to_string(),
        ),
        (
            Some(120),
            json!({"games":[game(121,"HN1","target")]}).to_string(),
        ),
    ])
    .await;
    let fetch = |start_index| {
        fetch_via_sgp(
            &client,
            &map,
            &host,
            "test",
            &storage,
            "target",
            "all",
            SgpFetchOptions {
                start_index,
                max_pages: 1,
                stop_on_known_page: false,
                page_size: None,
            },
        )
    };
    assert!(fetch(120).await.is_err());
    assert_eq!(storage.count_player_matches("target", &[]), 0);
    assert!(fetch(0).await.unwrap().can_load_more);
    let synced = fetch(120).await.unwrap();
    assert_eq!(synced.inserted_or_upgraded, 1);
    assert!(!synced.can_load_more);
    assert_eq!(map.read().await[&key].next_offset, 121);
    assert_eq!(storage.count_player_matches("target", &[]), 2);
}

#[tokio::test]
async fn unusable_head_is_not_an_empty_page() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let map = RwLock::new(HashMap::new());
    let mut missing = game(1, "HN1", "target");
    missing["json"].as_object_mut().unwrap().remove("queueId");
    let host = serve(vec![
        json!({"games":[missing]}).to_string(),
        json!({"games":[]}).to_string(),
    ])
    .await;
    let fetch = || {
        fetch_via_sgp(
            &client,
            &map,
            &host,
            "test",
            &storage,
            "target",
            "all",
            SgpFetchOptions {
                start_index: 0,
                max_pages: 1,
                stop_on_known_page: false,
                page_size: None,
            },
        )
    };
    assert!(fetch().await.is_err(), "allow LCU fallback");
    assert_eq!(fetch().await.unwrap().received, 0);
    assert_eq!(storage.count_player_matches("target", &[]), 0);
}
#[tokio::test]
async fn rejected_storage_row_is_retried_and_a_bad_tag_allows_fallback() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let map = RwLock::new(HashMap::new());
    let mut full = game(1, "HN1", "target");
    full["json"]["participants"]
        .as_array_mut()
        .unwrap()
        .push(json!({"teamId":200,"puuid":"old","championId":2,"win":false,"kills":0,"deaths":5,"assists":0}));
    storage
        .upsert_matches_batch(&parse_sgp_match_history(&json!({"games":[full]})), 1)
        .unwrap();
    full["json"]["participants"][1]["puuid"] = json!("new");
    let mut secondary = game(2, "HN1", "target");
    secondary["json"]["queueId"] = json!(3270);
    let host = serve_pages(vec![
        (
            Some(0),
            json!({"games":[game(1,"HN1","target")]}).to_string(),
        ),
        (Some(0), json!({"games":[secondary]}).to_string()),
        (Some(0), json!({"games":[full]}).to_string()),
    ])
    .await;
    let fetch = |start_index| {
        fetch_via_sgp(
            &client,
            &map,
            &host,
            "test",
            &storage,
            "target",
            "kiwi",
            SgpFetchOptions {
                start_index,
                max_pages: 1,
                stop_on_known_page: false,
                page_size: None,
            },
        )
    };
    let first = fetch(0).await.unwrap();
    assert!(first.needs_lcu && first.can_load_more);
    assert_eq!(first.inserted_or_upgraded, 1);
    assert_eq!(storage.count_player_matches("old", &[]), 1);
    let retry = fetch(1).await.unwrap();
    assert!(!retry.needs_lcu && !retry.can_load_more);
    assert_eq!(storage.count_player_matches("old", &[]), 0);
    assert_eq!(storage.count_player_matches("new", &[]), 1);
}

#[tokio::test]
async fn a_retry_follows_the_displaced_tail_across_a_previously_exhausted_page() {
    for budget in [1, 2] {
        let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let key = ("target".to_string(), "all".to_string());
        let map = RwLock::new(HashMap::from([(
            key.clone(),
            SgpTagCursor {
                next_offset: 120,
                ..Default::default()
            },
        )]));
        let row = |id| game(id, "HN1", "target");
        let mut first: Vec<_> = (121..=160).map(row).collect();
        first[39]["json"]["participants"][0]["puuid"] = json!("");
        let shifted: Vec<_> = (120..=159).map(row).collect();
        let host = serve_pages(vec![
            (Some(120), json!({"games":first}).to_string()),
            (Some(160), json!({"games":[]}).to_string()),
            (Some(120), json!({"games":shifted}).to_string()),
            (Some(160), json!({"games":[row(160)]}).to_string()),
        ])
        .await;
        let fetch = |max_pages| {
            fetch_via_sgp(
                &client,
                &map,
                &host,
                "test",
                &storage,
                "target",
                "all",
                SgpFetchOptions {
                    start_index: 120,
                    max_pages,
                    stop_on_known_page: false,
                    page_size: None,
                },
            )
        };
        assert!(fetch(2).await.unwrap().can_load_more);
        assert!(map.read().await[&key].exhausted);
        assert_eq!(storage.existing_source("HN1_160"), None);
        let mut result = fetch(budget).await.unwrap();
        if budget == 1 {
            assert!(result.can_load_more);
            result = fetch(1).await.unwrap();
        }
        assert_eq!(
            storage.existing_source("HN1_160"),
            Some(DataSourceKind::SgpFull)
        );
        assert_eq!(map.read().await[&key].next_offset, 161);
        assert!(!result.can_load_more);
    }
}

#[tokio::test]
async fn adjacent_retries_keep_their_own_displaced_tail() {
    // A later bad page has its own anchor. A good one must carry the earlier
    // anchor when a whole page of new games has appeared in the meantime.
    for (shift, second_bad) in [(1, true), (41, false), (41, true)] {
        let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let key = ("target".to_string(), "all".to_string());
        let map = RwLock::new(HashMap::from([(
            key.clone(),
            SgpTagCursor {
                next_offset: 120,
                ..Default::default()
            },
        )]));
        let page = |first: i64, reject_tail: bool| {
            let mut rows: Vec<_> = (first..first + 40)
                .map(|id| game(id, "HN1", "target"))
                .collect();
            if reject_tail {
                rows[39]["json"]["participants"][0]["puuid"] = json!("");
            }
            json!({"games":rows}).to_string()
        };
        let mut replies = vec![
            (Some(120), page(121, true)),
            (Some(160), page(161, second_bad)),
            (Some(200), json!({"games":[]}).to_string()),
            (Some(120), page(121 - shift, false)),
            (Some(160), page(161 - shift, false)),
        ];
        if shift == 41 {
            replies.push((Some(200), page(160, false)));
        }
        replies.push((
            Some(199 + shift as usize),
            json!({"games":[game(200,"HN1","target")]}).to_string(),
        ));
        let host = serve_pages(replies).await;
        let fetch = || {
            fetch_via_sgp(
                &client,
                &map,
                &host,
                "test",
                &storage,
                "target",
                "all",
                SgpFetchOptions {
                    start_index: 120,
                    max_pages: 3,
                    stop_on_known_page: false,
                    page_size: None,
                },
            )
        };
        assert!(fetch().await.unwrap().can_load_more);
        assert!(fetch().await.unwrap().can_load_more);
        let result = fetch().await.unwrap();
        assert_eq!(
            storage.existing_source("HN1_160"),
            Some(DataSourceKind::SgpFull)
        );
        if shift == 41 {
            // A full page past the previous high water mark reopens pagination.
            assert!(result.can_load_more);
            assert!(!fetch().await.unwrap().can_load_more);
        } else {
            assert!(!result.can_load_more);
        }
        assert_eq!(
            storage.existing_source("HN1_200"),
            Some(DataSourceKind::SgpFull)
        );
        assert_eq!(map.read().await[&key].next_offset, 200 + shift as usize);
    }
}

#[tokio::test]
async fn permanently_bad_partial_pages_do_not_loop() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let map = RwLock::new(HashMap::new());
    let body = json!({"games":[game(1,"HN1","target"), game(2,"HN1","other")]}).to_string();
    let host = serve(vec![body; 3]).await;
    for attempt in 0..3 {
        let sync = fetch_via_sgp(
            &client,
            &map,
            &host,
            "test",
            &storage,
            "target",
            "all",
            SgpFetchOptions {
                start_index: attempt,
                max_pages: 1,
                stop_on_known_page: false,
                page_size: None,
            },
        )
        .await
        .unwrap();
        assert_eq!(sync.can_load_more, attempt < 2);
        assert_eq!(map.read().await.values().next().unwrap().next_offset, 2);
    }
    assert_eq!(storage.count_player_matches("target", &[]), 1);
}

#[test]
fn annual_rejections_only_block_the_affected_year_or_an_unknown_date() {
    let start = 1_767_196_800_000_i64;
    let end = 1_798_732_800_000_i64;
    for (when, incomplete) in [
        (Some(start - 1), false),
        (Some(start), true),
        (Some(end - 1), true),
        (Some(end), false),
        (Some(0), true),
        (None, true),
    ] {
        let mut good = game(1, "HN1", "target");
        good["json"]["gameCreation"] = json!(start);
        let mut bad = game(2, "HN1", "other");
        bad["json"]["gameCreation"] = json!(when);
        let page = parse_sgp_page(&json!({"games":[good, bad]}), "target").unwrap();
        assert_eq!(page.len(), 2);
        assert_eq!(page.games.len(), 1);
        assert_eq!(page.has_rejections_in(start, end), incomplete, "{when:?}");
    }
}

#[test]
fn seconds_do_not_end_an_annual_page_or_replace_the_millisecond_timestamp() {
    let mut games: Vec<_> = (1..=40).map(|id| game(id, "HN1", "target")).collect();
    games[39]["json"]["gameCreation"] = json!(1_770_000_000);
    let start = 1_767_196_800_000_i64;
    let page = parse_sgp_page(&json!({"games":games}), "target").unwrap();
    assert_eq!(page.len(), 40);
    assert_eq!(page.games.len(), 39);
    assert!(page.games.iter().all(|m| m.game_creation_ms >= start));
    assert!(page.has_rejections_in(start, 1_798_732_800_000));
}

#[test]
fn wire_stats_reject_missing_values_without_conflating_losses_and_zeroes() {
    let mut row = game(123, "HN1", "owner");
    let mut lcu = json!({
        "gameId":123,"gameCreation":1_770_000_000_000_i64,"queueId":2400,"gameDuration":900,
        "participantIdentities":[{"participantId":1,"player":{"puuid":"owner"}}],
        "participants":[{"participantId":1,"teamId":100,"championId":1,
            "stats":{"win":false,"kills":0,"deaths":0,"assists":0}}]
    });
    let parse = |row: &Value| parse_sgp_page(&json!({"games":[row]}), "owner").unwrap().games;
    let store = MatchStorage::open_in_memory().unwrap();
    store.upsert_matches_batch(&parse(&row), 1).unwrap();
    for field in ["win", "championId", "kills", "deaths", "assists"] {
        let mut partial = row.clone();
        partial["json"]["participants"][0].as_object_mut().unwrap().remove(field);
        assert!(parse(&partial).is_empty(), "missing {field}");
        let mut partial = lcu.clone();
        let p = &mut partial["participants"][0];
        let src = if field == "championId" { p } else { &mut p["stats"] };
        src.as_object_mut().unwrap().remove(field);
        assert!(parse_lcu_game_detail(&partial).is_none(), "missing {field}");
    }
    assert!(parse_lcu_game_detail(&lcu).is_some());
    lcu["gameCreation"] = json!(1_770_000_000);
    assert!(parse_lcu_game_detail(&lcu).is_none());
    row["json"]["participants"][0]["win"] = json!(false);
    row["json"]["participants"][0]["kills"] = json!(0);
    assert_eq!(store.upsert_matches_batch(&parse(&row), 2).unwrap(), 1);
    let saved = store.list_player_matches("owner", &[], 1).unwrap();
    assert!(!saved[0].participants[0].win);
    assert_eq!(saved[0].participants[0].kills, 0);
}

#[test]
fn lcu_accepts_legacy_ids_and_rejects_conflicting_identities() {
    let mut payload = json!({
        "gameId": 123, "gameCreation": 1770000000000_i64, "gameDuration": 42, "queueId": 0,
        "participantIdentities": [{"participantId": 1, "player": {"puuid": "owner"}}],
        "participants": [{"participantId": 1, "teamId": 100, "championId":1,
            "stats":{"win":false,"kills":0,"deaths":0,"assists":0}}]
    });
    assert!(parse_lcu_game_detail(&payload)
        .unwrap()
        .platform_match_id
        .is_empty());
    payload["platformId"] = json!("hn1");
    assert_eq!(
        parse_lcu_game_detail(&payload).unwrap().match_key(),
        "HN1_123"
    );
    payload["platformMatchId"] = json!("HN1_123");
    assert_eq!(
        parse_lcu_game_detail(&payload).unwrap().match_key(),
        "HN1_123"
    );
    for wrong in ["HN10_123", "HN1_999"] {
        payload["platformMatchId"] = json!(wrong);
        assert!(parse_lcu_game_detail(&payload).is_none());
    }
}

#[test]
fn wire_metadata_rejects_missing_fields_but_accepts_short_custom_games() {
    let mut short = game(1, "HN1", "target");
    short["json"]["queueId"] = json!(0);
    short["json"]["gameDuration"] = json!(1);
    let parse = |g: &Value| {
        parse_sgp_page(&json!({"games":[g]}), "target")
            .unwrap()
            .games
            .len()
    };
    assert_eq!(parse(&short), 1);
    for key in ["queueId", "gameDuration", "gameCreation"] {
        let mut bad = short.clone();
        bad["json"].as_object_mut().unwrap().remove(key);
        assert_eq!(parse(&bad), 0);
    }
    short["json"]["gameId"] = json!(2);
    assert_eq!(parse(&short), 0);
    short["json"]["gameId"] = json!(1);
    short["json"]["platformId"] = json!("HN10");
    assert_eq!(parse(&short), 0);
}

#[tokio::test]
async fn cache_only_delay() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let games:Vec<_>=(1..=5).map(|i|{
            let mut g=game(i,"HN1","test-p1");
            for n in 1..=9 {
                g["json"]["participants"].as_array_mut().unwrap().push(json!({"puuid":format!("player{i}-{n}"),"teamId":if n<5 {100} else {200},"championId":n+1,"win":n<5,"kills":0,"deaths":0,"assists":0}));
            }
            g
        }).collect();
    storage
        .upsert_matches_batch_counts(&parse_sgp_match_history(&json!({"games":games})), 1)
        .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let val = count.clone();
    let server = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            val.fetch_add(1, Ordering::SeqCst);
            drop(socket);
        }
    });
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(200))
        .build()
        .unwrap();
    let map = RwLock::new(HashMap::new());
    let creds = LcuCredentials {
        port,
        token: "test".into(),
        source: "test",
        install_dir: None,
    };
    let got = sync_and_score_player(
        &client,
        &client,
        &map,
        Some(&creds),
        &storage,
        &Default::default(),
        &Default::default(),
        "test-p1",
        true,
        "kiwi",
        false,
        true,
        None,
        0,
        3,
        200,
    )
    .await
    .unwrap();
    server.abort();
    assert_eq!(got.matches.len(), 5);
    assert_eq!(count.load(Ordering::SeqCst), 0);
}
pub(super) fn synthetic(n: usize) -> Vec<NormalizedMatch> {
    let games:Vec<_>=(0..n).map(|g|{
            let parts:Vec<_>=(0..10).map(|i|{
                let me=i==0;
                json!({
                    "puuid":if me{"target".to_owned()}else{format!("p{g}-{i}")},
                    "teamId":if i<5{100}else{200},"championId":i+1,
                    "win":(i<5)==(g%2==0),"kills":if me{23}else{5},"deaths":if me{2}else{8},
                    "assists":if me{26}else{8},"champLevel":18,"goldEarned":if me{19000}else{9500},
                    "totalDamageDealtToChampions":if me{56000}else{13000},"totalDamageTaken":16000,"damageSelfMitigated":12000,
                    "totalTimeSpentDead":if me{40}else{140},"summoner1Id":4,"summoner2Id":32
                })
            }).collect();
            json!({"json":{"gameId":g+1,"platformId":"HN1","queueId":2400,"gameDuration":1000,"gameCreation":1780000000000_i64 - (g as i64)*1500000,"participants":parts}})
        }).collect();
    parse_sgp_match_history(&json!({"games":games}))
}
fn anchor(id: &str, score: f64, source: &str) -> RankedCacheEntry {
    RankedCacheEntry {
        puuid: id.to_string(),
        tier: "EMERALD".to_string(),
        division: "II".to_string(),
        lp: 0,
        numeric_score: Some(score),
        fetched_at_ms: now_ms() as i64,
        games: if source == "solo_current" { 100 } else { 0 },
        source_kind: source.to_string(),
        parser_version: crate::storage::RANK_PARSER_VERSION,
    }
}
#[tokio::test]
async fn queues_and_annual_report_share_the_same_lobby() {
    let data = synthetic(30);
    let db = Arc::new(MatchStorage::open_in_memory().unwrap());
    db.upsert_matches_batch_counts(&data, 1).unwrap();
    for g in &data {
        for p in &g.participants[1..] {
            db.upsert_ranked_cache(&anchor(&p.puuid, 2600., "solo_current"))
                .unwrap();
        }
    }
    let http = Client::new();
    let mut results = Vec::new();
    for queue in ["kiwi", "ranked", "aram"] {
        let snap = sync_and_score_player(
            &http,
            &http,
            &RwLock::new(HashMap::new()),
            None,
            &db,
            &Default::default(),
            &Default::default(),
            "target",
            false,
            queue,
            false,
            true,
            None,
            0,
            3,
            200,
        )
        .await
        .unwrap();
        let mmr = snap.haidou_mmr.unwrap();
        assert_eq!(mmr, annual(&db));
        results.push(mmr.estimated_score);
    }
    assert_eq!(results, vec![Some(2600); 3]);
}

fn annual(db: &MatchStorage) -> HaidouMmrEstimate {
    use crate::lcu::annual_report::{build_annual_report, AnnualSyncMeta};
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
    let report = build_annual_report(
        db,
        &Default::default(),
        &Default::default(),
        "target",
        2026,
        "target",
        "",
        meta,
    )
    .unwrap();
    let wire = serde_json::to_value(&report.mmr).unwrap();
    assert_eq!(
        wire["estimatedScore"],
        serde_json::json!(report.mmr.estimate.estimated_score)
    );
    assert!(wire.get("poolPercentile").is_none());
    report.mmr.estimate
}

#[test]
fn annual_rejects_sparse_stale_and_unrelated_ranks() {
    let db = MatchStorage::open_in_memory().unwrap();
    db.upsert_matches_batch_counts(&synthetic(20), 1).unwrap();
    db.upsert_ranked_cache(&anchor("p0-5", 2600., "solo_current"))
        .unwrap();
    let baseline = annual(&db);
    assert_eq!(baseline.estimated_score, None);
    assert_eq!(baseline.tier_step_index, None);
    assert_eq!(baseline.ranked_anchors, 1);
    for i in 0..20 {
        for id in [format!("unrelated-{i}"), format!("p{i}-1")] {
            db.upsert_ranked_cache(&anchor(&id, 3200., "solo_current"))
                .unwrap();
        }
        let mut old = anchor(&format!("p{i}-6"), 1200., "flex_prev");
        old.fetched_at_ms -= RANKED_CACHE_TTL_MS + 1;
        db.upsert_ranked_cache(&old).unwrap();
    }
    assert_eq!(annual(&db), baseline);
}

#[test]
fn lobby_filters_remakes_other_modes_and_repeated_opponents() {
    let mut games = synthetic(26);
    games[0].game_duration_sec = 299;
    games[1].queue_id = 420;
    games[2].queue_id = 3270;
    let mut ranks = HashMap::new();
    for (idx, game) in games.iter_mut().enumerate() {
        game.participants[1].puuid = "frequent".into();
        if idx < 17 {
            game.participants[5].puuid = "repeat".into();
        }
        for p in &game.participants[5..] {
            let score = if p.puuid == "repeat" || !(2..22).contains(&idx) {
                3200.
            } else {
                1600.
            };
            ranks.insert(p.puuid.clone(), anchor(&p.puuid, score, "solo_current"));
        }
    }
    games.reverse();
    games.push(games.last().unwrap().clone());
    let result = lobby::estimate(&games, "target", &ranks, now_ms() as i64);
    assert_eq!(result.valid_kiwi_games, 20);
    assert_eq!(result.ranked_anchors, 86);
    assert_eq!(result.covered_games, 20);
    assert_eq!(result.party_game_pct, 100.);
    assert_eq!(result.sample_quality, "low");
    assert!((1600..1620).contains(&result.estimated_score.unwrap()));
    assert_eq!(
        (result.lower_quartile, result.upper_quartile),
        (Some(1600), Some(1600))
    );
}

#[test]
fn lobby_minimums_symmetric_outliers_and_source_quality() {
    let games = synthetic(20);
    let mut ranks = HashMap::new();
    for (g, game) in games.iter().enumerate() {
        for (p, x) in game.participants[5..7].iter().zip([1200., 2800.]) {
            ranks.insert(p.puuid.clone(), anchor(&p.puuid, x, "flex_prev"));
        }
        let result = lobby::estimate(&games, "target", &ranks, now_ms() as i64);
        assert_eq!(result.estimated_score, (g >= 2).then_some(2000));
        if result.available {
            assert_eq!(result.sample_quality, "low");
        }
    }
    let now = now_ms() as i64;
    assert!(!lobby::estimate(&games[..4], "target", &ranks, now).available);
    assert_eq!(
        lobby::estimate(&games, "target", &ranks, now).prev_season_anchors,
        40
    );
    assert!(!lobby::estimate(&games, "target", &ranks, now + RANKED_CACHE_TTL_MS + 1).available);
    assert!(!lobby::estimate(&games, "target", &ranks, now - 60_000).available);
}

#[tokio::test]
async fn failed_sqlite_commit_does_not_publish_cursor_and_can_retry() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let body = json!({"games":[game(7,"HN1","target"), game(7,"HN10","target")]}).to_string();
    let host = serve(vec![body.clone(), body]).await;
    let map = RwLock::new(HashMap::new());
    let fetch = || {
        fetch_via_sgp(
            &client,
            &map,
            &host,
            "test",
            &storage,
            "target",
            "all",
            SgpFetchOptions {
                start_index: 1,
                max_pages: 1,
                stop_on_known_page: false,
                page_size: Some(40),
            },
        )
    };
    storage.set_query_only_for_test(true);
    assert!(fetch().await.is_err());
    assert!(map.read().await.is_empty());
    storage.set_query_only_for_test(false);
    assert_eq!(fetch().await.unwrap().inserted_or_upgraded, 2);
    assert_eq!(storage.count_player_matches("target", &[2400]), 2);
    assert_eq!(map.read().await.values().next().unwrap().next_offset, 2);
}

#[tokio::test]
async fn concurrent_head_and_deep_requests_keep_the_farthest_committed_cursor() {
    let storage = Arc::new(MatchStorage::open_in_memory().unwrap());
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let map = RwLock::new(HashMap::new());
    let first: Vec<_> = (1..=40).map(|id| game(id, "HN1", "target")).collect();
    let head = json!({"games":first}).to_string();
    let next = json!({"games":[game(41,"HN1","target")]}).to_string();
    let host_a = serve(vec![head.clone(), next]).await;
    let host_b = serve(vec![head]).await;
    let opts = |max_pages| SgpFetchOptions {
        start_index: 0,
        max_pages,
        stop_on_known_page: false,
        page_size: Some(40),
    };
    let (deep, shallow) = tokio::join!(
        fetch_via_sgp(
            &client,
            &map,
            &host_a,
            "test",
            &storage,
            "target",
            "all",
            opts(2)
        ),
        fetch_via_sgp(
            &client,
            &map,
            &host_b,
            "test",
            &storage,
            "target",
            "all",
            opts(1)
        )
    );
    assert_eq!(
        deep.unwrap().inserted_or_upgraded + shallow.unwrap().inserted_or_upgraded,
        41
    );
    let map = map.read().await;
    let cursor = map.values().next().unwrap();
    assert_eq!(cursor.next_offset, 41);
    assert!(cursor.exhausted);
}

#[test]
fn report_excludes_games_outside_the_selected_calendar_year() {
    let mut games = synthetic(40);
    let db = MatchStorage::open_in_memory().unwrap();
    let (_, end) = crate::lcu::annual_report::year_range_cst_ms(2026);
    for (i, g) in games.iter_mut().enumerate() {
        if i < 20 {
            g.game_creation_ms = end + i as i64 * 1000000;
        }
        for p in &g.participants[5..] {
            let value = if i < 20 { 1800. } else { 2600. };
            db.upsert_ranked_cache(&anchor(&p.puuid, value, "solo_current"))
                .unwrap();
        }
    }
    db.upsert_matches_batch_counts(&games, 1).unwrap();
    let recent = lobby::from_storage(&db, "target", (0, i64::MAX))
        .unwrap()
        .unwrap();
    assert_eq!(recent.estimated_score, Some(1800));
    let year = annual(&db);
    assert_eq!(year.estimated_score, Some(2600));
    assert_eq!(year.tier_label.as_deref(), Some("流光翡翠 II"));
    assert_eq!(year.tier_step_index, Some(5));
    assert_eq!(year.sample_quality, "high");
}

#[test]
fn old_ambiguous_ranks_keep_the_same_score_as_reparsed_season_highs() {
    let db = MatchStorage::open_in_memory().unwrap();
    let games = synthetic(5);
    db.upsert_matches_batch(&games, 1).unwrap();
    let now = now_ms() as i64;
    let response = json!({
        "queues": [],
        "highestPreviousSeasonEndTier": "GOLD",
        "highestPreviousSeasonEndDivision": "II"
    });
    for i in 0..5 {
        let id = format!("p{i}-5");
        let mut old = parse_ranked_stats_to_cache(&id, &response, now);
        old.parser_version = 0;
        old.source_kind = "solo_prev".into();
        db.upsert_ranked_cache(&old).unwrap();
        db.upsert_ranked_cache(&anchor(&format!("p{i}-6"), 2300., "solo_current"))
            .unwrap();
    }
    let before = lobby::from_storage(&db, "target", (0, i64::MAX))
        .unwrap()
        .unwrap();
    assert!(before.available);
    assert_eq!(before, annual(&db));
    for i in 0..5 {
        let id = format!("p{i}-5");
        let cached = db.get_ranked_cache(&id, 0, now).unwrap();
        let parsed = parse_ranked_stats_to_cache(&id, &response, now);
        assert!(cached.needs_refresh());
        assert_eq!(cached.source_kind, parsed.source_kind);
        assert_eq!(cached.numeric_score, parsed.numeric_score);
        db.upsert_ranked_cache(&parsed).unwrap();
        assert!(!db.get_ranked_cache(&id, 0, now).unwrap().needs_refresh());
    }
    let after = annual(&db);
    assert_eq!(after.estimated_score, before.estimated_score);
    assert_eq!(after.pending_lookups + 5, before.pending_lookups);
    assert_eq!(
        after,
        lobby::from_storage(&db, "target", (0, i64::MAX))
            .unwrap()
            .unwrap()
    );
}
