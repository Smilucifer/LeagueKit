use super::{match_key, DataSourceKind, MatchStorage, NormalizedMatch, UpsertOutcome};
use rusqlite::{params, Transaction};
use std::collections::HashSet;

#[cfg(test)]
mod tests;

pub(super) fn consistent_id(platform_match_id: &str, game_id: i64) -> bool {
    game_id > 0
        && platform_match_id
            .trim()
            .rsplit_once('_')
            .is_none_or(|(platform, id)| {
                !platform.trim().is_empty() && id.parse::<i64>() == Ok(game_id)
            })
}

impl NormalizedMatch {
    pub(crate) fn has_consistent_id(&self) -> bool {
        consistent_id(&self.platform_match_id, self.game_id)
    }

    pub(crate) fn has_valid_roster(&self) -> bool {
        let mut players = HashSet::with_capacity(self.participants.len());
        !self.participants.is_empty()
            && self.participants.iter().all(|p| {
                p.team_id > 0 && !p.puuid.trim().is_empty() && players.insert(p.puuid.as_str())
            })
    }

    // Only uncertain legacy rosters need this additional payload read.
    fn repairs_mixed_index(
        &self,
        tx: &Transaction<'_>,
        old_key: &str,
        indexed: &[String],
    ) -> rusqlite::Result<bool> {
        if self.data_source != DataSourceKind::SgpFull
            || self.platform_match_id.trim().is_empty()
            || self.game_creation_ms <= 0
        {
            return Ok(false);
        }
        let payload: String = tx.query_row(
            "SELECT match_json FROM matches WHERE match_key=?1",
            [old_key],
            |row| row.get(0),
        )?;
        let Ok(old) = serde_json::from_str::<NormalizedMatch>(&payload) else {
            return Ok(false);
        };
        if old.match_key() != old_key
            || (!old.platform_match_id.trim().is_empty() && self.match_key() != old_key)
            || old.game_id != self.game_id
            || old.game_creation_ms != self.game_creation_ms
            || old.queue_id != self.queue_id
            || old.participants.len() > self.participants.len()
        {
            return Ok(false);
        }
        // A truncated but otherwise valid roster was retained specifically
        // because additional same-time, same-queue index entries existed. Old
        // LCU rows without a platform also cannot justify dropping any link.
        if (old.has_valid_roster() || old.platform_match_id.trim().is_empty())
            && indexed
                .iter()
                .any(|id| !self.participants.iter().any(|p| &p.puuid == id))
        {
            return Ok(false);
        }
        // Reserve known identities first, including players with no old team.
        // Then assign each anonymous slot to a distinct remaining teammate.
        let mut remaining: Vec<_> = self.participants.iter().collect();
        let mut verified = HashSet::new();
        let mut missing_teams = Vec::new();
        for player in &old.participants {
            if player.puuid.trim().is_empty() || !verified.insert(&player.puuid) {
                if player.team_id > 0 {
                    missing_teams.push(player.team_id);
                }
                continue;
            }
            let Some(slot) = remaining.iter().position(|new| {
                new.puuid == player.puuid && (player.team_id == 0 || new.team_id == player.team_id)
            }) else {
                return Ok(false);
            };
            remaining.swap_remove(slot);
        }
        for team in missing_teams {
            let Some(slot) = remaining.iter().position(|p| p.team_id == team) else {
                return Ok(false);
            };
            remaining.swap_remove(slot);
        }
        Ok(!verified.is_empty())
    }
}

impl MatchStorage {
    pub fn upsert_match(
        &self,
        game: &NormalizedMatch,
        fetched_at_ms: i64,
    ) -> Result<UpsertOutcome, String> {
        Ok(self.upsert_matches_batch_outcomes(std::slice::from_ref(game), fetched_at_ms)?[0])
    }

    pub fn upsert_matches_batch(
        &self,
        games: &[NormalizedMatch],
        fetched_at_ms: i64,
    ) -> Result<usize, String> {
        let (written, _) = self.upsert_matches_batch_counts(games, fetched_at_ms)?;
        Ok(written)
    }

    /// Returns (written_total, inserted_or_upgraded).
    pub fn upsert_matches_batch_counts(
        &self,
        games: &[NormalizedMatch],
        fetched_at_ms: i64,
    ) -> Result<(usize, usize), String> {
        let mut written = 0;
        let mut inserted_or_upgraded = 0;
        for outcome in self.upsert_matches_batch_outcomes(games, fetched_at_ms)? {
            match outcome {
                UpsertOutcome::SkippedDowngrade
                | UpsertOutcome::SkippedIncomplete
                | UpsertOutcome::SkippedAmbiguous => continue,
                UpsertOutcome::Inserted | UpsertOutcome::Upgraded => inserted_or_upgraded += 1,
                UpsertOutcome::Updated => {}
            }
            written += 1;
        }
        Ok((written, inserted_or_upgraded))
    }

    /// Return one outcome per input in order, only after the whole transaction commits.
    pub(crate) fn upsert_matches_batch_outcomes(
        &self,
        games: &[NormalizedMatch],
        fetched_at_ms: i64,
    ) -> Result<Vec<UpsertOutcome>, String> {
        if games.is_empty() {
            return Ok(Vec::new());
        }
        let jsons = games
            .iter()
            .map(serde_json::to_string)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        let mut conn = self.conn.lock().map_err(|e| e.to_string())?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let mut outcomes = Vec::with_capacity(games.len());
        let mut affected = HashSet::new();
        for (game, json) in games.iter().zip(jsons) {
            outcomes.push(
                write_match(&tx, game, &json, fetched_at_ms, &mut affected)
                    .map_err(|e| e.to_string())?,
            );
        }
        tx.commit().map_err(|e| e.to_string())?;
        drop(conn);
        if !affected.is_empty() {
            if let Some(callback) = self.lobby_invalidator.get() {
                callback(affected.into_iter().collect());
            }
        }
        Ok(outcomes)
    }
}

fn write_match(
    tx: &Transaction<'_>,
    game: &NormalizedMatch,
    json: &str,
    fetched_at_ms: i64,
    affected: &mut HashSet<String>,
) -> rusqlite::Result<UpsertOutcome> {
    if !game.has_consistent_id() {
        return Ok(UpsertOutcome::SkippedAmbiguous);
    }
    if !game.has_valid_roster() {
        return Ok(UpsertOutcome::SkippedIncomplete);
    }
    let mut key = game.match_key();
    let unknown = match_key("", game.game_id, game.game_creation_ms);
    // Exact platform keys permit roster corrections. Even an exact fallback key
    // needs a positive timestamp and a shared player before replacing anything.
    let mut existing = None;
    {
        let mut candidates = tx.prepare_cached(
            "SELECT match_key, data_source,
                    CASE WHEN match_key = ?1 AND ?1 <> ?4 THEN 1
                         ELSE game_id = ?2 AND game_creation_ms = ?3 AND ?3 > 0 AND EXISTS (
                             SELECT 1 FROM json_each(?5, '$.participants') AS p
                             JOIN match_participants AS mp ON mp.match_key = m.match_key
                                 AND mp.puuid = json_extract(p.value, '$.puuid')
                         ) END,
                    game_id, queue_id, game_creation_ms, game_duration_sec,
                    match_json = CASE WHEN ?1 = ?4 AND match_key <> ?4
                        THEN json_set(?5, '$.platformMatchId', match_key) ELSE ?5 END,
                    EXISTS(SELECT 1 FROM pending_match_rosters WHERE match_key=m.match_key)
             FROM matches AS m
             WHERE match_key = ?1 OR (
                 game_id = ?2 AND game_creation_ms = ?3 AND (?1 = ?4 OR match_key = ?4)
             )
             ORDER BY match_key = ?1 DESC",
        )?;
        let mut rows = candidates.query(params![
            key,
            game.game_id,
            game.game_creation_ms,
            unknown,
            json
        ])?;
        while let Some(row) = rows.next()? {
            let candidate: String = row.get(0)?;
            if !row.get::<_, bool>(2)? {
                if candidate == key {
                    return Ok(UpsertOutcome::SkippedAmbiguous);
                }
                continue;
            }
            // A platformless refresh could match more than one known region.
            if existing.is_some() {
                return Ok(UpsertOutcome::SkippedAmbiguous);
            }
            if row.get::<_, i64>(3)? != game.game_id {
                return Ok(UpsertOutcome::SkippedAmbiguous);
            }
            let old_queue: i64 = row.get(4)?;
            let old_creation: i64 = row.get(5)?;
            if (old_queue > 0 && game.queue_id <= 0)
                || (old_creation > 0 && game.game_creation_ms <= 0)
                || (super::GAME_CREATION_MS.contains(&old_creation)
                    && !super::GAME_CREATION_MS.contains(&game.game_creation_ms))
                || (row.get::<_, i64>(6)? > 0 && game.game_duration_sec == 0)
            {
                return Ok(UpsertOutcome::SkippedIncomplete);
            }
            existing = Some((
                candidate,
                row.get::<_, String>(1)?,
                old_queue,
                row.get::<_, bool>(7)?,
                row.get::<_, bool>(8)?,
            ));
            if key != unknown {
                break;
            }
        }
    }
    let source = match game.data_source {
        DataSourceKind::SgpFull => "sgp",
        DataSourceKind::LcuDetailFallback => "lcu",
    };
    let mut keep_platform = false;
    let mut notify = matches!(game.queue_id, 2400 | 3270);
    let outcome = if let Some((old_key, old_source, old_queue, same_json, pending)) = existing {
        if old_source == "sgp" && source == "lcu" {
            return Ok(UpsertOutcome::SkippedDowngrade);
        }
        let mut old_players = Vec::new();
        let mut old_teams = HashSet::new();
        {
            let mut roster = tx.prepare_cached(
                "SELECT puuid, team_id FROM match_participants WHERE match_key=?1",
            )?;
            let mut rows = roster.query([&old_key])?;
            while let Some(row) = rows.next()? {
                old_players.push(row.get::<_, String>(0)?);
                let team: i64 = row.get(1)?;
                if team != 0 {
                    old_teams.insert(team);
                }
            }
        }
        let incoming_teams: HashSet<_> = game.participants.iter().map(|p| p.team_id).collect();
        if pending {
            if !game.repairs_mixed_index(tx, &old_key, &old_players)? {
                return Ok(UpsertOutcome::SkippedIncomplete);
            }
        } else if game.participants.len() < old_players.len()
            || incoming_teams.len() < old_teams.len()
        {
            return Ok(UpsertOutcome::SkippedIncomplete);
        }
        // A single indexed identity may itself need correction. With a roster,
        // an entirely disjoint replacement contradicts the existing evidence.
        if old_players.len() > 1
            && !game
                .participants
                .iter()
                .any(|p| old_players.contains(&p.puuid))
        {
            return Ok(UpsertOutcome::SkippedAmbiguous);
        }
        notify = (notify || matches!(old_queue, 2400 | 3270))
            && (!same_json
                || old_source != source
                || old_queue != game.queue_id
                || old_players.len() != game.participants.len()
                || game
                    .participants
                    .iter()
                    .any(|p| !old_players.contains(&p.puuid)));
        if notify {
            affected.extend(old_players.into_iter().filter(|id| !id.trim().is_empty()));
        }
        if old_key != key && key == unknown {
            keep_platform = true;
            key = old_key.clone();
        }
        // ON DELETE CASCADE removes the entire old roster, even on same-source refreshes.
        tx.prepare_cached("DELETE FROM matches WHERE match_key = ?1")?
            .execute([old_key])?;
        if old_source == "lcu" && source == "sgp" {
            UpsertOutcome::Upgraded
        } else {
            UpsertOutcome::Updated
        }
    } else {
        UpsertOutcome::Inserted
    };
    tx.prepare_cached(
        "INSERT INTO matches (match_key, game_id, queue_id, game_creation_ms, game_duration_sec,
                              game_mode, data_source, match_json, fetched_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7,
                 CASE WHEN ?10 THEN json_set(?8, '$.platformMatchId', ?1) ELSE ?8 END, ?9)",
    )?
    .execute(params![
        key,
        game.game_id,
        game.queue_id,
        game.game_creation_ms,
        game.game_duration_sec,
        game.game_mode,
        source,
        json,
        fetched_at_ms,
        keep_platform
    ])?;

    let mut insert = tx.prepare_cached(
        "INSERT INTO match_participants (
            match_key, puuid, queue_id, game_creation_ms, game_duration_sec,
            champion_id, team_id, win, kills, deaths, assists, spell1_id, spell2_id
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
    )?;
    for p in &game.participants {
        if notify {
            affected.insert(p.puuid.clone());
        }
        insert.execute(params![
            key,
            p.puuid,
            game.queue_id,
            game.game_creation_ms,
            game.game_duration_sec,
            p.champion_id,
            p.team_id,
            p.win,
            p.kills,
            p.deaths,
            p.assists,
            p.spell1_id,
            p.spell2_id,
        ])?;
    }
    Ok(outcome)
}
