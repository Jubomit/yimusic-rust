mod app;
mod bridge;
mod cache;
mod components;
mod desktop;
mod dom;
mod downloads;
mod engine;
mod eq;
mod icons;
mod local;
mod lyrics;
mod playlist_io;
mod playlists;
mod queue;
mod session;
mod state;
mod stats;
mod theme;
mod timeline;
mod toast;
mod tracklist;
mod userdata;
mod views;
mod youtube;

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let msg = info.to_string();
        web_sys::console::error_1(&msg.clone().into());
        dom::panic_screen(&msg);
    }));
    dioxus::launch(app::App);
}
