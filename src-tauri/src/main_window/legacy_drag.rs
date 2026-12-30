//! Old WebView2 engines lack native caption hit testing. Only move using
//! coordinates captured by this press. Never take over current mouse input.
use std::sync::Mutex;
use tauri::{Manager, PhysicalPosition, PhysicalRect, Window};

type Point = PhysicalPosition<i32>;
type WorkArea = PhysicalRect<i32, u32>;
const TITLE_HEIGHT: f64 = 46.;

#[derive(serde::Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Move,
    End,
    Cancel,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DragDelta {
    gesture: u64,
    sequence: u32,
    phase: Phase,
    // Cumulative CSS displacement from the original press. Every packet can
    // stand alone even if a coalesced move or an earlier IPC never arrives.
    x: f64,
    y: f64,
    anchor_x: f64,
    anchor_y: f64,
}

#[derive(Clone, Copy)]
struct Frame {
    outer: Point,
    inner: Point,
    width: u32,
    scale: f64,
}

impl Frame {
    fn read(window: &Window) -> tauri::Result<Self> {
        Ok(Self {
            outer: window.outer_position()?,
            inner: window.inner_position()?,
            width: window.inner_size()?.width,
            scale: window.scale_factor()?,
        })
    }

    fn anchor(self, delta: &DragDelta) -> Point {
        Point::new(
            (delta.anchor_x * f64::from(self.width)).round() as i32,
            (delta.anchor_y * self.scale).round() as i32,
        )
    }

    // The original client origin and scale stay fixed even if Windows moves
    // the restored window to a different display or changes its DPI.
    fn pointer(self, delta: &DragDelta) -> Option<Point> {
        let offset = self.anchor(delta);
        let translate = |origin: i32, anchor: i32, distance: f64| {
            let pixels = (distance * self.scale).round();
            if !pixels.is_finite() || pixels.abs() > 32768. {
                return None;
            }
            origin.checked_add(anchor)?.checked_add(pixels as i32)
        };
        Some(Point::new(
            translate(self.inner.x, offset.x, delta.x)?,
            translate(self.inner.y, offset.y, delta.y)?,
        ))
    }

    fn destination(self, pointer: Point, delta: &DragDelta, work: &WorkArea) -> Option<Point> {
        let anchor = self.anchor(delta);
        let (left, top) = (i64::from(work.position.x), i64::from(work.position.y));
        let (width, height) = (i64::from(work.size.width), i64::from(work.size.height));
        // Leave at least half of the caption (including the brand or grip)
        // and its full height accessible even after a drag into the taskbar.
        let visible = width.min(i64::from(self.width) / 2);
        let caption = height.min((TITLE_HEIGHT * self.scale).ceil() as i64);
        let x = (i64::from(pointer.x) - i64::from(anchor.x)).clamp(
            left + visible - i64::from(self.width),
            left + width - visible,
        );
        let y = (i64::from(pointer.y) - i64::from(anchor.y)).clamp(top, top + height - caption);
        // The titlebar is in client coordinates. set_position takes the outer
        // frame, which may include invisible resize borders on Windows.
        Some(Point::new(
            (x + i64::from(self.outer.x) - i64::from(self.inner.x))
                .try_into()
                .ok()?,
            (y + i64::from(self.outer.y) - i64::from(self.inner.y))
                .try_into()
                .ok()?,
        ))
    }

    fn place(
        self,
        pointer: Point,
        delta: &DragDelta,
        work: &WorkArea,
        mut move_to: impl FnMut(Point) -> tauri::Result<Option<Frame>>,
    ) -> tauri::Result<()> {
        // A release can be the first packet on the other display. Allow one
        // correction for the actual frame returned after WM_DPICHANGED.
        let mut frame = self;
        for _ in 0..2 {
            let Some(target) = frame.destination(pointer, delta, work) else {
                break;
            };
            if target == frame.outer {
                break;
            }
            let Some(moved) = move_to(target)? else {
                break;
            };
            if frame.width == moved.width && frame.scale == moved.scale {
                break;
            }
            frame = moved;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct DragState(Mutex<Gesture>);

impl DragState {
    fn latest(&self) -> std::sync::MutexGuard<'_, Gesture> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn interrupt(&self) {
        self.latest().interrupt();
    }
}

#[derive(Default)]
struct Gesture {
    id: u64,
    sequence: u32,
    closed: bool,
    origin: Option<Frame>,
}

impl Gesture {
    // Register ownership before queuing work. A cancel, newer packet or another
    // user command can invalidate a move waiting for the UI thread.
    fn admit(&mut self, delta: &DragDelta) -> bool {
        if delta.gesture < self.id {
            return false;
        }
        if delta.gesture > self.id {
            self.id = delta.gesture;
            self.origin = None;
        } else if self.closed || delta.sequence <= self.sequence {
            return false;
        }
        self.sequence = delta.sequence;
        self.closed = delta.phase != Phase::Move;
        delta.phase != Phase::Cancel
    }

    fn interrupt(&mut self) {
        self.closed = true;
        self.sequence = 0; // No valid packet has sequence zero.
        self.origin = None;
    }

    fn current(&self, delta: &DragDelta) -> bool {
        self.id == delta.gesture && self.sequence == delta.sequence
    }

    fn origin(&mut self, delta: &DragDelta, frame: Frame) -> Option<Frame> {
        if !self.current(delta) {
            return None;
        }
        Some(*self.origin.get_or_insert(frame))
    }
}

fn apply(window: &Window, delta: &DragDelta) -> tauri::Result<()> {
    let state = window.state::<DragState>();
    // Never hold a state lock across a call into the window manager.
    if !window.is_visible()? || window.is_minimized()? {
        let mut latest = state.latest();
        if latest.current(delta) {
            latest.interrupt();
        }
        return Ok(());
    }
    let mut frame = Frame::read(window)?;
    let Some(origin) = state.latest().origin(delta, frame) else {
        return Ok(());
    };
    let Some(pointer) = origin.pointer(delta) else {
        return Ok(());
    };
    let monitor = match window.monitor_from_point(pointer.x.into(), pointer.y.into())? {
        Some(monitor) => monitor,
        None => match window.current_monitor()? {
            Some(monitor) => monitor,
            None => return Ok(()),
        },
    };
    if window.is_maximized()? && state.latest().current(delta) {
        window.unmaximize()?;
        frame = Frame::read(window)?;
    }
    let mut check_dpi = delta.phase == Phase::End && frame.scale != monitor.scale_factor();
    frame.place(pointer, delta, monitor.work_area(), |target| {
        // Restoring may re-enter the UI loop. Check ownership once more.
        if !state.latest().current(delta) {
            return Ok(None);
        }
        window.set_position(target)?;
        if check_dpi {
            check_dpi = false;
            return Frame::read(window).map(Some);
        }
        Ok(None)
    })
}

pub(super) fn dispatch(window: &Window, delta: DragDelta) -> Result<(), String> {
    if delta.gesture == 0
        || delta.sequence == 0
        || !delta.x.is_finite()
        || !delta.y.is_finite()
        || !(0.0..=1.0).contains(&delta.anchor_x)
        || !(0.0..=TITLE_HEIGHT).contains(&delta.anchor_y)
    {
        return Err("Invalid drag coordinates".into());
    }
    if !window.state::<DragState>().latest().admit(&delta) {
        return Ok(());
    }
    let target = window.clone();
    window
        .run_on_main_thread(move || {
            if let Err(err) = apply(&target, &delta) {
                tracing::warn!(%err, "Could not move LeagueKit");
            }
        })
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::PhysicalSize;

    fn frame(x: i32, y: i32, width: u32, scale: f64) -> Frame {
        Frame {
            inner: Point::new(x, y),
            outer: Point::new(x, y),
            width,
            scale,
        }
    }

    fn area(x: i32, y: i32, width: u32, height: u32) -> WorkArea {
        WorkArea {
            position: Point::new(x, y),
            size: PhysicalSize::new(width, height),
        }
    }

    fn motion(gesture: u64, sequence: u32, phase: Phase) -> DragDelta {
        DragDelta {
            gesture,
            sequence,
            phase,
            x: 8.,
            y: -4.,
            anchor_x: 0.5,
            anchor_y: 23.,
        }
    }

    #[test]
    fn legacy_drag_moves_the_window_without_reusing_current_mouse_input() {
        let start = frame(-200, 4, 1650, 1.5);
        let delta = motion(1, 1, Phase::Move);
        let pointer = start.pointer(&delta).unwrap();
        assert_eq!(
            start.destination(pointer, &delta, &area(-1920, -1080, 3840, 2160)),
            Some(Point::new(-188, -2))
        );
        assert!(frame(i32::MAX, 4, 1650, 1.5).pointer(&delta).is_none());
    }

    #[test]
    fn restore_uses_the_maximized_press_instead_of_the_old_normal_position() {
        let maximized = frame(0, 0, 2560, 1.);
        let restored = frame(100, 374, 1100, 1.);
        let work = area(0, 0, 2560, 1400);
        let mut state = Gesture::default();
        let mut delta = motion(1, 1, Phase::Move);
        delta.x = 0.;
        delta.y = 5.;
        assert!(state.admit(&delta));
        let origin = state.origin(&delta, maximized).unwrap();
        let pointer = origin.pointer(&delta).unwrap();
        assert_eq!(
            restored.destination(pointer, &delta, &work),
            Some(Point::new(730, 5))
        );
        delta.phase = Phase::End;
        delta.sequence += 1;
        delta.y = 1320.;
        assert!(state.admit(&delta));
        let origin = state.origin(&delta, restored).unwrap();
        let pointer = origin.pointer(&delta).unwrap();
        assert_eq!(
            restored.destination(pointer, &delta, &work),
            Some(Point::new(730, 1320))
        );
    }

    #[test]
    fn restored_anchor_and_work_area_allow_negative_coordinates_and_mixed_dpi() {
        let start = frame(-2560, -200, 2560, 1.5);
        let restored = frame(300, 200, 1200, 1.);
        let work = area(-2560, -160, 2560, 1400);
        let mut delta = motion(3, 2, Phase::End);
        delta.anchor_x = 0.25;
        delta.y = 80.;
        let pointer = start.pointer(&delta).unwrap();
        assert_eq!(pointer, Point::new(-1908, -45));
        assert_eq!(
            restored.destination(pointer, &delta, &work),
            Some(Point::new(-2208, -68))
        );
        for (x, y) in [(-8000, -5000), (8000, 5000)] {
            let target = restored
                .destination(Point::new(x, y), &delta, &work)
                .unwrap();
            assert!(target.x + 1200 >= -2560 + 600 && target.x <= -600);
            assert!((-160..=1194).contains(&target.y));
        }
    }

    #[test]
    fn a_single_release_across_displays_reanchors_after_windows_resizes_the_frame() {
        let maximized = frame(0, 0, 2560, 1.);
        let restored = frame(100, 374, 1100, 1.);
        let work = area(-2560, -200, 2560, 1400);
        let mut end = motion(1, 2, Phase::End);
        end.x = -2340.;
        end.y = 100.;
        let pointer = maximized.pointer(&end).unwrap();
        let mut positions = vec![];
        restored
            .place(pointer, &end, &work, |target| {
                positions.push(target);
                // Moving into the secondary monitor triggers WM_DPICHANGED.
                Ok(Some(frame(target.x, target.y, 1650, 1.5)))
            })
            .unwrap();
        assert_eq!(positions, [Point::new(-1610, 100), Point::new(-1885, 88)]);
    }

    #[test]
    fn a_late_move_cannot_override_end_cancel_or_a_new_gesture() {
        let mut state = Gesture::default();
        let mut apply = |id, seq, phase| state.admit(&motion(id, seq, phase));
        // Terminal updates can overtake the first packet.
        assert!(apply(1, 2, Phase::End));
        assert!(!apply(1, 1, Phase::Move));
        assert!(!apply(1, 2, Phase::End));
        assert!(!apply(2, 3, Phase::Cancel));
        assert!(!apply(2, 1, Phase::Move));
        assert!(apply(3, 2, Phase::Move));
        assert!(!apply(3, 1, Phase::Move));
        assert!(apply(4, 1, Phase::Move));
        assert!(!apply(3, 3, Phase::End));
        assert!(!apply(4, 2, Phase::Cancel));
        assert!(!apply(4, 3, Phase::Move));
    }

    #[test]
    fn a_new_window_command_retires_queued_moves_and_late_releases() {
        let state = DragState::default();
        let queued = motion(1, 1, Phase::Move);
        assert!(state.latest().admit(&queued));
        // A system maximize, restore or close was accepted before the UI
        // thread had a chance to run the queued motion.
        state.interrupt();
        assert!(!state.latest().current(&queued));
        assert!(!state.latest().admit(&motion(1, 2, Phase::End)));

        let fresh = motion(2, 1, Phase::Move);
        assert!(state.latest().admit(&fresh));
        assert!(!state.latest().admit(&motion(1, 3, Phase::Cancel)));
        assert!(state.latest().current(&fresh));
        assert!(!state.latest().admit(&motion(2, 2, Phase::Cancel)));
        assert!(!state.latest().current(&fresh));
    }
}
