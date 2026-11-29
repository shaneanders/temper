mod app;
mod practice;
mod render;
mod tag_editor;
mod ui;

use relm4::adw;
use relm4::gtk::prelude::*;

const APP_ID: &str = "io.github.shaneanders.Temper";

fn main() {
    let app = adw::Application::builder().application_id(APP_ID).build();
    // Starting Temper again brings the existing window forward instead of
    // opening a second one.
    app.connect_activate(|app| {
        if let Some(window) = app.active_window() {
            window.present();
        }
    });
    relm4::RelmApp::from_app(app).run::<app::App>(());
}
