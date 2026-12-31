use super::*;
use super::preprocess::{
    compute_strip_sample_hash, crop_bgra_subimage, extract_adaptive_title_crop,
    extract_adaptive_title_crop_ex, looks_like_augment_title_crop,
};
use super::scoring::resolve_effective_stage_metric;
use crate::overlay::ScreenRect;
use crate::sources::aramkit::{AugmentBigDataStages, BigDataStageSnapshot, StageAugmentMetric};
use crate::sources::ddragon::DDragonCatalog;
use crate::sources::hex101::{AugmentCatalogItem, HexDataSnapshot, HexHeroAugmentPick, HexHeroBuildDetail};
use std::collections::HashMap;
use std::time::Instant;
    use std::time::Duration;

    fn sample_catalog() -> HashMap<u32, AugmentCatalogItem> {
        let mut m = HashMap::new();
        m.insert(
            1004,
            AugmentCatalogItem {
                id: 1004,
                name: "珠光护手".into(),
                name_en: "Jeweled Gauntlet".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "你的技能可以暴击，额外获得暴击几率".into(),
                icon_url: "https://img/1004.png".into(),
                small_icon_url: "https://img/1004.png".into(),
            },
        );
        m.insert(
            1022,
            AugmentCatalogItem {
                id: 1022,
                name: "歌利亚巨人".into(),
                name_en: "Goliath".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "变大并获得大量额外生命值".into(),
                icon_url: "https://img/1022.png".into(),
                small_icon_url: "https://img/1022.png".into(),
            },
        );
        m.insert(
            2001,
            AugmentCatalogItem {
                id: 2001,
                name: "逃跑计划".into(),
                name_en: "EscapePlan".into(),
                level: "kSilver".into(),
                level_zh: "白银".into(),
                tooltip: "在降至35%生命值时获得护盾和移速".into(),
                icon_url: "https://img/2001.png".into(),
                small_icon_url: "https://img/2001.png".into(),
            },
        );
        m.insert(
            2002,
            AugmentCatalogItem {
                id: 2002,
                name: "注魔".into(),
                name_en: "Infuse".into(),
                level: "kGold".into(),
                level_zh: "黄金".into(),
                tooltip: "攻击附带魔法伤害".into(),
                icon_url: "https://img/2002.png".into(),
                small_icon_url: "https://img/2002.png".into(),
            },
        );
        m.insert(
            2003,
            AugmentCatalogItem {
                id: 2003,
                name: "会心防御".into(),
                name_en: "CriticalDefense".into(),
                level: "kGold".into(),
                level_zh: "黄金".into(),
                tooltip: "受到伤害可以暴击减伤".into(),
                icon_url: "https://img/2003.png".into(),
                small_icon_url: "https://img/2003.png".into(),
            },
        );
        m.insert(
            2004,
            AugmentCatalogItem {
                id: 2004,
                name: "邦！".into(),
                name_en: "Bang".into(),
                level: "kSilver".into(),
                level_zh: "白银".into(),
                tooltip: "爆炸效果".into(),
                icon_url: "https://img/2004.png".into(),
                small_icon_url: "https://img/2004.png".into(),
            },
        );
        m
    }

    #[test]
    fn crop_rects_scale_consistently_across_1080p_1440p_and_ultrawide() {
        let r1080 = augment_crop_rects(ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        });
        assert!((r1080[0].x - 458).abs() <= 1);
        assert!((r1080[1].x - 826).abs() <= 1);
        assert!((r1080[2].x - 1195).abs() <= 1);
        // Bottom of title crop must stay strictly above the tag-pill row (464px on 1080p)
        assert!(r1080[0].y + r1080[0].height <= 462);

        let r_uw = augment_crop_rects(ScreenRect {
            x: 0,
            y: 0,
            width: 3440,
            height: 1440,
        });
        // Centered 16:9 safe box on 3440x1440 has x_offset = (3440 - 2560)/2 = 440
        assert!((r_uw[0].x - (440 + 611)).abs() <= 4);

        // 16:10 laptop (2560x1600): vertically centered 2560x1440 safe box (y_offset = 80)
        let r_16_10 = augment_crop_rects(ScreenRect {
            x: 0,
            y: 0,
            width: 2560,
            height: 1600,
        });
        assert!((r_16_10[1].y - (80 + 557)).abs() <= 2);
        assert!((r_16_10[1].y + r_16_10[1].height - (80 + 616)).abs() <= 2);
        // Centered middle card stays centered at x = 1280
        let mid_center = r_16_10[1].x + r_16_10[1].width / 2;
        assert!((mid_center - 1280).abs() <= 2);

        // 720p, 1366x768, 4K, 3:2, 4:3, 32:9: all crops stay strictly in-bounds with valid dimensions
        for (w, h) in [
            (1280, 720),
            (1366, 768),
            (2560, 1440),
            (3840, 2160),
            (1920, 1200),
            (2160, 1440),
            (1600, 1200),
            (5120, 1440),
        ] {
            let win = ScreenRect { x: 0, y: 0, width: w, height: h };
            for r in augment_crop_rects(win) {
                assert!(r.x >= 0 && r.y >= 0 && r.x + r.width <= w && r.y + r.height <= h, "3-card out of bounds for {w}x{h}: {r:?}");
            }
            for r in augment_crop_rects_4(win) {
                assert!(r.x >= 0 && r.y >= 0 && r.x + r.width <= w && r.y + r.height <= h, "4-card out of bounds for {w}x{h}: {r:?}");
            }
        }
    }

    #[test]
    fn fuzzy_matcher_handles_noisy_ocr_and_rejects_garbage() {
        let cat = sample_catalog();
        let (hit1, conf1) = match_augment_from_text("珠 光 护 手 ", &cat).expect("exact after norm");
        assert_eq!(hit1.id, 1004);
        assert!((conf1 - 1.0).abs() < 1e-6);

        let (hit2, conf2) = match_augment_from_text("歌利亚巨入", &cat).expect("1-char OCR typo");
        assert_eq!(hit2.id, 1022);
        assert!(conf2 >= 0.70);

        // Live regression: leaked category tag pills ("速度复原力") on single line or second line
        let (hit_esc_flat, conf_esc_flat) =
            match_augment_from_text("逃跑 计划 速度复原力", &cat).expect("flat line + leaked pills");
        assert_eq!(hit_esc_flat.id, 2001);
        assert!(conf_esc_flat >= 0.95);

        let (hit_esc_ml, conf_esc_ml) =
            match_augment_from_text("逃跑 计划\n速度 复原力", &cat).expect("multi-line + leaked pills");
        assert_eq!(hit_esc_ml.id, 2001);
        assert!(conf_esc_ml >= 0.99);

        // 2-char augment name + 5-char leaked pills
        let (hit_short, conf_short) =
            match_augment_from_text("注魔 速度复原力", &cat).expect("2-char augment + pills");
        assert_eq!(hit_short.id, 2002);
        assert!(conf_short >= 0.95);

        // Real augment name ending in a tag word ("会心防御") must still match exact unstripped
        let (hit_def, conf_def) = match_augment_from_text("会心防御", &cat).expect("exact name ending with tag");
        assert_eq!(hit_def.id, 2003);
        assert!((conf_def - 1.0).abs() < 1e-6);

        // 1-char normalized augment ("邦！") matches exact only; random 1-char noise rejected
        let (hit_bang, _) = match_augment_from_text("邦！", &cat).expect("1-char exact augment");
        assert_eq!(hit_bang.id, 2004);
        assert!(match_augment_from_text("的", &cat).is_none());

        // Pure tag pills without title must NOT falsely match any augment
        assert!(match_augment_from_text("速度复原力", &cat).is_none());
        assert!(match_augment_from_text("xyz123随机噪点", &cat).is_none());
        assert!(match_augment_from_text("", &cat).is_none());
    }

    #[test]
    fn watch_tracker_updates_on_reroll_tolerates_one_miss_and_dismisses_on_two() {
        let mk_slot = |idx: usize, id: Option<u32>| OcrAugmentSlot {
            slot_index: idx,
            raw_text: String::new(),
            matched: id.is_some(),
            match_confidence: if id.is_some() { 1.0 } else { 0.0 },
            augment_id: id,
            name: None,
            level: None,
            level_zh: None,
            icon_url: None,
            tooltip: None,
            global_value_tier: None,
            global_win_rate: None,
            global_pick_rate: None,
            hero_rank: None,
            hero_grade: None,
            hero_pick_rate: None,
            verdict: "neutral".into(),
            verdict_label: String::new(),
            is_best_pick: false,
            stage_win_rate: None,
            stage_pick_rate: None,
            stage_tier: None,
            stage_sample_count: 0,
            stage_scope: None,
            synergy_reason: String::new(),
            special_build_hint: None,
            equivalent_gold: 0,
            base_gold_value: 0,
            bonus_gold_value: 0,
            bonus_gold_note: None,
            combo_partner_name: None,
            combo_win_rate: None,
            combo_sample_count: 0,
            personal_games: 0,
            personal_win_rate: None,
        };

        let mut tracker = AugmentWatchTracker::default();
        let initial = vec![mk_slot(0, Some(1004)), mk_slot(1, Some(1022)), mk_slot(2, None)];
        assert_eq!(tracker.step(&initial), AugmentWatchAction::EmitAndKeepWatching);
        // Same cards still visible -> silent watch (no timeout!)
        assert_eq!(tracker.step(&initial), AugmentWatchAction::KeepWatchingSilent);

        // User clicks reroll on slot 1 -> new augment ID -> emit update immediately
        let rerolled = vec![mk_slot(0, Some(1004)), mk_slot(1, Some(1088)), mk_slot(2, None)];
        assert_eq!(tracker.step(&rerolled), AugmentWatchAction::EmitAndKeepWatching);

        // Single-slot transient miss (e.g. cursor hover dims 1 of 3 cards) -> keep silent & preserve last_ids!
        let three = vec![mk_slot(0, Some(1004)), mk_slot(1, Some(1088)), mk_slot(2, Some(1022))];
        let mut rolling = AugmentWatchTracker::default();
        rolling.step(&three);
        rolling.reroll(2);
        assert_eq!(rolling.confirmed_ids(), &[Some(1004), Some(1088), None]);
        assert!(!rolling.can_skip_titles());
        let mut flipping = three.clone();
        assert!(rolling.mask_pending_rerolls(&mut flipping));
        assert!(!flipping[2].matched);
        assert_eq!(flipping[2].slot_index, 2);
        rolling.step(&flipping);
        assert_eq!(rolling.confirmed_ids()[2], None);
        let mut replacement = three.clone();
        replacement[2] = mk_slot(2, Some(2003));
        assert!(!rolling.mask_pending_rerolls(&mut replacement));
        assert_eq!(rolling.step(&replacement), AugmentWatchAction::EmitAndKeepWatching);
        assert_eq!(rolling.confirmed_ids()[2], Some(2003));
        assert_eq!(tracker.step(&three), AugmentWatchAction::EmitAndKeepWatching);
        let hover_drop = vec![mk_slot(0, Some(1004)), mk_slot(1, Some(1088)), mk_slot(2, None)];
        assert_eq!(tracker.step(&hover_drop), AugmentWatchAction::KeepWatchingSilent);
        assert_eq!(tracker.last_ids[2], Some(1022));
        // A one-frame visual hold is never a safe click target or a cache hit.
        assert!(!tracker.can_skip_titles());
        assert_eq!(tracker.confirmed_ids()[2], None);
        let click = resolve_watcher_dismiss(&WatcherDismissContext {
            dismissed_by_tracker: true,
            confirmed_click: true,
            clicked_slot: Some(2),
            recent_hovered_slot: None,
            clean_zero_match_streak: 2,
            riot_foreground: true,
            last_ids: tracker.confirmed_ids(),
        });
        assert_eq!(click.picked_augment_id, None);
        // A score update may have published this partial frame. Reconfirming
        // the original card must restore it before static reuse is allowed.
        assert_eq!(tracker.step(&three), AugmentWatchAction::EmitAndKeepWatching);
        assert!(tracker.can_skip_titles());
        assert_eq!(tracker.step(&hover_drop), AugmentWatchAction::KeepWatchingSilent);
        assert_eq!(tracker.step(&hover_drop), AugmentWatchAction::EmitAndKeepWatching);
        assert_eq!(tracker.last_ids[2], None);
        assert_eq!(tracker.step(&three), AugmentWatchAction::EmitAndKeepWatching);
        assert!(tracker.can_skip_titles());
        assert_eq!(tracker.confirmed_ids()[2], Some(1022));

        // A tab overlay may leave two or more plausible titles visible.
        assert_eq!(tracker.step_with_context(&initial, true, false), AugmentWatchAction::KeepWatchingSilent);
        assert_eq!(tracker.confirmed_ids(), &[Some(1004), Some(1088), Some(1022)]);
        // Tab held while all 3 cards occluded -> pause miss counting completely!
        let gone = vec![mk_slot(0, None), mk_slot(1, None), mk_slot(2, None)];
        let mut quick = AugmentWatchTracker::default();
        quick.step(&three);
        quick.reroll(2);
        quick.observe_frame(&gone, true, true);
        assert_eq!(quick.observe_frame(&gone, true, true), AugmentWatchAction::DismissOverlay);
        let decision = resolve_watcher_dismiss(&WatcherDismissContext {
            dismissed_by_tracker: true, confirmed_click: true, clicked_slot: Some(2),
            recent_hovered_slot: None, clean_zero_match_streak: quick.clean_zero_match_streak,
            riot_foreground: true, last_ids: quick.confirmed_ids(),
        });
        assert!(decision.advance_round);
        assert_eq!(decision.picked_augment_id, None);

        let mut interrupted = AugmentWatchTracker::default();
        interrupted.step(&three);
        interrupted.observe_frame(&gone, false, true);
        interrupted.observe_frame(&gone, false, true);
        interrupted.scan_failed();
        for _ in 0..4 {
            assert_eq!(interrupted.observe_frame(&gone, false, true), AugmentWatchAction::KeepWatchingSilent);
        }
        assert_eq!(interrupted.observe_frame(&gone, false, true), AugmentWatchAction::DismissOverlay);
        assert_eq!(interrupted.clean_zero_match_streak, 5);
        let mut noisy = AugmentWatchTracker::default();
        noisy.step(&three);
        for _ in 0..2 {
            for _ in 0..4 {
                assert_eq!(noisy.observe_frame(&gone, false, true), AugmentWatchAction::KeepWatchingSilent);
            }
            noisy.scan_failed();
        }
        noisy.observe_frame(&gone, false, true);
        assert_eq!(noisy.observe_frame(&gone, false, true), AugmentWatchAction::DismissOverlay);
        assert!(noisy.lost_tracking());
        assert!(noisy.clean_zero_match_streak < 5);
        noisy.pause_for_scoreboard(false);
        assert!(!noisy.lost_tracking());
        noisy.step(&three);
        noisy.pause_for_scoreboard(false);
        noisy.observe_frame(&gone, true, true);
        assert_eq!(noisy.confirmed_ids()[2], None);
        noisy.step(&three);
        noisy.pause_for_scoreboard(true);
        assert_eq!(noisy.confirmed_ids()[2], Some(1022));
        for _ in 0..20 {
            assert_eq!(tracker.step_with_context(&gone, true, false), AugmentWatchAction::KeepWatchingSilent);
        }
        assert_eq!(tracker.consecutive_misses, 0);

        // Single-slot background noise after modal closed MUST NOT lock overlay forever (dismisses at 7th frame)!
        let one_left = vec![mk_slot(0, Some(1004)), mk_slot(1, None), mk_slot(2, None)];
        let mut weak = AugmentWatchTracker::default();
        weak.observe_frame(&three, false, true);
        weak.observe_frame(&one_left, false, true);
        for _ in 0..4 {
            assert_eq!(weak.observe_frame(&gone, false, true), AugmentWatchAction::KeepWatchingSilent);
        }
        assert_eq!(weak.observe_frame(&gone, false, true), AugmentWatchAction::DismissOverlay);
        let mut uncertain = AugmentWatchTracker::default();
        uncertain.step(&three);
        uncertain.step(&one_left);
        assert_eq!(uncertain.confirmed_ids(), &[Some(1004), None, None]);
        assert_eq!(uncertain.step_with_context(&gone, false, true), AugmentWatchAction::DismissOverlay);
        assert_eq!(uncertain.confirmed_ids()[2], None);
        let mut after_pick = AugmentWatchTracker::default();
        after_pick.step(&three);
        after_pick.step_with_context(&gone, false, true);
        assert_eq!(after_pick.confirmed_ids()[2], Some(1022));
        for _ in 0..6 {
            assert_eq!(tracker.step_with_context(&one_left, false, false), AugmentWatchAction::KeepWatchingSilent);
        }
        assert_eq!(tracker.step_with_context(&one_left, false, false), AugmentWatchAction::DismissOverlay);

        // Without card click and 0 matches: dismisses cleanly at 5th frame (~2.0s), never hanging for 8s!
        let mut no_click_tracker = AugmentWatchTracker::default();
        assert_eq!(no_click_tracker.step_with_context(&three, false, false), AugmentWatchAction::EmitAndKeepWatching);
        for _ in 0..4 {
            assert_eq!(no_click_tracker.step_with_context(&gone, false, false), AugmentWatchAction::KeepWatchingSilent);
        }
        assert_eq!(no_click_tracker.step_with_context(&gone, false, false), AugmentWatchAction::DismissOverlay);

        // With confirmed card click: fast 2-frame (~0.7s) crisp auto-dismiss even if 1 slot has noise!
        let mut click_tracker = AugmentWatchTracker::default();
        assert_eq!(click_tracker.step_with_context(&three, false, false), AugmentWatchAction::EmitAndKeepWatching);
        assert_eq!(click_tracker.step_with_context(&one_left, false, true), AugmentWatchAction::KeepWatchingSilent);
        assert_eq!(click_tracker.step_with_context(&one_left, false, true), AugmentWatchAction::DismissOverlay);
    }

    #[test]
    fn auto_detect_window_controller_is_silent_in_combat_and_unlimited_on_death() {
        let mut ctrl = AutoDetectWindowController::default();
        let t0 = Instant::now();

        // Non-KIWI modes (SR / normal ARAM) NEVER probe
        assert!(!ctrl.should_probe_now(t0, false, true, 15.0, false));

        // Opening t=0..2s spawn/shader burst -> silent
        assert!(!ctrl.should_probe_now(t0, true, true, 1.0, false));

        // KIWI opening window (15s) -> probes!
        assert!(ctrl.should_probe_now(t0, true, true, 15.0, false));

        // Round 1 picked -> enters 4s cooldown AND closes opening window
        ctrl.on_round_dismissed(t0 + Duration::from_secs(20), false);
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(21), true, true, 21.0, false));

        // Alive combat -> 0% background OCR (KIWI only picks after death!)
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(180), true, true, 180.0, false));
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(300), true, true, 300.0, false));

        // Player dies -> probes; revives during selection & dismisses -> MUST stay 0% in combat after cooldown!
        assert!(ctrl.should_probe_now(t0 + Duration::from_secs(340), true, true, 340.0, true));
        ctrl.on_round_dismissed(t0 + Duration::from_secs(348), false); // revived while picking
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(349), true, true, 349.0, false));
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(355), true, true, 355.0, false));

        ctrl.on_round_dismissed(t0 + Duration::from_secs(600), true); // round 3
        ctrl.on_round_dismissed(t0 + Duration::from_secs(850), true); // round 4

        // Round 5+ (extra 21 / KDA cards / quests): NO 4-round cap -> still probes on death!
        assert!(ctrl.should_probe_now(t0 + Duration::from_secs(900), true, true, 900.0, true));

        // Post-respawn window stays open for 45s (hesitating player after respawn) and closes after
        assert!(ctrl.should_probe_now(t0 + Duration::from_secs(905), true, true, 905.0, false));
        assert!(ctrl.should_probe_now(t0 + Duration::from_secs(940), true, true, 940.0, false));
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(955), true, true, 955.0, false));

        // Unconfirmed dismissal (no click) enters 3s cooldown then re-opens a recovery window
        ctrl.on_unconfirmed_dismiss(t0 + Duration::from_secs(960), false);
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(961), true, true, 961.0, false));
        assert!(ctrl.should_probe_now(t0 + Duration::from_secs(965), true, true, 965.0, false));
        assert!(!ctrl.should_probe_now(t0 + Duration::from_secs(980), true, true, 980.0, false));
    }

    #[test]
    fn adaptive_title_crop_handles_720p_short_title_and_ignores_top_shimmer() {
        // Simulate a 720p title crop (179x29) with top-edge shimmer (y=0..4) and real white title (y=11..21)
        let w = 179usize;
        let h = 29usize;
        let mut data = vec![20u8; w * h * 4];
        // Top-edge shimmer touching y=0..4
        for y in 0..5 {
            for x in 60..85 {
                let i = (y * w + x) * 4;
                data[i] = 225;
                data[i + 1] = 225;
                data[i + 2] = 225;
                data[i + 3] = 255;
            }
        }
        // Real 2-char centered title band at y=11..21
        for y in 11..22 {
            for x in 72..106 {
                let i = (y * w + x) * 4;
                data[i] = 240;
                data[i + 1] = 240;
                data[i + 2] = 240;
                data[i + 3] = 255;
            }
        }
        let img = BgraImage { width: w, height: h, data };
        let (cropped, found) = extract_adaptive_title_crop_ex(&img);
        assert!(found, "720p title band should be detected");
        // Cropped height should frame the interior title (~11px + padding), not include y=0 shimmer
        assert!(cropped.height >= 15 && cropped.height <= 24, "unexpected crop height {}", cropped.height);
    }

    #[test]
    fn strip_fingerprint_tolerates_shimmer_and_catches_reroll() {
        let mk_crop = |base_luma: u8, text_luma: u8| -> BgraImage {
            let w = 160usize;
            let h = 40usize;
            let mut data = vec![base_luma; w * h * 4];
            for y in 12..28 {
                for x in 32..128 {
                    let i = (y * w + x) * 4;
                    data[i] = text_luma;
                    data[i + 1] = text_luma;
                    data[i + 2] = text_luma;
                    data[i + 3] = 255;
                }
            }
            BgraImage { width: w, height: h, data }
        };

        let frame_a = vec![mk_crop(20, 220), mk_crop(24, 210), mk_crop(18, 230)];
        // Prismatic shimmer (+3 luma shift) must still match as static
        let frame_shimmer = vec![mk_crop(23, 223), mk_crop(26, 212), mk_crop(21, 227)];
        // Single card rerolled (card 1 title changes drastically) must miss static cache immediately
        let frame_reroll = vec![mk_crop(20, 220), mk_crop(110, 40), mk_crop(18, 230)];

        let fp_a = StripFingerprint::from_crops(&frame_a);
        let fp_shimmer = StripFingerprint::from_crops(&frame_shimmer);
        let fp_reroll = StripFingerprint::from_crops(&frame_reroll);

        assert!(fp_a.is_similar_to(&fp_shimmer));
        assert!(!fp_a.is_similar_to(&fp_reroll));

        // Realistic same-length 2-char Chinese reroll on a dark card (identical background,
        // only ~44px centered white glyph strokes change on card 1 while cards 0 & 2 are unchanged)
        let mk_2char = |pattern_b: bool| -> BgraImage {
            let w = 268usize;
            let h = 44usize;
            let mut data = vec![14u8; w * h * 4];
            for y in 14..32 {
                for x in 112..156 {
                    let draw = if !pattern_b {
                        (x % 7 == 0) || (y == 18) || (y == 27)
                    } else {
                        ((x + y) % 5 == 0) || (x == 124) || (x == 142)
                    };
                    if draw {
                        let i = (y * w + x) * 4;
                        data[i] = 235;
                        data[i + 1] = 235;
                        data[i + 2] = 235;
                        data[i + 3] = 255;
                    }
                }
            }
            BgraImage { width: w, height: h, data }
        };
        let same_len_a = vec![mk_2char(false), mk_2char(false), mk_2char(false)];
        let same_len_reroll = vec![mk_2char(false), mk_2char(true), mk_2char(false)];
        assert!(
            !StripFingerprint::from_crops(&same_len_a)
                .is_similar_to(&StripFingerprint::from_crops(&same_len_reroll)),
            "2-char single-card reroll on identical dark background must NOT falsely skip OCR"
        );
    }

    #[test]
    fn gold_value_includes_rarity_winrate_anvil_gold_and_stats_without_double_counting() {
        // Gold augment at 53% WR + encounter bonus "+500金币 额外属性锻造器 +20攻击力"
        let (total, base, bonus, note) = compute_augment_gold_value(
            "kGold",
            Some(0.53),
            "strong",
            "获得 500 金币 并获得 1 个属性锻造器",
            "+500金币 属性锻造器 +20攻击力",
        );
        // Base: 2800 + 3*170 + 350 = 3660 -> rounded 3650
        assert_eq!(base, 3650);
        // Bonus: 500 (deduped!) + 750 (deduped!) + 700 (20 AD * 35) = 1950
        assert_eq!(bonus, 1950);
        assert_eq!(total, 5600);
        let note_str = note.unwrap();
        assert!(note_str.contains("赠金+500G"));
        assert!(note_str.contains("属性锻造器+750G"));
        assert!(note_str.contains("属性+700G"));

        // Coin-icon separated OCR text ("获得 ◎ 200金币" or standalone "500金币" when coin icon splits "获得")
        let (_t2, b2, bonus2, note2) = compute_augment_gold_value(
            "kSilver",
            Some(0.505),
            "neutral",
            "",
            "在你用技能对敌人造成伤害时永久获得1法术强度\n获得 ◎ 200金币",
        );
        assert_eq!(bonus2, 200);
        assert_eq!(note2.as_deref(), Some("赠金+200G"));
        assert!(b2 >= 1200);

        let (_t3, _b3, bonus3, note3) = compute_augment_gold_value(
            "kGold",
            Some(0.522),
            "strong",
            "",
            "获得1500生命值，但你造成的伤害降低10%。\n500金币",
        );
        assert_eq!(bonus3, 500);
        assert_eq!(note3.as_deref(), Some("赠金+500G"));

        // Cost wording ("花费 500金币") must NOT be counted as bonus gold
        let (_t4, _b4, bonus4, note4) = compute_augment_gold_value(
            "kGold",
            Some(0.50),
            "neutral",
            "",
            "花费 500金币 刷新商店",
        );
        assert_eq!(bonus4, 0);
        assert!(note4.is_none());
    }

    #[test]
    fn champion_card_matcher_resolves_cn_title_and_name() {
        use crate::sources::ddragon::ChampionMeta;
        let mut dd = DDragonCatalog::default();
        dd.champions.insert(
            101,
            ChampionMeta {
                id: 101,
                key: "Xerath".into(),
                name: "远古巫灵".into(),
                title: "泽拉斯".into(),
                tags: vec!["Mage".into()],
                icon_url: String::new(),
                ..Default::default()
            },
        );
        dd.champions.insert(
            91,
            ChampionMeta {
                id: 91,
                key: "Talon".into(),
                name: "刀锋之影".into(),
                title: "泰隆".into(),
                tags: vec!["Assassin".into()],
                icon_url: String::new(),
                ..Default::default()
            },
        );
        dd.champions.insert(
            99,
            ChampionMeta {
                id: 99,
                key: "Lux".into(),
                name: "光辉女郎".into(),
                title: "拉克丝".into(),
                tags: vec!["Mage".into()],
                icon_url: String::new(),
                ..Default::default()
            },
        );
        assert_eq!(match_champion_from_text("远古巫灵", &dd).map(|x| x.0), Some(101));
        assert_eq!(match_champion_from_text("刀锋之影", &dd).map(|x| x.0), Some(91));
        assert_eq!(match_champion_from_text("泽拉斯", &dd).map(|x| x.0), Some(101));
        assert_eq!(match_champion_from_text("光辉女郎", &dd).map(|x| x.0), Some(99));
        // Multi-line icon artifact on line 1 must not break champion name on line 2
        assert_eq!(match_champion_from_text("心炎\n光辉女郎", &dd).map(|x| x.0), Some(99));
        assert!(match_champion_from_text("随机噪声", &dd).is_none());

        // 3-card flip-in repair & non-regression merge
        assert_eq!(merge_champ_select_cards(&[79, 0, 27], &[79, 99, 27]), vec![79, 99, 27]);
        assert_eq!(merge_champ_select_cards(&[79, 0, 27], &[0, 99, 0]), vec![79, 99, 27]);
        assert_eq!(merge_champ_select_cards(&[79, 99, 27], &[79, 0, 27]), vec![79, 99, 27]);
        // Duplicate champion across slots rejected during merge
        assert_eq!(merge_champ_select_cards(&[79, 0, 27], &[0, 79, 0]), vec![79, 0, 27]);
        // Delayed 3rd card upgrade (2-card -> 3-card) succeeds cleanly while partial 3-card never regresses 2-card
        assert_eq!(merge_champ_select_cards(&[79, 27], &[79, 99, 27]), vec![79, 99, 27]);
        assert_eq!(merge_champ_select_cards(&[79, 27], &[79, 0, 27]), vec![79, 27]);

        // Fast strip signature & sub-image crop sanity
        let mut strip = BgraImage {
            width: 64,
            height: 24,
            data: vec![16u8; 64 * 24 * 4],
        };
        let h0 = compute_strip_sample_hash(&strip);
        assert_ne!(h0, 0);
        // Painting a bright card title block changes the hash
        for y in 0..24 {
            for x in 16..32 {
                let idx = (y * 64 + x) * 4;
                strip.data[idx] = 240;
                strip.data[idx + 1] = 240;
                strip.data[idx + 2] = 240;
            }
        }
        let h1 = compute_strip_sample_hash(&strip);
        assert_ne!(h0, h1);
        let sub = crop_bgra_subimage(&strip, 16, 4, 16, 8);
        assert_eq!((sub.width, sub.height), (16, 8));
        assert_eq!(sub.data[0], 240);
    }

    #[test]
    fn augment_title_prefilter_accepts_cards_and_rejects_empty_dark_or_snow_frames() {
        // 1. Empty dark combat / death screen -> rejected (0 ONNX)
        let dark_frame = BgraImage {
            width: 240,
            height: 44,
            data: vec![20u8; 240 * 44 * 4],
        };
        assert!(!looks_like_augment_title_crop(&dark_frame));

        // 2. Bright icy Howling Abyss bridge snow -> rejected (0 ONNX)
        let mut snow_frame = BgraImage {
            width: 240,
            height: 44,
            data: vec![0u8; 240 * 44 * 4],
        };
        for px in snow_frame.data.as_chunks_mut::<4>().0 {
            px[0] = 235; // B
            px[1] = 215; // G
            px[2] = 195; // R
            px[3] = 255;
        }
        assert!(!looks_like_augment_title_crop(&snow_frame));

        // 3. Realistic augment card title (dark interior + centered crisp white glyph band) -> accepted
        let mut card_frame = dark_frame;
        for y in 14..30 {
            for x in 72..168 {
                let idx = (y * 240 + x) * 4;
                card_frame.data[idx] = 245;
                card_frame.data[idx + 1] = 245;
                card_frame.data[idx + 2] = 245;
                card_frame.data[idx + 3] = 255;
            }
        }
        assert!(looks_like_augment_title_crop(&card_frame));
    }

    #[test]
    fn adaptive_title_crop_strips_card_border_and_isolates_white_title() {
        // 200x48 dark card band with a bright silver border on x=0..4 and white title at y=14..28, x=60..140
        let w = 200usize;
        let h = 48usize;
        let mut data = vec![0u8; w * h * 4];
        for i in 0..(w * h) {
            data[i * 4] = 22;
            data[i * 4 + 1] = 19;
            data[i * 4 + 2] = 6;
            data[i * 4 + 3] = 255;
        }
        // Left silver card border (should be excluded by outer 5% edge mask!)
        for y in 0..h {
            for x in 0..5 {
                let i = (y * w + x) * 4;
                data[i] = 210;
                data[i + 1] = 210;
                data[i + 2] = 210;
            }
        }
        // White title glyphs in center
        for y in 14..28 {
            for x in 60..140 {
                let i = (y * w + x) * 4;
                data[i] = 245;
                data[i + 1] = 245;
                data[i + 2] = 245;
            }
        }
        // Lower tag pill below dark gap (y=36..44) — must NOT merge into title crop!
        for y in 36..44 {
            for x in 80..120 {
                let i = (y * w + x) * 4;
                data[i] = 180;
                data[i + 1] = 180;
                data[i + 2] = 180;
            }
        }

        let img = BgraImage { width: w, height: h, data };
        let cropped = extract_adaptive_title_crop(&img);
        assert!(cropped.width < 130, "expected tight width, got {}", cropped.width);
        assert!(cropped.height <= 28, "expected title band without lower pill, got {}", cropped.height);
    }

    #[test]
    fn multiline_projection_splits_bonus_body_lines_cleanly() {
        let w = 220usize;
        let h = 160usize;
        let mut data = vec![16u8; w * h * 4];
        // Line 1 (white description at y=20..33)
        for y in 20..34 {
            for x in 24..190 {
                let i = (y * w + x) * 4;
                data[i] = 230;
                data[i + 1] = 230;
                data[i + 2] = 230;
                data[i + 3] = 255;
            }
        }
        // Line 2 (gold bonus grant at y=70..83: BGR = 40, 200, 245)
        for y in 70..84 {
            for x in 36..170 {
                let i = (y * w + x) * 4;
                data[i] = 40;
                data[i + 1] = 200;
                data[i + 2] = 245;
                data[i + 3] = 255;
            }
        }
        // Line 3 (green stat bonus at y=115..128: BGR = 90, 235, 80)
        for y in 115..129 {
            for x in 50..160 {
                let i = (y * w + x) * 4;
                data[i] = 90;
                data[i + 1] = 235;
                data[i + 2] = 80;
                data[i + 3] = 255;
            }
        }
        let img = BgraImage { width: w, height: h, data };
        let lines = extract_multiline_text_crops(&img);
        assert_eq!(lines.len(), 3, "expected 3 split lines, got {}", lines.len());
        for crop in &lines {
            assert!(crop.width >= 100 && crop.height >= 16 && crop.height <= 36);
        }
    }

    #[test]
    fn rapidfuzz_partial_ratio_and_alias_table_rescue_noisy_ocr() {
        let cat = sample_catalog();
        // Edge artifact + internal typo simultaneously ("1珠光户手" -> "珠光护手")
        let (hit1, conf1) =
            match_augment_from_text("1珠光户手", &cat).expect("partial_ratio + alias rescues edge+typo");
        assert_eq!(hit1.id, 1004);
        assert!(conf1 >= 0.70, "expected strong confidence, got {conf1}");

        // Direct alias hit ("珠光护干" -> "珠光护手")
        let (hit2, conf2) = match_augment_from_text("珠光护干", &cat).expect("alias exact hit");
        assert_eq!(hit2.id, 1004);
        assert!(conf2 >= 0.99, "expected alias near-1.0 confidence, got {conf2}");

        // Fullwidth & Roman numeral normalization (Ⅰ=i, Ⅱ=ii, Ⅲ=iii -> 6 i's)
        assert_eq!(normalize_augment_text("ＡＢＣⅠⅡⅢ０１"), "abciiiiii01");
    }

    #[test]
    fn heal_augment_event_preserves_transient_drop_without_blocking_reroll() {
        let hex = HexDataSnapshot {
            catalog: sample_catalog(),
            ..Default::default()
        };
        let dd = DDragonCatalog::default();
        let bd = BigDataStageSnapshot::default();
        let make_ev = |raws: [&str; 3]| OcrAugmentResultEvent {
            timestamp_ms: 0,
            elapsed_ms: 30,
            source: "paddle-onnx".to_string(),
            window_found: true,
            hero_champion_id: 1,
            current_round: 1,
            big_data_matches: 0,
            enemy_summary: None,
            self_archetype_label: None,
            error: None,
            card_count: 3,
            slots: resolve_ocr_slots(
                [raws[0].into(), raws[1].into(), raws[2].into()],
                &hex,
                None,
                &[],
                None,
                &[],
                1,
                &bd,
                &dd,
            ),
        };

        let prev = make_ev(["珠光护手", "逃跑计划", "歌利亚巨人"]);
        // Frame 2: slot 1 momentarily occluded -> should heal back to 逃跑计划
        let mut dropped = make_ev(["珠光护手", "", "歌利亚巨人"]);
        assert!(heal_augment_event_with_prev(Some(&prev), &mut dropped));
        assert!(dropped.slots[1].matched);
        assert_eq!(dropped.slots[1].augment_id, Some(2001));

        // Frame 3: user rerolled slot 1 to 会心防御 -> must NOT overwrite the new rerolled card!
        let mut rerolled = make_ev(["珠光护手", "会心防御", "歌利亚巨人"]);
        assert!(!heal_augment_event_with_prev(Some(&prev), &mut rerolled));
        assert_eq!(rerolled.slots[1].augment_id, Some(2003));
    }

    #[test]
    fn icon_override_rescues_unmatched_slot_in_dual_channel_resolution() {
        let hex = HexDataSnapshot {
            catalog: sample_catalog(),
            ..Default::default()
        };
        let dd = DDragonCatalog::default();
        let bd = BigDataStageSnapshot::default();
        let slots = resolve_ocr_slots_with_overrides(
            vec!["珠光护手".into(), "".into(), "歌利亚巨人".into()],
            &[None, Some((2001, 0.992)), None],
            &[],
            &hex,
            None,
            &[],
            None,
            &[],
            1,
            &bd,
            &dd,
        );
        assert!(slots[0].matched && slots[0].augment_id == Some(1004));
        assert!(slots[1].matched && slots[1].augment_id == Some(2001));
        assert_eq!(slots[1].name.as_deref(), Some("逃跑计划"));
        assert!(slots[2].matched && slots[2].augment_id == Some(1022));
    }

    #[test]
    fn dual_augment_combo_boost_annotates_and_promotes_strong_synergy() {
        let hex = HexDataSnapshot {
            catalog: sample_catalog(),
            ..Default::default()
        };
        let dd = DDragonCatalog::default();
        let bd = BigDataStageSnapshot::default();
        let mut slots = resolve_ocr_slots(
            ["珠光护手".into(), "逃跑计划".into(), "歌利亚巨人".into()],
            &hex,
            None,
            &[],
            None,
            &[],
            2,
            &bd,
            &dd,
        );
        let build = HexHeroBuildDetail {
            champion_id: 236,
            augment_combos: vec![crate::sources::hex101::HexAugmentCombo {
                augment_ids: [2003, 1004],
                win_rate: 0.679,
                pick_rate: 0.08,
                sample_count: 120,
            }],
            ..Default::default()
        };
        apply_dual_augment_combo_boost(&mut slots, &[2003], Some(&build), &hex);
        assert_eq!(slots[0].combo_partner_name.as_deref(), Some("会心防御"));
        assert_eq!(slots[0].combo_win_rate, Some(0.679));
        assert_eq!(slots[0].combo_sample_count, 120);
        assert!(slots[0].is_best_pick);
        assert_eq!(slots[0].verdict_label, "质变联动 · 首选");
        assert!(!slots[1].is_best_pick);
        assert!(slots[1].combo_partner_name.is_none());
    }

    #[test]
    fn hero_specific_stage_stats_override_global_for_veigar_eureka_vs_spatula() {
        use crate::sources::aramkit::{AramkitHeroAugmentProfile, AramkitHeroAugmentStat};

        let mut catalog = HashMap::new();
        catalog.insert(
            1030,
            AugmentCatalogItem {
                id: 1030,
                name: "尤里卡".into(),
                name_en: "ARAM_Eureka".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "获得相当于法术强度的技能急速。".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        catalog.insert(
            1154,
            AugmentCatalogItem {
                id: 1154,
                name: "海牛阿福的勇士".into(),
                name_en: "ARAM_Quest_UrfsChampion".into(),
                level: "kPrismatic".into(),
                level_zh: "棱彩".into(),
                tooltip: "任务：参与击杀次。奖励：金铲铲".into(),
                icon_url: String::new(),
                small_icon_url: String::new(),
            },
        );
        let hex = HexDataSnapshot {
            catalog,
            ..Default::default()
        };
        let dd = DDragonCatalog::default();

        // Global Stage 1 (inverted vs Veigar: Spatula 51.57% > Eureka 50.24%)
        let mut by_augment = HashMap::new();
        by_augment.insert(
            1030,
            AugmentBigDataStages {
                augment_id: 1030,
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 81,
                        tier: "B".into(),
                        sample_count: 520_293,
                        win_rate: 0.5024,
                        pick_rate: 0.0129,
                    }),
                    None,
                    None,
                    None,
                ],
                early_pick_share: 0.47,
                best_stage: 3,
            },
        );
        by_augment.insert(
            1154,
            AugmentBigDataStages {
                augment_id: 1154,
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 46,
                        tier: "A".into(),
                        sample_count: 314_974,
                        win_rate: 0.5157,
                        pick_rate: 0.0078,
                    }),
                    None,
                    None,
                    None,
                ],
                early_pick_share: 1.0,
                best_stage: 1,
            },
        );
        let bd = BigDataStageSnapshot {
            by_augment,
            ..Default::default()
        };

        // Veigar-specific Stage 1 (true reality: Eureka 54.18% S >> Spatula 47.74% B)
        let mut hero_augment_stages = HashMap::new();
        hero_augment_stages.insert(
            1030,
            AramkitHeroAugmentProfile {
                augment_id: 1030,
                all: Some(AramkitHeroAugmentStat {
                    augment_id: 1030,
                    rank: 3,
                    tier: "S".into(),
                    sample_count: 81_320,
                    pick_rate: 0.185,
                    win_rate: 0.5341,
                }),
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 4,
                        tier: "S".into(),
                        sample_count: 21_059,
                        win_rate: 0.5418,
                        pick_rate: 0.0486,
                    }),
                    None,
                    None,
                    None,
                ],
            },
        );
        hero_augment_stages.insert(
            1154,
            AramkitHeroAugmentProfile {
                augment_id: 1154,
                all: Some(AramkitHeroAugmentStat {
                    augment_id: 1154,
                    rank: 77,
                    tier: "B".into(),
                    sample_count: 3_973,
                    pick_rate: 0.009,
                    win_rate: 0.4709,
                }),
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 53,
                        tier: "B".into(),
                        sample_count: 2_147,
                        win_rate: 0.4774,
                        pick_rate: 0.005,
                    }),
                    None,
                    None,
                    None,
                ],
            },
        );
        let veigar_build = HexHeroBuildDetail {
            champion_id: 45,
            hero_augment_stages,
            ..Default::default()
        };

        let slots = resolve_ocr_slots(
            ["尤里卡".into(), "海牛阿福的勇士".into(), String::new()],
            &hex,
            Some(&veigar_build),
            &[],
            None,
            &[],
            1,
            &bd,
            &dd,
        );
        assert_eq!(slots[0].stage_scope.as_deref(), Some("hero_stage"));
        assert_eq!(slots[1].stage_scope.as_deref(), Some("hero_stage"));
        assert!((slots[0].stage_win_rate.unwrap() - 0.5418).abs() < 1e-4);
        assert!((slots[1].stage_win_rate.unwrap() - 0.4774).abs() < 1e-4);
        assert!(slots[0].stage_win_rate.unwrap() > slots[1].stage_win_rate.unwrap());
        assert_eq!(slots[0].stage_tier.as_deref(), Some("S"));
        assert_eq!(slots[1].stage_tier.as_deref(), Some("B"));
        assert!(slots[0].is_best_pick);
        assert!(!slots[1].is_best_pick);
        assert!(!slots[1].synergy_reason.contains("第1轮抓成长/节奏收益最高"));
    }

    #[test]
    fn stage_metric_falls_back_from_hero_stage_to_hero_all_to_global() {
        use crate::sources::aramkit::{AramkitHeroAugmentProfile, AramkitHeroAugmentStat};

        let global = AugmentBigDataStages {
            augment_id: 1030,
            stages: [
                Some(StageAugmentMetric {
                    stage: 1,
                    rank: 81,
                    tier: "B".into(),
                    sample_count: 500_000,
                    win_rate: 0.5024,
                    pick_rate: 0.012,
                }),
                None,
                None,
                None,
            ],
            early_pick_share: 0.5,
            best_stage: 1,
        };

        // Case 1: hero stage has low samples (80 < 150), hero all has enough (320 >= 250) -> hero_all
        let low_stage_profile = AramkitHeroAugmentProfile {
            augment_id: 1030,
            all: Some(AramkitHeroAugmentStat {
                augment_id: 1030,
                rank: 5,
                tier: "S".into(),
                sample_count: 320,
                pick_rate: 0.05,
                win_rate: 0.551,
            }),
            stages: [
                Some(StageAugmentMetric {
                    stage: 1,
                    rank: 10,
                    tier: "A".into(),
                    sample_count: 80,
                    win_rate: 0.60,
                    pick_rate: 0.02,
                }),
                None,
                None,
                None,
            ],
        };
        let (m1, sc1) = resolve_effective_stage_metric(Some(&low_stage_profile), Some(&global), 1);
        assert_eq!(sc1, Some("hero_all"));
        assert!((m1.unwrap().win_rate - 0.551).abs() < 1e-4);

        // Case 2: both hero stage and hero all below thresholds -> global_stage
        let tiny_profile = AramkitHeroAugmentProfile {
            augment_id: 1030,
            all: Some(AramkitHeroAugmentStat {
                augment_id: 1030,
                rank: 5,
                tier: "S".into(),
                sample_count: 120,
                pick_rate: 0.05,
                win_rate: 0.59,
            }),
            stages: [None, None, None, None],
        };
        let (m2, sc2) = resolve_effective_stage_metric(Some(&tiny_profile), Some(&global), 1);
        assert_eq!(sc2, Some("global_stage"));
        assert!((m2.unwrap().win_rate - 0.5024).abs() < 1e-4);
    }

    #[test]
    fn hero_grade_syncs_with_high_elo_and_combo_rejects_low_sample_noise() {
        use crate::sources::aramkit::{AramkitHeroAugmentProfile, AramkitHeroAugmentStat};
        use crate::sources::hex101::HexAugmentCombo;

        let mut catalog = HashMap::new();
        for (id, name) in [
            (1390u32, "超凡邪恶"),
            (1030, "尤里卡"),
            (3051, "蓝色屏障"),
            (2100, "急速之追求"),
        ] {
            catalog.insert(
                id,
                AugmentCatalogItem {
                    id,
                    name: name.into(),
                    name_en: String::new(),
                    level: "kGold".into(),
                    level_zh: "黄金".into(),
                    tooltip: String::new(),
                    icon_url: String::new(),
                    small_icon_url: String::new(),
                },
            );
        }
        let hex = HexDataSnapshot {
            catalog,
            ..Default::default()
        };
        let dd = DDragonCatalog::default();
        let bd = BigDataStageSnapshot::default();

        // 101 says Super Evil (1390) is S #5, but hero high-Elo says B #48 (47.70%)
        let mut hero_augment_stages = HashMap::new();
        hero_augment_stages.insert(
            1390,
            AramkitHeroAugmentProfile {
                augment_id: 1390,
                all: Some(AramkitHeroAugmentStat {
                    augment_id: 1390,
                    rank: 48,
                    tier: "B".into(),
                    sample_count: 47_749,
                    pick_rate: 0.113,
                    win_rate: 0.4770,
                }),
                stages: [
                    Some(StageAugmentMetric {
                        stage: 1,
                        rank: 48,
                        tier: "B".into(),
                        sample_count: 15_000,
                        win_rate: 0.4770,
                        pick_rate: 0.05,
                    }),
                    None,
                    None,
                    None,
                ],
            },
        );
        hero_augment_stages.insert(
            3051,
            AramkitHeroAugmentProfile {
                augment_id: 3051,
                all: Some(AramkitHeroAugmentStat {
                    augment_id: 3051,
                    rank: 9,
                    tier: "S".into(),
                    sample_count: 15_304,
                    pick_rate: 0.0348,
                    win_rate: 0.5275,
                }),
                stages: [None, None, None, None],
            },
        );

        let build = HexHeroBuildDetail {
            champion_id: 45,
            augments: vec![HexHeroAugmentPick {
                augment_id: 1390,
                rank: 5,
                level: "kGold".into(),
                tier: "S".into(),
                pick_rate: 0.113,
                grade: "S".into(),
            }],
            hero_augment_stages,
            augment_combos: vec![
                // 55-game noise combo on 2100 must be ignored
                HexAugmentCombo {
                    augment_ids: [1030, 2100],
                    sample_count: 55,
                    pick_rate: 0.0001,
                    win_rate: 0.7455,
                },
                // Real 2944-game combo on 3051 (+7.1% lift over 52.75% single WR) must win
                HexAugmentCombo {
                    augment_ids: [1030, 3051],
                    sample_count: 2944,
                    pick_rate: 0.0067,
                    win_rate: 0.5988,
                },
            ],
            ..Default::default()
        };

        let mut slots = resolve_ocr_slots(
            ["超凡邪恶".into(), "蓝色屏障".into(), "急速之追求".into()],
            &hex,
            Some(&build),
            &[],
            None,
            &[],
            1,
            &bd,
            &dd,
        );
        // #1: No left-S / right-B conflict on Super Evil
        assert_eq!(slots[0].hero_grade.as_deref(), Some("B"));
        assert_eq!(slots[0].stage_tier.as_deref(), Some("B"));
        assert_eq!(slots[0].hero_rank, Some(48));
        assert!(!slots[0].synergy_reason.contains("本命 S"));

        // The combo partner may come from a bonus beyond the first four slots.
        apply_dual_augment_combo_boost(&mut slots, &[1, 2, 3, 4, 5, 1030], Some(&build), &hex);
        assert!(
            slots[2].combo_partner_name.is_none(),
            "55-game noise combo must not annotate or promote"
        );
        assert_eq!(slots[1].combo_partner_name.as_deref(), Some("尤里卡"));
        assert!(slots[1].is_best_pick);
        assert_eq!(slots[1].verdict_label, "质变联动 · 首选");
    }

    #[test]
    fn multiline_crops_never_truncate_bottom_bonus_line_after_many_body_lines() {
        // Synthetic 320x380 dark card body containing:
        // - 2 narrow top noise spots (must be filtered out before line cap)
        // - 10 normal body text lines + 1 bottom bonus gold line (total 11 valid lines > old 8-line cap)
        let w = 320usize;
        let h = 380usize;
        let mut data = vec![12u8; w * h * 4];
        for px in data.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let mut paint_bar = |y0: usize, y1: usize, x0: usize, x1: usize, bgr: [u8; 3]| {
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let i = (y * w + x) * 4;
                    data[i] = bgr[0];
                    data[i + 1] = bgr[1];
                    data[i + 2] = bgr[2];
                }
            }
        };
        // 2 narrow noise speckles at top (width 6 < min_line_w 13)
        paint_bar(4, 12, 30, 35, [220, 220, 220]);
        paint_bar(18, 26, 50, 55, [220, 220, 220]);
        // 11 wide text lines from y=40 to y=350 (bottom line at y=340..350 is gold-colored bonus text)
        for idx in 0..11 {
            let y0 = 40 + idx * 30;
            let color = if idx == 10 {
                [40, 210, 250] // gold BGR
            } else {
                [230, 230, 230]
            };
            paint_bar(y0, y0 + 10, 24, 290, color);
        }
        let img = BgraImage { width: w, height: h, data };
        let crops = extract_multiline_text_crops(&img);
        assert_eq!(crops.len(), 11, "all 11 valid body lines including bottom bonus line must be kept");
        // Verify the last crop actually contains the bottom gold bonus pixels (R=250, G=210, B=40)
        let last = crops.last().unwrap();
        let has_gold = last
            .data
            .as_chunks::<4>().0.iter()
            .any(|px| px[2] >= 240 && px[1] >= 200 && px[0] <= 60);
        assert!(has_gold, "bottom bonus gold line must never be truncated");
    }

    #[test]
    fn select_bonus_line_crops_keeps_bottom_and_colored_lines_bounded() {
        let w = 320usize;
        let h = 380usize;
        let mut data = vec![12u8; w * h * 4];
        for px in data.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        let paint_rect = |buf: &mut [u8], width: usize, y0: usize, y1: usize, x0: usize, x1: usize, bgr: [u8; 3]| {
            for y in y0..=y1 {
                for x in x0..x1 {
                    let i = (y * width + x) * 4;
                    buf[i] = bgr[0];
                    buf[i + 1] = bgr[1];
                    buf[i + 2] = bgr[2];
                }
            }
        };
        // 11 lines: indices 1 (cyan), 2 (green), 3 (orange) are earlier colored lines;
        // index 10 (gold) is the bottom reward line. TRAILING_KEEP=5, MAX_SELECTED=7 keeps
        // latest 2 earlier colored lines (2 & 3) + bottom 5 lines (6..=10) in ascending order.
        for idx in 0..11 {
            let y0 = 20 + idx * 32;
            let color = match idx {
                1 => [240, 220, 40],  // cyan earlier colored line (should be evicted)
                2 => [80, 235, 90],   // green earlier colored line (kept)
                3 => [40, 150, 245],  // orange earlier colored line (kept)
                10 => [40, 210, 250], // gold reward at bottom (kept)
                _ => [230, 230, 230], // white body copy
            };
            paint_rect(&mut data, w, y0, y0 + 10, 24, 290, color);
        }
        let img = BgraImage { width: w, height: h, data };
        let selected = super::pipeline::select_bonus_line_crops(&img);
        assert_eq!(selected.len(), 7, "should keep latest 2 earlier colored lines + bottom 5 lines");
        let has_cyan = |crop: &BgraImage| {
            crop.data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[0] >= 220 && px[1] >= 200 && px[2] <= 60)
        };
        let has_green = |crop: &BgraImage| {
            crop.data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[1] >= 220 && px[0] <= 100 && px[2] <= 110)
        };
        let has_orange = |crop: &BgraImage| {
            crop.data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[2] >= 230 && (130..=170).contains(&px[1]) && px[0] <= 60)
        };
        let has_gold = |crop: &BgraImage| {
            crop.data
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[2] >= 240 && px[1] >= 200 && px[0] <= 60)
        };
        assert!(!selected.iter().any(has_cyan), "oldest earlier colored line (index 1) must be dropped");
        assert!(has_green(&selected[0]), "line 2 (green) must be first in ascending order");
        assert!(has_orange(&selected[1]), "line 3 (orange) must be second in ascending order");
        assert!(has_gold(selected.last().unwrap()), "bottom gold bonus line must be preserved last");

        // lines.len() <= 5 passthrough: 4 white lines -> all 4 returned unchanged
        let sh = 180usize;
        let mut short_data = vec![12u8; w * sh * 4];
        for px in short_data.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        for idx in 0..4 {
            let y0 = 20 + idx * 32;
            paint_rect(&mut short_data, w, y0, y0 + 10, 24, 290, [230, 230, 230]);
        }
        let short_img = BgraImage { width: w, height: sh, data: short_data };
        assert_eq!(
            super::pipeline::select_bonus_line_crops(&short_img).len(),
            4,
            "lines.len() <= 5 must pass through all lines"
        );

        // Horizontal border bleed exclusion: colored pixels strictly within outer 3% left/right
        // edge of an earlier white line must NOT promote it above the 5 trailing lines.
        let mut bleed_data = vec![12u8; w * h * 4];
        for px in bleed_data.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        for idx in 0..11 {
            let y0 = 20 + idx * 32;
            if idx == 1 {
                paint_rect(&mut bleed_data, w, y0, y0 + 10, 18, 302, [230, 230, 230]);
                // Outer 2% of the 296px cropped line (x_in_crop 2..6 and 290..294)
                paint_rect(&mut bleed_data, w, y0, y0 + 10, 14, 18, [40, 210, 250]);
                paint_rect(&mut bleed_data, w, y0, y0 + 10, 302, 306, [40, 210, 250]);
            } else {
                paint_rect(&mut bleed_data, w, y0, y0 + 10, 24, 290, [230, 230, 230]);
            }
        }
        let bleed_img = BgraImage { width: w, height: h, data: bleed_data };
        assert_eq!(extract_multiline_text_crops(&bleed_img).len(), 11);
        assert_eq!(
            super::pipeline::select_bonus_line_crops(&bleed_img).len(),
            5,
            "outer-edge colored border bleed must not promote an earlier white line"
        );
    }

    #[test]
    fn incremental_slot_planner_targets_only_rerolled_or_changed_slots() {
        let cat = sample_catalog();
        let mk_card = |seed: u8| -> BgraImage {
            let (w, h) = (160, 40);
            let mut data = vec![18u8; w * h * 4];
            for y in 10..30 {
                for x in 20..140 {
                    let i = (y * w + x) * 4;
                    let bright = if ((x + y + seed as usize * 7) % 9) < 3 {
                        235
                    } else {
                        24
                    };
                    data[i] = bright;
                    data[i + 1] = bright;
                    data[i + 2] = bright;
                    data[i + 3] = 255;
                }
            }
            BgraImage { width: w, height: h, data }
        };
        let blank_card = || BgraImage {
            width: 160,
            height: 40,
            data: vec![12u8; 160 * 40 * 4],
        };

        let before = vec![mk_card(1), mk_card(2), mk_card(3)];
        let prev_fp = StripFingerprint::from_crops(&before);

        // Case 1: explicit reroll on slot 1 (confirmed[1] = None) while slots 0 and 2 are unchanged
        let hint_reroll = super::SlotReuseHint {
            prev_fp,
            card_count: 3,
            confirmed: vec![
                Some((1004, "珠光护手".into(), 0.99)),
                None,
                Some((1022, "歌利亚巨人".into(), 0.98)),
            ],
        };
        let after_reroll = vec![mk_card(1), mk_card(9), mk_card(3)];
        let fp_after_reroll = StripFingerprint::from_crops(&after_reroll);
        let (reused, dirty) =
            super::pipeline::plan_incremental_slots(&hint_reroll, fp_after_reroll, &cat)
                .expect("should reuse 2 unchanged slots and only OCR slot 1");
        assert_eq!(dirty, vec![1]);
        assert_eq!(reused[0], Some((1004, "珠光护手".into(), 0.99)));
        assert_eq!(reused[1], None);
        assert_eq!(reused[2], Some((1022, "歌利亚巨人".into(), 0.98)));

        // Case 2: undetected visual change on slot 2 -> fingerprint catches it automatically
        let hint_all = super::SlotReuseHint {
            prev_fp,
            card_count: 3,
            confirmed: vec![
                Some((1004, "珠光护手".into(), 0.99)),
                Some((2001, "逃跑计划".into(), 0.97)),
                Some((1022, "歌利亚巨人".into(), 0.98)),
            ],
        };
        let after_slot2 = vec![mk_card(1), mk_card(2), blank_card()];
        let fp_slot2 = StripFingerprint::from_crops(&after_slot2);
        let (reused2, dirty2) = super::pipeline::plan_incremental_slots(&hint_all, fp_slot2, &cat)
            .expect("should detect changed slot 2 via fingerprint");
        assert_eq!(dirty2, vec![2]);
        assert_eq!(reused2[0], Some((1004, "珠光护手".into(), 0.99)));
        assert_eq!(reused2[1], Some((2001, "逃跑计划".into(), 0.97)));
        assert_eq!(reused2[2], None);

        // Case 3: all slots unchanged -> returns None so forced 3s verification runs full OCR
        assert!(super::pipeline::plan_incremental_slots(&hint_all, prev_fp, &cat).is_none());

        // Case 4: modal dismissed (all blank) -> returns None so FastEmptyMiss handles dismissal
        let dismissed = vec![blank_card(), blank_card(), blank_card()];
        let fp_dismissed = StripFingerprint::from_crops(&dismissed);
        assert!(super::pipeline::plan_incremental_slots(&hint_all, fp_dismissed, &cat).is_none());

        // Case 5: low-confidence (0.62) slot is NOT reused even with identical pixels
        let hint_low_conf = super::SlotReuseHint {
            prev_fp,
            card_count: 3,
            confirmed: vec![
                Some((1004, "珠光护手".into(), 0.99)),
                Some((2001, "逃跑计划".into(), 0.62)),
                Some((1022, "歌利亚巨人".into(), 0.98)),
            ],
        };
        let (reused_low, dirty_low) =
            super::pipeline::plan_incremental_slots(&hint_low_conf, prev_fp, &cat)
                .expect("low-confidence slot must be forced dirty while 2 valid slots reuse");
        assert_eq!(dirty_low, vec![1]);
        assert_eq!(reused_low[0], Some((1004, "珠光护手".into(), 0.99)));
        assert_eq!(reused_low[1], None);
        assert_eq!(reused_low[2], Some((1022, "歌利亚巨人".into(), 0.98)));

        // Case 6: NaN confidence slot is NOT reused (forced dirty)
        let hint_nan = super::SlotReuseHint {
            prev_fp,
            card_count: 3,
            confirmed: vec![
                Some((1004, "珠光护手".into(), f64::NAN)),
                Some((2001, "逃跑计划".into(), 0.97)),
                Some((1022, "歌利亚巨人".into(), 0.98)),
            ],
        };
        let (reused_nan, dirty_nan) =
            super::pipeline::plan_incremental_slots(&hint_nan, prev_fp, &cat)
                .expect("NaN-confidence slot must be forced dirty while 2 valid slots reuse");
        assert_eq!(dirty_nan, vec![0]);
        assert_eq!(reused_nan[0], None);
        assert_eq!(reused_nan[1], Some((2001, "逃跑计划".into(), 0.97)));
        assert_eq!(reused_nan[2], Some((1022, "歌利亚巨人".into(), 0.98)));

        // Case 7: reused_count == 1 returns None
        let hint_one_reused = super::SlotReuseHint {
            prev_fp,
            card_count: 3,
            confirmed: vec![Some((1004, "珠光护手".into(), 0.99)), None, None],
        };
        assert!(
            super::pipeline::plan_incremental_slots(&hint_one_reused, prev_fp, &cat).is_none(),
            "reused_count == 1 must fall back to full OCR"
        );

        // Case 8: 4-card layout reuses 3 unchanged slots and targets only 1 dirty slot
        let before4 = vec![mk_card(1), mk_card(2), mk_card(3), mk_card(4)];
        let prev_fp4 = StripFingerprint::from_crops(&before4);
        let after4 = vec![mk_card(1), mk_card(2), blank_card(), mk_card(4)];
        let fp_after4 = StripFingerprint::from_crops(&after4);
        let hint4 = super::SlotReuseHint {
            prev_fp: prev_fp4,
            card_count: 4,
            confirmed: vec![
                Some((1004, "珠光护手".into(), 0.99)),
                Some((2001, "逃跑计划".into(), 0.97)),
                Some((2002, "注魔".into(), 0.96)),
                Some((1022, "歌利亚巨人".into(), 0.98)),
            ],
        };
        let (reused4, dirty4) =
            super::pipeline::plan_incremental_slots(&hint4, fp_after4, &cat)
                .expect("4-card layout should reuse 3 unchanged slots and OCR only slot 2");
        assert_eq!(dirty4, vec![2]);
        assert_eq!(reused4[0], Some((1004, "珠光护手".into(), 0.99)));
        assert_eq!(reused4[1], Some((2001, "逃跑计划".into(), 0.97)));
        assert_eq!(reused4[2], None);
        assert_eq!(reused4[3], Some((1022, "歌利亚巨人".into(), 0.98)));
    }

    #[test]
    fn incremental_contracts_preserve_fingerprint_confidence_and_clear_rerolls() {
        let cat = sample_catalog();
        let mk_card = |seed: u8, bias: u8| -> BgraImage {
            let (w, h) = (160, 40);
            let mut data = vec![18u8.saturating_add(bias); w * h * 4];
            for y in 10..30 {
                for x in 20..140 {
                    let i = (y * w + x) * 4;
                    let bright = if ((x + y + seed as usize * 7) % 9) < 3 {
                        235u8.saturating_add(bias)
                    } else {
                        24u8.saturating_add(bias)
                    };
                    data[i] = bright;
                    data[i + 1] = bright;
                    data[i + 2] = bright;
                    data[i + 3] = 255;
                }
            }
            BgraImage { width: w, height: h, data }
        };
        let blank_card = BgraImage {
            width: 160,
            height: 40,
            data: vec![12u8; 160 * 40 * 4],
        };

        // 1. StripFingerprint::with_updated_slots updates only dirty slots and keeps reused slots
        //    identical to prev_fp (preventing shimmer drift accumulation).
        let prev_fp = StripFingerprint::from_crops(&[mk_card(1, 0), mk_card(2, 0), mk_card(3, 0)]);
        let fresh_fp = StripFingerprint::from_crops(&[
            mk_card(1, 3),
            blank_card.clone(),
            mk_card(3, 3),
        ]);
        let expected_merged =
            StripFingerprint::from_crops(&[mk_card(1, 0), blank_card, mk_card(3, 0)]);
        let merged = prev_fp.with_updated_slots(&fresh_fp, &[1]);
        assert_eq!(merged, expected_merged);
        assert_ne!(merged, prev_fp);
        assert_ne!(merged, fresh_fp);

        // 2. AugmentMatch::confirmed preserves original score (no .max(0.85)) with needs_icon() == false
        let item = cat.get(&1004).unwrap();
        let confirmed_low = super::matcher::AugmentMatch::confirmed(item, 0.72);
        assert_eq!(confirmed_low.item.id, 1004);
        assert!(
            (confirmed_low.score - 0.72).abs() < 1e-9,
            "confirmed() must preserve original score 0.72 without clamping to 0.85"
        );
        assert!(
            !confirmed_low.needs_icon(),
            "confirmed() must return needs_icon() == false"
        );

        // 3. AugmentWatchTracker::has_pending_reroll() clears on pause_for_scoreboard and 4->3 transition
        let mk_slot = |idx: usize, id: Option<u32>| {
            let mut slot = super::matcher::empty_ocr_slots(&[String::new()]).remove(0);
            slot.slot_index = idx;
            slot.matched = id.is_some();
            slot.match_confidence = if id.is_some() { 1.0 } else { 0.0 };
            slot.augment_id = id;
            slot
        };
        let four_cards = vec![
            mk_slot(0, Some(1004)),
            mk_slot(1, Some(1022)),
            mk_slot(2, Some(2001)),
            mk_slot(3, Some(2002)),
        ];
        let three_cards = vec![
            mk_slot(0, Some(1004)),
            mk_slot(1, Some(1022)),
            mk_slot(2, Some(2001)),
        ];
        let mut tracker = AugmentWatchTracker::default();
        tracker.step(&four_cards);
        tracker.reroll(3);
        assert!(tracker.has_pending_reroll());
        tracker.pause_for_scoreboard(false);
        assert!(
            !tracker.has_pending_reroll(),
            "pause_for_scoreboard(false) must clear pending rerolls"
        );

        tracker.step(&four_cards);
        tracker.reroll(3);
        assert!(tracker.has_pending_reroll());
        tracker.pause_for_scoreboard(true);
        assert!(
            !tracker.has_pending_reroll(),
            "pause_for_scoreboard(true) must clear pending rerolls"
        );

        tracker.step(&four_cards);
        tracker.reroll(3);
        assert!(tracker.has_pending_reroll());
        tracker.step(&three_cards);
        assert!(
            !tracker.has_pending_reroll(),
            "4->3 layout transition must clear pending rerolls"
        );
    }
