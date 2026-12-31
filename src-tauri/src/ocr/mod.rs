//! Pure-PaddleOCR ONNX screen-crop augment & champion card recognizer (zero WinRT, zero Python):
//! 1. Primary: `PP-OCRv5_rec_mobile` via ONNX Runtime (`ort`) + adaptive white-text title bbox.
//! 2. Secondary text cross-check: batched `PP-OCRv4_rec_mobile` on low-confidence / unmatched slots.
//! 3. Visual channel: Official `large_Icon` tight-bbox 32x32 NCC recovery for weak/missed slots.
//! 4. Multi-line bonus body: Pure-Rust horizontal brightness projection line splitter + bucketed PaddleOCR.
//!
//! Zero Python/PowerShell child processes, zero WinRT language-pack dependency, zero temp files, zero memory reading.
//! Anchors strictly to `RiotWindowClass` physical client area -> centered 16:9 safe box (augment cards)
//! and raw `RCLIENT` client area (ChampSelect cards).

pub mod bonus;
mod capture;
mod deferred;
pub(crate) use deferred::BonusReader;
pub(crate) use scoring::resolve_ocr_slots_with_prematched;
pub mod dxgi_capture;
mod geometry;
pub mod icon_match;
pub mod input;
pub mod matcher;
pub mod paddle;
mod pipeline;
mod preprocess;
mod scoring;
pub mod watcher;

pub use crate::tactics;
pub use bonus::compute_augment_gold_value;
pub use capture::{BgThreadPriorityGuard, OcrThreadPriorityGuard};
pub use geometry::{augment_crop_rects, augment_crop_rects_4, augment_icon_crop_rects};
pub use input::{
    detect_card_body_click_detail, detect_card_click_event, detect_cursor_card_slot_n,
    is_riot_game_foreground, is_scoreboard_tab_held, reset_mouse_click_latch, CardClickEvent,
};
pub use matcher::{
    match_augment_from_text, match_augment_from_text_in_subset, match_champion_from_text,
    normalize_augment_text,
};
pub use pipeline::{
    merge_champ_select_cards, run_champ_select_cards_ocr_with_fp, run_native_augment_ocr_ex,
    run_native_augment_ocr_incremental, EmptyFrameMode, SlotReuseHint,
};
#[cfg(test)]
pub use preprocess::extract_adaptive_title_crop;
pub use preprocess::{extract_multiline_text_crops, BgraImage, StripFingerprint};
#[cfg(test)]
pub use scoring::{resolve_ocr_slots, resolve_ocr_slots_n};
pub use scoring::{
    apply_dual_augment_combo_boost, apply_personal_augment_memory,
    resolve_ocr_slots_with_overrides, OcrAugmentResultEvent, OcrAugmentSlot,
};
pub use watcher::{
    heal_augment_event_with_prev, resolve_watcher_dismiss, AugmentWatchAction, AugmentWatchTracker,
    AutoDetectWindowController, WatcherDismissContext, WatcherDismissDecision,
};

#[cfg(test)]
mod tests;
