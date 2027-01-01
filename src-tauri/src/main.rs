#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if fluxiptv_lib::updater::wants_apply_update(&args) {
        fluxiptv_lib::updater::apply_pending_update_from_args(&args);
        return;
    }
    fluxiptv_lib::run()
}
