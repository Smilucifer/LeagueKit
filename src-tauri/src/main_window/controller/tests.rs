use super::*;

fn start(controller: &mut Controller, tick: u64, now: Instant) -> usize {
    let Effect::Probe { ticket, deadline } = controller.apply(Input::Close(tick), now) else {
        panic!("close did not request a tray probe")
    };
    assert_eq!(deadline, now + CLOSE_TIMEOUT);
    ticket
}

#[test]
fn tray_and_close_use_input_order_even_when_callbacks_arrive_backwards() {
    let t = Instant::now();
    for late_first in [false, true] {
        let mut state = Controller::default();
        if late_first {
            assert_eq!(state.apply(Input::Restore(100), t), Effect::Show);
        }
        let ticket = start(&mut state, 200, t);
        if !late_first {
            assert_eq!(state.apply(Input::Restore(100), t), Effect::Ignore);
        }
        assert_eq!(state.finish(ticket, true, t), Effect::Hide);

        let mut state = Controller::default();
        if late_first {
            assert_eq!(state.apply(Input::Restore(200), t), Effect::Show);
            assert_eq!(state.apply(Input::Close(100), t), Effect::Ignore);
        } else {
            let ticket = start(&mut state, 100, t);
            assert_eq!(state.apply(Input::Restore(200), t), Effect::Show);
            assert_eq!(state.finish(ticket, true, t), Effect::Ignore);
        }
    }
}

#[test]
fn a_late_tray_click_cannot_reopen_after_the_close_timed_out() {
    let now = Instant::now();
    let mut state = Controller::default();
    let ticket = start(&mut state, 200, now);
    assert_eq!(
        state.finish(ticket, false, now + CLOSE_TIMEOUT),
        Effect::Minimize
    );
    assert_eq!(
        state.apply(Input::Restore(100), now + CLOSE_TIMEOUT),
        Effect::Ignore
    );
    assert_eq!(
        state.apply(Input::Restore(400), now + CLOSE_TIMEOUT),
        Effect::Show
    );
}

#[test]
fn only_a_timely_registration_can_authorize_hiding() {
    let now = Instant::now();
    for ms in [0, 119, 120, 751] {
        let mut state = Controller::default();
        let ticket = start(&mut state, 100, now);
        let effect = state.finish(ticket, true, now + Duration::from_millis(ms));
        assert_eq!(
            effect,
            if ms < 120 {
                Effect::Hide
            } else {
                Effect::Minimize
            }
        );
        assert_eq!(
            state.finish(ticket, false, now + CLOSE_TIMEOUT),
            Effect::Ignore
        );
    }
}

#[test]
fn repeated_close_keeps_the_deadline_and_updates_order() {
    let mut state = Controller::default();
    let t = Instant::now();
    let ticket = start(&mut state, 10, t);
    assert_eq!(
        state.apply(Input::Close(110), t + Duration::from_millis(100)),
        Effect::Ignore
    );
    assert_eq!(
        state.apply(Input::Restore(70), t + Duration::from_millis(101)),
        Effect::Ignore
    );
    assert_eq!(
        state.apply(Input::Close(135), t + Duration::from_millis(125)),
        Effect::Minimize
    );
    assert_eq!(
        state.finish(ticket, true, t + Duration::from_millis(150)),
        Effect::Ignore
    );
}

#[test]
fn system_restore_cancels_timeouts_and_old_results_cannot_finish_a_new_close() {
    let t = Instant::now();
    let mut state = Controller::default();
    let first = start(&mut state, 5, t);
    assert_eq!(state.apply(Input::System(6), t), Effect::Pass);
    let second = start(&mut state, 7, t);
    assert_ne!(first, second);
    assert_eq!(state.finish(first, false, t), Effect::Ignore);
    assert_eq!(state.finish(first, true, t), Effect::Ignore);
    assert_eq!(state.finish(second, true, t), Effect::Hide);
    assert_eq!(state.finish(second, false, t), Effect::Ignore);
}

#[test]
fn startup_never_overrides_a_user_action_and_can_retry_a_failed_show() {
    let mut state = Controller::default();
    let t = Instant::now();
    assert_eq!(state.apply(Input::Startup, t), Effect::Show);
    assert_eq!(state.apply(Input::Startup, t), Effect::Ignore);
    state.startup_failed();
    assert_eq!(state.apply(Input::Startup, t), Effect::Show);
    start(&mut state, 0, t);
    state.startup_failed();
    assert_eq!(state.apply(Input::Startup, t), Effect::Ignore);
}

#[test]
fn equal_win32_ticks_respect_the_order_of_delivery() {
    let mut state = Controller::default();
    let t = Instant::now();
    let first = start(&mut state, 9, t);
    assert_eq!(state.apply(Input::Restore(9), t), Effect::Show);
    assert_eq!(state.finish(first, false, t), Effect::Ignore);
    start(&mut state, 9, t);
}
