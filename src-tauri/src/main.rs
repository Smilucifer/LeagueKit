#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let Some(_instance_guard) = leaguekit_lib::single_instance::acquire_or_focus_existing() else {
        return;
    };
    leaguekit_lib::run();
}
