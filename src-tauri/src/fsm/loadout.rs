//! A choice can award more than one augment. Only known results enter the
//! recommendation engine. This state is local to one game and never persisted.
use crate::lcu::live::{LiveClientSnapshot, PendingGrant};
use crate::lcu::GameflowPhase;
use crate::sources::hex101::HexDataSnapshot;
use serde::Deserialize;
use std::time::Instant;

const MAX_HELD: usize = 6;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManualGrant {
    source_id: u32,
    id: u32,
}

#[derive(Default)]
pub(super) struct Loadout {
    pub(super) ids: Vec<u32>,
    pending: Vec<PendingGrant>,
    pub(super) revision: u64,
    last_correction: Option<Instant>,
}

// A missed end-of-game event can leave two consecutive InProgress samples
// for different matches. Missing IDs are common during LCU reconnection.
pub(super) fn switched_game(
    current: &mut Option<i64>,
    phase: &GameflowPhase,
    game_id: Option<i64>,
) -> bool {
    if *phase != GameflowPhase::InProgress {
        *current = None;
        return false;
    }
    let Some(id) = game_id.filter(|id| *id > 0) else {
        return false;
    };
    current.replace(id).is_some_and(|previous| previous != id)
}

pub(super) fn can_correct(
    phase: &GameflowPhase,
    queue_id: Option<i64>,
    lc: &LiveClientSnapshot,
) -> bool {
    *phase == GameflowPhase::InProgress
        && lc.connected
        && (matches!(queue_id, Some(2400 | 3270)) || lc.game_mode.eq_ignore_ascii_case("KIWI"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Held,
    Source(Option<u8>),
    Invalid,
}

fn classify(id: u32, data: &HexDataSnapshot) -> Kind {
    match id {
        0 | 3176 => return Kind::Invalid,
        1237 | 1238 => return Kind::Source(Some(1)),
        1243 => return Kind::Source(Some(2)),
        _ => {}
    }
    let Some(item) = data.catalog.get(&id) else {
        return Kind::Invalid;
    };
    let mut has_name = false;
    for value in [&item.name, &item.name_en] {
        let label = value.trim().to_ascii_lowercase();
        if label.contains("blankname") || label.contains("placeholder") {
            return Kind::Invalid;
        }
        has_name |= !label.is_empty();
        let key = label.strip_prefix("aram_").unwrap_or(&label);
        let source = key
            .strip_prefix("transmute")
            .or_else(|| key.strip_prefix("质变"));
        if let Some(kind) = source {
            return Kind::Source(match kind.trim_start_matches([' ', ':', '：', '_']) {
                "混沌" | "chaos" => Some(2),
                "棱彩阶" | "黄金阶" | "prismatic" | "gold" => Some(1),
                _ => None,
            });
        }
    }
    if has_name {
        Kind::Held
    } else {
        Kind::Invalid
    }
}

impl Loadout {
    pub(super) fn clear(&mut self) {
        self.ids.clear();
        self.pending.clear();
        self.revision += 1;
        self.last_correction = None;
    }

    pub(super) fn write_status(&self, lc: &mut LiveClientSnapshot) {
        lc.augment_revision = self.revision;
        lc.pending_grants.clone_from(&self.pending);
        lc.pending_transmutes = self.pending.iter().map(|g| g.source_id).collect();
        lc.pending_augment_count = self
            .pending
            .iter()
            .try_fold(0u8, |sum, g| sum.checked_add(g.remaining?));
    }

    pub(super) fn record(&mut self, id: u32, clicked_at: Instant, data: &HexDataSnapshot) -> bool {
        // The watcher can finish several scans after the click. Only accept
        // clicks that happened after the last manual commit for this game.
        if self
            .last_correction
            .is_some_and(|saved| clicked_at <= saved)
            || self.ids.len() >= MAX_HELD
            || self.ids.contains(&id)
            || self.pending.iter().any(|g| g.source_id == id)
        {
            return false;
        }
        match classify(id, data) {
            Kind::Invalid => return false,
            Kind::Held => self.ids.push(id),
            Kind::Source(remaining) => self.pending.push(PendingGrant {
                source_id: id,
                remaining,
            }),
        }
        self.revision += 1;
        true
    }

    pub(super) fn correct(
        &mut self,
        revision: u64,
        ids: Vec<u32>,
        grants: &[ManualGrant],
        ignored_sources: &[u32],
        data: &HexDataSnapshot,
    ) -> Result<(), String> {
        if revision != self.revision {
            return Err("本局强化已更新，请重新核对".into());
        }
        if ids.len() > MAX_HELD || grants.len() > ids.len() {
            return Err("最多记录 6 个强化".into());
        }
        for (i, id) in ids.iter().enumerate() {
            // A temporary catalog outage must not discard already accepted IDs.
            if *id == 0
                || ids[..i].contains(id)
                || (!self.ids.contains(id) && classify(*id, data) != Kind::Held)
            {
                return Err("请检查重复或无效的强化，并只填写质变实际给予的结果".into());
            }
        }
        // Validate on a copy. Map rewards and unchanged IDs cannot satisfy a
        // transmute, and the same new ID cannot pay down two sources.
        let mut pending = self.pending.clone();
        for (i, grant) in grants.iter().enumerate() {
            if self.ids.contains(&grant.id)
                || !ids.contains(&grant.id)
                || grants[..i].iter().any(|other| other.id == grant.id)
            {
                return Err("请核对本次新增强化的来源".into());
            }
            let source = pending
                .iter_mut()
                .find(|g| g.source_id == grant.source_id)
                .ok_or("待补的质变已更新，请重新核对")?;
            if let Some(left) = &mut source.remaining {
                *left = left.checked_sub(1).ok_or("补录数量超出该质变的奖励数量")?;
            }
        }
        for id in ignored_sources {
            let pos = pending
                .iter()
                .position(|g| g.source_id == *id)
                .ok_or("找不到待确认的质变")?;
            pending.remove(pos);
        }
        pending.retain(|g| g.remaining != Some(0));
        if self.ids != ids || self.pending != pending {
            self.ids = ids;
            self.pending = pending;
            self.revision += 1;
            self.last_correction = Some(Instant::now());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::hex101::AugmentCatalogItem;
    use std::time::Duration;

    #[test]
    fn live_game_change_ignores_missing_session_metadata_but_detects_a_new_game() {
        let mut current = None;
        for id in [None, Some(0), Some(18), None, Some(18), Some(0)] {
            assert!(!switched_game(&mut current, &GameflowPhase::InProgress, id));
        }
        assert!(switched_game(
            &mut current,
            &GameflowPhase::InProgress,
            Some(19)
        ));
        assert!(!switched_game(
            &mut current,
            &GameflowPhase::InProgress,
            Some(19)
        ));
        assert!(!switched_game(
            &mut current,
            &GameflowPhase::Lobby,
            Some(19)
        ));
        assert!(!switched_game(
            &mut current,
            &GameflowPhase::InProgress,
            Some(20)
        ));
    }

    fn catalog() -> HexDataSnapshot {
        let mut data = HexDataSnapshot::default();
        for id in [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 3176] {
            let (name, en) = match id {
                7 => ("质变：棱彩阶", ""),
                8 => ("质变：混沌", ""),
                9 => ("", "ARAM_TransmuteChaos"),
                10 => ("", "GoH_PentakillAug_Generic_BlankName"),
                11 => ("质变：未知奖励", ""),
                _ => ("普通强化", ""),
            };
            data.catalog.insert(
                id,
                AugmentCatalogItem {
                    id,
                    name: name.into(),
                    name_en: en.into(),
                    level: String::new(),
                    level_zh: String::new(),
                    tooltip: String::new(),
                    icon_url: String::new(),
                    small_icon_url: String::new(),
                },
            );
        }
        data
    }

    fn grant(source_id: u32, id: u32) -> ManualGrant {
        ManualGrant { source_id, id }
    }

    #[test]
    fn partial_catalog_edit_preserves_confirmed_ids_and_agrees_with_main_status() {
        use serde_json::{from_value, json, to_value};
        let mut data = catalog();
        let mut p = Loadout::default();
        for id in [1, 2, 1243] {
            assert!(p.record(id, Instant::now(), &data));
        }
        data.catalog.get_mut(&1).unwrap().name.clear();
        data.catalog.remove(&2);
        let grants: Vec<ManualGrant> = from_value(json!([{"sourceId": 1243, "id": 3}])).unwrap();
        p.correct(p.revision, vec![1, 2, 3], &grants, &[], &data)
            .unwrap();
        let mut lc = LiveClientSnapshot {
            live_sequence: 82,
            can_correct_augments: true,
            picked_augments: p.ids.clone(),
            ..Default::default()
        };
        p.write_status(&mut lc);
        let editor = to_value(&lc).unwrap();
        let main = to_value(lc.augment_status()).unwrap();
        assert_eq!(editor["pickedAugments"], json!([1, 2, 3]));
        assert_eq!(editor["augmentRevision"], 4);
        assert_eq!(
            editor["pendingGrants"],
            json!([{"sourceId":1243, "remaining":1}])
        );
        assert_eq!(main["hasPending"], true);
        assert_eq!(main["pendingAugmentCount"], 1);
        for key in ["liveSequence", "canCorrectAugments", "pendingAugmentCount"] {
            assert_eq!(main[key], editor[key]);
        }
    }

    #[test]
    fn partial_grants_resume_without_using_map_rewards_or_counting_the_source() {
        let data = catalog();
        let mut p = Loadout::default();
        for id in [1, 2, 3, 8] {
            assert!(p.record(id, Instant::now(), &data));
        }
        assert!(!p.record(8, Instant::now(), &data));
        let mut lc = LiveClientSnapshot::default();
        let revision = p.revision;
        p.correct(revision, vec![1, 2, 3], &[], &[], &data).unwrap();
        assert_eq!(revision, p.revision);
        p.write_status(&mut lc);
        assert_eq!(lc.pending_augment_count, Some(2));
        p.correct(revision, vec![1, 2, 3, 4], &[grant(8, 4)], &[], &data)
            .unwrap();
        p.correct(p.revision, vec![1, 2, 3, 4, 5], &[], &[], &data)
            .unwrap();
        p.write_status(&mut lc);
        assert_eq!(lc.pending_transmutes, [8]);
        assert_eq!(lc.pending_augment_count, Some(1));
        p.correct(
            p.revision,
            vec![1, 2, 3, 4, 5, 6],
            &[grant(8, 6)],
            &[],
            &data,
        )
        .unwrap();
        assert!(p.pending.is_empty());
        assert!(!p.record(11, Instant::now(), &data));
        assert_eq!(p.ids, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn simultaneous_sources_and_unknown_count_require_explicit_resolution() {
        let data = catalog();
        let mut p = Loadout::default();
        for id in [1237, 9, 11] {
            assert!(p.record(id, Instant::now(), &data));
        }
        let mut lc = LiveClientSnapshot::default();
        p.write_status(&mut lc);
        assert!(p.ids.is_empty());
        assert_eq!(lc.pending_augment_count, None);
        assert_eq!(lc.pending_grants[1].remaining, Some(2));
        p.correct(
            p.revision,
            vec![1, 2],
            &[grant(1237, 1), grant(11, 2)],
            &[],
            &data,
        )
        .unwrap();
        p.write_status(&mut lc);
        assert_eq!(lc.pending_transmutes, [9, 11]);
        p.correct(p.revision, vec![1, 2], &[], &[11], &data)
            .unwrap();
        p.write_status(&mut lc);
        assert_eq!(lc.pending_augment_count, Some(2));
        p.correct(p.revision, vec![1, 2, 3], &[grant(9, 3)], &[9], &data)
            .unwrap();
        assert!(p.pending.is_empty());
    }

    #[test]
    fn manual_commit_supersedes_only_earlier_clicks_even_if_the_watcher_is_delayed() {
        let data = catalog();
        let mut p = Loadout::default();
        let click = Instant::now();
        p.correct(0, vec![1, 2], &[], &[], &data).unwrap();
        for old in [8, 3] {
            assert!(!p.record(old, click, &data));
        }
        assert!(p.pending.is_empty());
        assert!(p.record(3, Instant::now() + Duration::from_millis(1), &data));
        assert_eq!(p.ids, [1, 2, 3]);
        assert!(p.correct(1, vec![1, 2], &[], &[], &data).is_err());
        let old = p.revision;
        p.clear();
        assert!(p.correct(old, vec![4], &[], &[], &data).is_err());
        assert!(p.ids.is_empty() && p.pending.is_empty());
    }

    #[test]
    fn invalid_corrections_are_atomic() {
        let data = catalog();
        let mut p = Loadout::default();
        for id in [0, 3176, 10] {
            assert!(!p.record(id, Instant::now(), &data));
        }
        for id in [1, 7, 8] {
            assert!(p.record(id, Instant::now(), &data));
        }
        let rev = p.revision;
        for ids in [
            vec![0],
            vec![88],
            vec![7],
            vec![9],
            vec![10],
            vec![3176],
            vec![2, 2],
            vec![1, 2, 3, 4, 5, 6, 12],
        ] {
            assert!(p.correct(rev, ids, &[], &[], &data).is_err());
        }
        for grants in [
            vec![grant(8, 1)],
            vec![grant(8, 4)],
            vec![grant(8, 3), grant(7, 3)],
            vec![grant(7, 2), grant(7, 3)],
            vec![grant(99, 3)],
        ] {
            assert!(p.correct(rev, vec![1, 2, 3], &grants, &[], &data).is_err());
        }
        assert!(p.correct(rev, vec![], &[], &[11], &data).is_err());
        assert_eq!(p.revision, rev);
        assert_eq!(p.ids, [1]);
        assert_eq!(p.pending.len(), 2);
    }

    #[test]
    fn correction_gate_uses_live_mode_when_queue_is_missing() {
        let mut lc = LiveClientSnapshot {
            connected: true,
            game_mode: "KIWI".into(),
            ..Default::default()
        };
        for q in [None, Some(0), Some(2400), Some(3270)] {
            assert!(can_correct(&GameflowPhase::InProgress, q, &lc));
        }
        lc.game_mode = "CLASSIC".into();
        assert!(!can_correct(&GameflowPhase::InProgress, None, &lc));
        assert!(!can_correct(&GameflowPhase::InProgress, Some(420), &lc));
        assert!(!can_correct(&GameflowPhase::ChampSelect, Some(2400), &lc));
        lc.connected = false;
        assert!(!can_correct(&GameflowPhase::InProgress, Some(2400), &lc));
    }
}
