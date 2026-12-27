#![cfg_attr(windows, windows_subsystem = "windows")]

use ocri_core::Config;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    ocri_platform::init_process();
    ocri_platform::init_outside_click_monitor();
    let config = Config::load();
    log::info!("ocri starting, config={}", config.path().display());
    let auto_start = config.bool("auto_start", true);
    if let Err(e) = ocri_platform::set_auto_start(auto_start) {
        log::warn!("同步开机自启动设置失败：{}", e);
    }
    ocri_platform::init_tray();
    ocri_ui::run(config);
}
