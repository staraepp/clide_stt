//! Clide — on-device desktop dictation.
//!
//! Rust owns everything native: the microphone, the global shortcut, provider
//! requests, the Accessibility integration, and persistence.
//! React owns presentation and nothing else.

pub mod api;
pub mod audio;
pub mod commands;
pub mod context;
pub mod database;
pub mod dictation;
pub mod hud;
#[cfg(target_os = "macos")]
pub mod insertion;
#[cfg(target_os = "windows")]
#[path = "insertion/windows.rs"]
pub mod insertion;
#[cfg(target_os = "linux")]
#[path = "insertion/linux.rs"]
pub mod insertion;
pub mod logging;
pub mod models;
#[cfg(target_os = "macos")]
pub mod permissions;
#[cfg(target_os = "windows")]
#[path = "permissions/windows.rs"]
pub mod permissions;
#[cfg(target_os = "linux")]
#[path = "permissions/linux.rs"]
pub mod permissions;
pub mod processing;
pub mod providers;
pub mod refine;
pub mod settings;
pub mod shortcuts;
pub mod state;
pub mod tray;

use std::time::Duration;

use tauri::{AppHandle, Listener, Manager};

use audio::Recorder;
use database::Database;
use models::ModelStore;
use providers::ProviderRegistry;
use state::AppState;

/// How often expired temporary audio is swept up.
const AUDIO_REAPER_INTERVAL: Duration = Duration::from_secs(30);

/// Model downloads get their own client, and deliberately **no total
/// timeout**.
///
/// `reqwest`'s `timeout` covers the whole request *including reading the
/// body*, so a 90-second cap kills any download longer than 90 seconds — which
/// is every model in the catalogue. The symptom is an opaque
/// "error decoding response body" partway through.
///
/// A stalled connection is still caught, by these two instead: the host has to
/// answer, and once streaming, bytes have to keep arriving.
const DOWNLOAD_CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const DOWNLOAD_READ_TIMEOUT: Duration = Duration::from_secs(60);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // whisper.cpp debug diagnostics include recognized tokens. Keep them out of stdout.
    whisper_rs::install_logging_hooks();
    logging::init();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "clide starting");

    let builder = tauri::Builder::default().plugin(tauri_plugin_updater::Builder::new().build());
    let use_native_shortcut = {
        #[cfg(target_os = "linux")]
        { !shortcuts::portal::is_wayland() }
        #[cfg(not(target_os = "linux"))]
        { true }
    };
    let builder = if use_native_shortcut {
        builder.plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    shortcuts::on_shortcut(app, event.state());
                })
                .build(),
        )
    } else {
        builder
    };

    builder
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            commands::dictation::start_dictation,
            commands::dictation::stop_dictation,
            commands::dictation::cancel_dictation,
            commands::dictation::retry_dictation,
            commands::dictation::dismiss_dictation,
            commands::dictation::get_dictation_state,
            commands::dictation::test_insertion,
            commands::permissions::get_permissions,
            commands::permissions::request_microphone_permission,
            commands::permissions::request_speech_permission,
            commands::permissions::request_accessibility_permission,
            commands::permissions::repair_accessibility_permission,
            commands::permissions::open_accessibility_settings,
            commands::permissions::open_microphone_settings,
            commands::providers::list_providers,
            commands::providers::get_provider_status,
            commands::providers::select_provider,
            commands::history::get_history,
            commands::history::search_history,
            commands::history::get_usage,
            commands::models::list_models,
            commands::models::get_models_page,
            commands::models::download_model,
            commands::models::remove_model,
            commands::history::delete_transcript,
            commands::history::get_source_apps,
            commands::history::copy_text,
            commands::settings::get_settings,
            commands::settings::get_system_status,
            commands::settings::set_shortcut,
            commands::settings::configure_desktop_shortcut,
            commands::settings::set_dictation_behavior,
            commands::settings::set_processing_mode,
            commands::settings::set_visual_intensity,
            commands::settings::set_fallback_policy,
            commands::settings::list_refiners,
            commands::settings::set_refine_engine_enabled,
            commands::settings::set_spoken_punctuation,
            commands::settings::set_technical_vocabulary,
            commands::settings::set_refine_model,
            commands::settings::set_format_technical_terms,
            commands::settings::set_live_typing,
            commands::settings::set_lower_audio_while_dictating,
            commands::settings::set_dictionary_auto_learn,
            commands::dictionary::get_dictionary,
            commands::dictionary::add_dictionary_word,
            commands::dictionary::remove_dictionary_word,
            commands::dictionary::clear_learned_words,
            commands::settings::set_local_api_enabled,
            commands::settings::set_local_api_port,
            commands::settings::set_local_api_origins,
            commands::settings::set_local_api_endpoints,
            commands::settings::get_local_api_status,
            commands::settings::get_local_api_token,
            commands::settings::regenerate_local_api_token,
            commands::dictation::begin_transcript_drag,
            commands::settings::set_refine_style,
            commands::settings::get_about,
            commands::settings::set_language,
            commands::settings::complete_onboarding,
            commands::settings::reset_onboarding,
            commands::updates::check_for_updates,
            commands::updates::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("clide failed to start")
        .run(|app, event| {
            #[cfg(target_os = "linux")]
            if let tauri::RunEvent::WindowEvent {
                label,
                event: tauri::WindowEvent::CloseRequested { .. },
                ..
            } = &event
            {
                if label == "main" {
                    app.exit(0);
                }
            }

            if let tauri::RunEvent::Exit = event {
                // Free the loaded speech model before the process tears down
                // its GPU state around it; see `TranscriptionProvider::unload`.
                api::shutdown(app);
                if let Some(state) = app.try_state::<AppState>() {
                    state.recorder.set_tap(None);
                    state.capture_transcription.lock().unwrap_or_else(|e| e.into_inner()).take();
                    state.providers.unload_all();
                }
            }
        });
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();

    let data_dir = handle.path().app_data_dir()?;
    let cache_dir = handle.path().app_cache_dir()?;
    std::fs::create_dir_all(&data_dir)?;

    // Temporary dictation audio lives in the cache directory: it is by
    // definition disposable, and macOS is free to reclaim it.
    let clip_dir = cache_dir.join("dictation-audio");

    let database = Database::open(&data_dir.join("clide.sqlite3"))?;
    let recorder = Recorder::spawn(clip_dir);
    let downloads = reqwest::Client::builder()
        .connect_timeout(DOWNLOAD_CONNECT_TIMEOUT)
        .read_timeout(DOWNLOAD_READ_TIMEOUT)
        .user_agent(concat!("Clide/", env!("CARGO_PKG_VERSION")))
        .build()?;

    handle.manage(AppState::new(
        database,
        ModelStore::new(&data_dir),
        downloads,
        recorder,
        ProviderRegistry::new(ModelStore::new(&data_dir)),
    ));

    // Create the windows only after the state is managed.
    //
    // Tauri creates windows from `tauri.conf.json` *before* the setup hook
    // runs. The webview can finish loading and invoke a command while that
    // hook is still opening the database — the command then calls
    // `state::<AppState>()` before `manage()`, which panics. Release builds
    // abort on panic, so the app dies at launch with no useful log line.
    // The window configs set `create: false`; this is where they are built.
    for window_config in &app.config().app.windows {
        if !window_config.create {
            let _window =
                tauri::WebviewWindowBuilder::from_config(app.handle(), window_config)?.build()?;
            #[cfg(target_os = "linux")]
            if _window.label() == hud::LABEL {
                hud::configure_linux(&_window);
            }
        }
    }

    // Load the chosen speech model now, in the background, so the first
    // dictation does not pay for it.
    {
        let state = handle.state::<AppState>();
        let settings = state.settings();
        state
            .providers
            .warm_up_in_background(&settings.provider_id, &settings.model_id);
    }

    // Start the local API if the user has switched it on.
    api::apply(&handle);

    // Register the configured shortcut. A failure here is reported through
    // system status rather than being fatal: the app is still usable, and the
    // System card explains that the shortcut is inactive.
    setup_shortcut(&handle);

    if let Err(error) = tray::build(&handle) {
        tracing::warn!(?error, "could not create the menu-bar item");
    }

    mirror_state_to_tray(&handle);
    spawn_audio_reaper(handle.clone());

    Ok(())
}

fn setup_shortcut(app: &AppHandle) {
    let settings = app.state::<AppState>().settings();
    #[cfg(target_os = "linux")]
    if shortcuts::portal::is_wayland() {
        if shortcuts::hyprland::active_desktop() {
            shortcuts::hyprland::setup(app);
            return;
        }
        app.manage(shortcuts::portal::PortalShortcut::default());
        if settings.onboarding_complete {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = shortcuts::portal::register(&app, false).await {
                    tracing::warn!(%error, "the global shortcut is not active");
                }
            });
        }
        return;
    }

    if let Err(error) = shortcuts::register(app, &settings.shortcut) {
        tracing::warn!(%error, "the global shortcut is not active");
    }
}

/// Keep the menu-bar tooltip in step with the dictation state.
fn mirror_state_to_tray(app: &AppHandle) {
    let handle = app.clone();
    app.listen(dictation::events::STATE, move |event| {
        if let Ok(state) = serde_json::from_str::<dictation::DictationState>(event.payload()) {
            tray::update_status(&handle, &state);
        }
    });
}

/// Delete temporary audio whose recovery window has passed.
///
/// The pipeline already deletes audio the moment a transaction resolves; this
/// covers the case where a failure is left on screen and never acknowledged.
fn spawn_audio_reaper(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(AUDIO_REAPER_INTERVAL).await;

            let state = app.state::<AppState>();
            if state.session.expire_stale_audio() {
                tracing::info!("temporary audio expired and was deleted");

                // A failure that offered Retry can no longer honour it.
                if let dictation::DictationState::TranscriptionFailed { message, .. } =
                    state.session.state()
                {
                    let next = state.session.apply(
                        dictation::machine::DictationInput::transcription_failure(message, false),
                    );
                    if let Ok(next) = next {
                        dictation::events::emit_state(&app, &next);
                    }
                }
            }
        }
    });
}
