#[cfg(target_os = "android")]
pub mod android;
// phone updates from GitHub releases (pure part; tested on desktop too)
#[cfg(any(mobile, test))]
pub mod apkupdate;
// start at sign-in
#[cfg(desktop)]
pub mod autostart;
pub mod backup;
pub mod carbrowse;
pub mod import;
pub mod loudness;
pub mod lyrics;
pub mod media;
// desktop windows, tray and updater; phones get stand-ins with the same names
#[cfg(desktop)]
pub mod mini;
#[cfg(mobile)]
#[path = "mobile/mini.rs"]
pub mod mini;
pub mod naming;
pub mod netcover;
pub mod mancover;
pub mod commands;
pub mod cover;
pub mod cue;
pub mod db;
pub mod derive;
pub mod dups;
pub mod ffmpeg;
pub mod player;
pub mod recap;
pub mod rename;
pub mod resume;
pub mod scan;
pub mod state;
pub mod tags;
pub mod text;
pub mod titlebar;
#[cfg(desktop)]
pub mod tray;
#[cfg(mobile)]
#[path = "mobile/tray.rs"]
pub mod tray;
pub mod uiota;
#[cfg(desktop)]
pub mod update;
#[cfg(desktop)]
pub mod zoom;
#[cfg(mobile)]
#[path = "mobile/update.rs"]
pub mod update;

use tauri::Manager;

pub(crate) fn data_dir(app: &tauri::AppHandle) -> tauri::Result<std::path::PathBuf> {
    let dir = app.path().data_dir()?.join("Linger");
    // debug builds can run on a copy of the data, next to a real Linger
    #[cfg(debug_assertions)]
    let dir = std::env::var_os("LINGER_DATA_DIR").map_or(dir, std::path::PathBuf::from);
    Ok(dir)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // must be the first plugin: a second launch only wakes the running app
    #[cfg(desktop)]
    let builder = builder
        .plugin(tauri_plugin_single_instance::init(|app, _, _| tray::show(app)))
        .plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(target_os = "android")]
    let builder = builder.plugin(android::plugin());
    let mut context = tauri::generate_context!();
    uiota::install(&mut context);
    #[cfg(desktop)]
    autostart::prepare(&mut context);
    builder
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window, ev| {
            tray::on_window_event(window, ev);
            #[cfg(desktop)]
            zoom::on_window_event(window, ev);
        })
        .register_asynchronous_uri_scheme_protocol("cover", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn_blocking(move || {
                let res = match cover::respond(&app, &path) {
                    Some(body) => tauri::http::Response::builder()
                        .status(200)
                        .header("Content-Type", "image/jpeg")
                        .header("Cache-Control", "max-age=31536000, immutable")
                        .body(body),
                    // no cover yet (or its folder is offline): let the webview ask again later
                    None => tauri::http::Response::builder()
                        .status(404)
                        .header("Cache-Control", "no-store")
                        .body(Vec::new()),
                };
                responder.respond(res.unwrap_or_else(|_| tauri::http::Response::new(Vec::new())));
            });
        })
        .setup(|app| {
            let data_dir = data_dir(app.handle())?;
            std::fs::create_dir_all(&data_dir)?;
            let db = db::Db::open(&data_dir.join("linger.db"))?;
            // thumbnails of the old `{file_id}.jpg` scheme may belong to another song now
            cover::purge_legacy(&data_dir);
            // all roots start optimistic (online); probing + scanning run in the background
            app.manage(state::AppState::new(db, data_dir));
            app.manage(update::UpdateState::default());
            commands::player::init(app.handle());
            resume::init(app.handle());
            loudness::init(app.handle());
            netcover::init(app.handle());
            backup::init(app.handle());
            media::init(app.handle());
            #[cfg(desktop)]
            zoom::init(app.handle());
            let tray = tray::init(app.handle());
            if let Err(e) = &tray {
                eprintln!("linger: cannot create tray icon: {e}");
            }
            #[cfg(desktop)]
            autostart::init(app.handle(), tray.is_ok());
            uiota::init(app.handle());
            commands::library::spawn_scan(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::app::set_app_title,
            commands::app::open_link,
            commands::app::take_installer_language,
            tray::window_settings,
            #[cfg(desktop)]
            autostart::autostart_get,
            #[cfg(desktop)]
            autostart::autostart_set,
            loudness::sound_settings,
            loudness::sound_set_normalize,
            update::update_settings,
            update::update_set_auto,
            update::update_check,
            update::update_download,
            update::update_cancel,
            update::update_install,
            uiota::ui_ready,
            uiota::ui_state,
            uiota::ui_apply,
            commands::library::open_root,
            tray::window_set_close_to_tray,
            commands::library::get_library,
            commands::library::set_songs_hidden,
            commands::library::set_merge_duplicates,
            commands::library::dup_keep,
            commands::library::dup_split,
            commands::library::add_roots,
            commands::library::remove_root,
            commands::library::start_scan,
            commands::library::excluded_folders,
            commands::library::set_excluded_folders,
            commands::library::swap_title_artist,
            commands::player::player_crossfade,
            commands::player::player_set_crossfade,
            commands::player::player_play_list,
            commands::player::player_toggle,
            commands::player::player_next,
            commands::player::player_prev,
            commands::player::player_seek,
            commands::player::player_set_volume,
            commands::player::player_set_shuffle,
            commands::player::player_set_repeat,
            commands::player::player_state,
            commands::player::player_queue,
            commands::player::player_queue_add,
            commands::player::player_queue_remove,
            commands::player::player_queue_move,
            commands::player::player_queue_jump,
            commands::player::player_queue_clear,
            commands::playlists::get_playlists,
            commands::playlists::get_playlist,
            commands::playlists::get_favorites,
            commands::playlists::create_playlist,
            commands::playlists::rename_playlist,
            commands::playlists::delete_playlist,
            commands::playlists::playlist_add,
            commands::playlists::playlist_remove,
            commands::playlists::playlist_move,
            commands::playlists::set_favorite,
            commands::playlists::get_saved,
            commands::playlists::get_memberships,
            commands::playlists::save_songs,
            commands::export::export_playlist,
            backup::backup_list,
            backup::backup_now,
            backup::backup_restore,
            backup::backup_open_folder,
            recap::recap_stats,
            mini::window_mini,
            titlebar::window_caption,
            rename::rename_preview,
            rename::rename_apply,
            rename::rename_last,
            rename::rename_undo,
            commands::import::import_spotify,
            commands::lyrics::lyrics_get,
            commands::lyrics::lyrics_search,
            commands::lyrics::lyrics_choose,
            commands::lyrics::lyrics_use_file,
            commands::lyrics::lyrics_set_offset,
            commands::lyrics::lyrics_settings,
            commands::lyrics::lyrics_set_settings,
            commands::lyrics::cover_color,
            commands::lyrics::cover_palette,
            netcover::cover_settings,
            netcover::cover_set_online,
            mancover::cover_search,
            mancover::cover_choose,
            mancover::cover_reset,
            #[cfg(target_os = "android")]
            android::android_music_access,
            #[cfg(target_os = "android")]
            android::android_insets,
            #[cfg(target_os = "android")]
            android::android_list_dirs,
            #[cfg(target_os = "android")]
            android::android_sleep_timer,
            #[cfg(target_os = "android")]
            android::android_system_bars,
        ])
        .build(context)
        .expect("error while starting Linger")
        .run(tray::on_run_event);
}
