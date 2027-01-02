//! Tauri adapter: thin commands over the core crates. No business logic here.
//! This file only sets the app up and registers its commands; each feature's
//! commands are in its own module.

// Tauri commands must take their arguments by value.
#![allow(clippy::needless_pass_by_value)]

use std::sync::Arc;

use parallax_core::settings::AppTheme;
use parallax_library::Library;
use tauri::Manager;

mod about;
mod app_windows;
#[cfg(test)]
mod bindings;
mod blocking;
mod collections;
mod connected;
mod covers;
mod devices;
#[cfg(feature = "e2e")]
mod e2e;
mod error;
mod events;
mod export;
mod goodreads;
mod highlights;
mod imports;
mod kindle;
mod kindle_email;
mod library;
mod library_book;
mod menu;
mod metadata;
mod preferences;
mod progress;
mod reader;
mod reader_events;
#[cfg(feature = "e2e")]
mod reader_loose_csp;
mod reader_place;
mod reading;
mod search;
mod settings;
mod shared_library;
mod state;
mod theme;
mod transfers;
mod updates;
mod upkeep;
mod upscale;
mod watch;
#[cfg(windows)]
mod win_reader;
mod window_size;

use crate::shared_library::SharedLibrary;
use crate::state::AppState;
use crate::upscale::{Upscaler, find_upscale_models};
use crate::window_size::{WINDOW_STATE_FILE, size_first_window};

/// Gives `$make!` every command, so the handler and [`typed_commands`] share one
/// list.
macro_rules! every_command {
    ($($make:tt)+) => {
        $($make)+![
            app_windows::show_window,
            about::about_info,
            about::about_open_repository,
            devices::list_devices,
            kindle_email::kindle_email_settings,
            kindle_email::kindle_email_settings_set,
            kindle_email::kindle_email_send,
            library::library_list,
            library::library_book_detail,
            imports::library_import,
            imports::library_review,
            library::library_update,
            library::library_set_comic_kind,
            library::library_comic_spreads,
            library::library_remove,
            goodreads::goodreads_plan,
            goodreads::goodreads_import,
            goodreads::goodreads_matches,
            goodreads::goodreads_edit,
            goodreads::goodreads_insights,
            library::library_snapshots,
            library::library_restore,
            devices::device_backups,
            devices::device_restore,
            devices::books_on_device,
            devices::device_books,
            devices::remove_from_device,
            transfers::update_books,
            devices::tidy_device,
            devices::device_history,
            transfers::send_books,
            transfers::comic_transfer_estimate,
            transfers::import_from_device,
            imports::calibre_default_library,
            reading::reading_stats,
            upkeep::genres_plan,
            upkeep::genres_apply,
            imports::calibre_preview,
            imports::calibre_import,
            upkeep::library_duplicates,
            metadata::enhance_propose,
            metadata::open_metadata_source,
            devices::kobo_health,
            upkeep::library_check,
            upkeep::library_repair,
            upkeep::tune_up_start,
            upkeep::tune_up_save,
            highlights::annotations_list,
            highlights::annotations_export,
            highlights::highlights_list,
            highlights::highlights_export,
            highlights::book_highlights,
            devices::device_report,
            devices::clean_images,
            collections::merge_collections,
            reading::set_reading_status,
            reading::set_reading_layout,
            export::library_export,
            export::archive_settings,
            export::archive_use_settings,
            devices::kobo_firmware_check,
            watch::watch_folder_added,
            metadata::enhance_apply,
            settings::setting_get,
            settings::setting_set,
            settings::settings_all,
            settings::settings_reset,
            settings::backup_settings,
            settings::backup_settings_set,
            settings::backup_delete_all,
            settings::show_folder,
            settings::reader_settings_get,
            settings::reader_settings_set,
            menu::menu_state,
            updates::update_available,
            updates::update_install,
            updates::update_skip,
            menu::open_help,
            upkeep::device_duplicates,
            upkeep::dismiss_duplicates,
            collections::list_collections,
            collections::change_collections,
            collections::folder_groups,
            devices::reconcile_device,
            collections::rules_list,
            collections::rules_save,
            collections::rules_delete,
            collections::rules_preview,
            collections::rules_apply,
            devices::eject_device,
            covers::cover_search,
            covers::cover_set_url,
            covers::cover_set_file,
            covers::cover_reset,
            covers::cover_info,
            covers::cover_upscale_available,
            covers::cover_upscale_tiles,
            covers::cover_upscale_preview,
            covers::cover_upscale_apply,
            covers::cover_upscale_cancel,
            covers::cover_upscale_cancel_detailed,
            covers::cover_colors,
            reader::reader_open,
            reader::reader_book,
            reader::reader_entry,
            reader::reader_save_position,
            reader::reader_save_settings,
            reader::reader_highlights,
            reader::reader_save_highlight,
            reader::reader_delete_highlight,
            reader::reader_define,
            search::search_books,
            search::search_activity,
            search::search_pause,
            search::search_info,
            search::search_set_enabled
        ]
    };
}

/// The same commands with their types, for `bindings.rs`.
#[cfg(test)]
fn typed_commands() -> tauri_specta::Commands<tauri::Wry> {
    every_command!(tauri_specta::collect_commands)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[allow(unused_mut)]
    let mut context = tauri::generate_context!();
    #[cfg(feature = "e2e")]
    e2e::prepare(&mut context);
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        // Move the data before the window state plugin reads its saved layout.
        .plugin(
            tauri::plugin::Builder::<_, ()>::new("parallax-data")
                .setup(|_, _| {
                    parallax_core::app_data::migrate(&parallax_core::app_data::data_dir()?)?;
                    Ok(())
                })
                .build(),
        )
        // Reopens the window where and how big it was last time.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_filename(WINDOW_STATE_FILE)
                .with_denylist(&[&app_windows::WindowLabel::About.to_string()])
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        - tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .build(),
        )
        .setup(|app| {
            let data = parallax_core::app_data::data_dir()?;
            let library = Library::open(data.join("library"))?;
            // tauri.conf.json scopes covers to `$APPDATA`, which doesn't follow
            // PARALLAX_DATA_DIR, so allow the library actually in use.
            app.asset_protocol_scope()
                .allow_directory(data.join("library").join("books"), true)?;
            let previews = app.path().app_cache_dir()?.join("upscale-previews");
            let models = find_upscale_models(app.handle());
            app.manage(AppState {
                library: SharedLibrary::new(library),
                backup_root: data.join("device-backups"),
                upscaler: Arc::new(Upscaler::new(models, previews)),
                devices: Arc::default(),
            });
            app.manage(reader::OpenBooks::default());
            // On its own line, so the library is free again before windows change.
            let theme = AppTheme::saved(&app.state::<AppState>().library.lock());
            theme::apply(app.handle(), theme);
            app.manage(menu::MenuState::default());
            app.manage(updates::Pending::default());
            app.set_menu(menu::build(app.handle())?)?;
            app.on_menu_event(menu::on_event);
            #[cfg(feature = "e2e")]
            e2e::start(app);
            size_first_window(app)?;
            updates::start(app.handle());
            watch::start(app.handle())?;
            search::start(app.handle())?;
            Ok(())
        })
        .invoke_handler(every_command!(tauri::generate_handler))
        .on_window_event(|window, event| match event {
            tauri::WindowEvent::Focused(true) => menu::focused(window.app_handle(), window.label()),
            tauri::WindowEvent::Destroyed => menu::closed(window.app_handle(), window.label()),
            _ => {}
        })
        .build(context)
        .expect("error while building tauri application");

    #[cfg(target_os = "macos")]
    app.run(|app, event| {
        // The Dock icon brings the library back when only readers are open.
        if let tauri::RunEvent::Reopen { .. } = event {
            let _ = app_windows::show_library(app);
        }
    });
    #[cfg(not(target_os = "macos"))]
    app.run(|_, _| {});
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_command_is_declared_and_granted_to_its_window() {
        fn names(text: &str, open: &str, close: char) -> Vec<String> {
            let (_, rest) = text.split_once(open).unwrap();
            let (list, _) = rest.split_once(close).unwrap();
            list.split(',')
                .map(|name| name.trim().trim_matches('"'))
                .map(|name| name.rsplit("::").next().unwrap().to_string())
                .filter(|name| !name.is_empty())
                .collect()
        }
        fn granted(capability: &str) -> Vec<String> {
            let capability: serde_json::Value = serde_json::from_str(capability).unwrap();
            let permissions = capability["permissions"].as_array().unwrap();
            permissions
                .iter()
                .map(|p| p.as_str().unwrap().to_string())
                .collect()
        }

        let handled = names(include_str!("lib.rs"), "$($make)+![\n", ']');
        let declared = names(include_str!("../build.rs"), "&[&str] = &[\n", ']');
        assert_eq!(handled, declared, "build.rs differs from every_command!");

        let main = granted(include_str!("../capabilities/default.json"));
        let reader = granted(include_str!("../capabilities/reader.json"));
        let about = granted(include_str!("../capabilities/about.json"));
        assert_eq!(
            about,
            [
                "core:event:allow-listen",
                "allow-show-window",
                "allow-about-info",
                "allow-about-open-repository",
            ]
        );
        for command in handled {
            let permission = format!("allow-{}", command.replace('_', "-"));
            let grants = [&main, &reader, &about].map(|scope| scope.contains(&permission));
            let expected = match command.as_str() {
                "show_window" => [true, false, true],
                "about_info" | "about_open_repository" => [false, false, true],
                _ if reader.contains(&permission) => [false, true, false],
                _ => [true, false, false],
            };
            assert_eq!(grants, expected, "unexpected grants for {permission}");
        }
        // The comic viewer uses the same scoped commands for its raster
        // entries and bookmarks. Neither reader can reach other books.
        assert_eq!(
            reader,
            [
                "allow-reader-book",
                "allow-reader-entry",
                "allow-reader-save-position",
                "allow-reader-save-settings",
                "allow-reader-highlights",
                "allow-reader-save-highlight",
                "allow-reader-delete-highlight",
                "allow-reader-define",
            ]
        );
    }

    /// A stub handler, because the real commands run on the Wry runtime. The
    /// ACL it sits behind is the app's own.
    mod acl {
        use std::sync::atomic::{AtomicBool, Ordering};

        use serde_json::Value;
        use tauri::ipc::{CallbackFn, InvokeBody};
        use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder};
        use tauri::webview::InvokeRequest;
        use tauri::{WebviewUrl, WebviewWindowBuilder};

        static RAN: AtomicBool = AtomicBool::new(false);

        fn call(label: &str) -> Result<tauri::ipc::InvokeResponseBody, Value> {
            let app = mock_builder()
                .invoke_handler(|invoke| {
                    RAN.store(true, Ordering::SeqCst);
                    invoke.resolver.resolve(());
                    true
                })
                .build(tauri::generate_context!(test = true))
                .unwrap();
            let window = WebviewWindowBuilder::new(&app, label, WebviewUrl::default())
                .build()
                .unwrap();
            get_ipc_response(
                &window,
                InvokeRequest {
                    cmd: "device_restore".into(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    url: if cfg!(windows) {
                        "http://tauri.localhost"
                    } else {
                        "tauri://localhost"
                    }
                    .parse()
                    .unwrap(),
                    body: InvokeBody::default(),
                    headers: tauri::http::HeaderMap::default(),
                    invoke_key: INVOKE_KEY.to_string(),
                },
            )
        }

        #[test]
        fn only_the_main_window_reaches_device_commands() {
            let refused = call("reader-1").unwrap_err();
            assert!(refused.to_string().contains("not allowed"), "{refused}");
            assert!(!RAN.load(Ordering::SeqCst), "the command ran");

            assert!(call("main").is_ok());
            assert!(RAN.load(Ordering::SeqCst), "the command didn't run");
        }
    }
}
