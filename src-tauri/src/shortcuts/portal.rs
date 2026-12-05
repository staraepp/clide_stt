//! Wayland global shortcuts are assigned by the desktop portal.

use std::sync::Arc;

use ashpd::{
    desktop::{
        global_shortcuts::{
            BindShortcutsOptions, ConfigureShortcutsOptions, GlobalShortcuts, NewShortcut, Shortcut,
        },
        CreateSessionOptions, Session,
    },
    zbus,
    zvariant::{self, serialized::Context, OwnedObjectPath, LE},
};
use futures_util::{pin_mut, StreamExt};
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::ShortcutState;
use tokio::sync::Mutex;

use crate::{dictation::events, state::AppState};

const SHORTCUT_ID: &str = "dictate";

#[derive(Default)]
pub struct PortalShortcut(Mutex<Option<Binding>>);

struct Binding {
    portal: GlobalShortcuts,
    session: Arc<Session<GlobalShortcuts>>,
}

pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("x11")
}

pub async fn register(app: &AppHandle, configure_existing: bool) -> Result<(), String> {
    let state = app.state::<PortalShortcut>();
    let mut binding = state.0.lock().await;
    let had_binding = binding.is_some();
    if binding.is_none() {
        *binding = Some(bind(app).await.map_err(|error| {
            tracing::warn!(%error, "could not bind Wayland shortcut");
            "The desktop did not assign a global shortcut. You can start dictation in Clide."
                .to_string()
        })?);
    }

    if configure_existing
        && (had_binding || app.state::<AppState>().registered_shortcut().is_none())
    {
        let binding = binding.as_ref().expect("portal session is bound");
        open_settings(binding).await?;
    }
    Ok(())
}

async fn open_settings(binding: &Binding) -> Result<(), String> {
    if binding.portal.version() >= 2 {
        binding
            .portal
            .configure_shortcuts(&binding.session, None, ConfigureShortcutsOptions::default())
            .await
            .map_err(|error| {
                tracing::warn!(%error, "could not open desktop shortcut settings");
                "Change the Clide shortcut in your desktop's keyboard settings.".to_string()
            })
    } else if is_desktop("KDE") {
        std::process::Command::new("kcmshell6")
            .arg("kcm_keys")
            .spawn()
            .map(drop)
            .map_err(|_| {
                "Change the Clide shortcut in System Settings → Keyboard → Shortcuts.".to_string()
            })
    } else {
        Err("Change the Clide shortcut in your desktop's keyboard settings.".to_string())
    }
}

async fn bind(app: &AppHandle) -> anyhow::Result<Binding> {
    let connection = zbus::Connection::session().await?;
    // A packaged desktop entry lets the portal retain the assignment across launches.
    let id = app.config().identifier.as_str().try_into()?;
    if let Err(error) = ashpd::register_host_app_with_connection(connection.clone(), id).await {
        tracing::debug!(%error, "could not register the Clide desktop ID with the portal");
    }
    let portal = GlobalShortcuts::with_connection(connection).await?;
    let session = Arc::new(
        portal
            .create_session(CreateSessionOptions::default())
            .await?,
    );
    let result = bind_session(app, &portal, &session).await;
    if let Err(error) = result {
        let _ = session.close().await;
        return Err(error);
    }

    Ok(Binding { portal, session })
}

async fn bind_session(
    app: &AppHandle,
    portal: &GlobalShortcuts,
    session: &Arc<Session<GlobalShortcuts>>,
) -> anyhow::Result<()> {
    // Session serializes as the same D-Bus object path carried by the signals.
    let encoded = zvariant::to_bytes(Context::new_dbus(LE, 0), session.as_ref())?;
    let (path, _): (OwnedObjectPath, _) = encoded.deserialize()?;
    let pressed = portal.receive_activated().await?;
    let released = portal.receive_deactivated().await?;
    let changed = portal.receive_shortcuts_changed().await?;

    let shortcut =
        NewShortcut::new(SHORTCUT_ID, "Dictate with Clide").preferred_trigger("ALT+period");
    let response = portal
        .bind_shortcuts(session, &[shortcut], None, BindShortcutsOptions::default())
        .await?
        .response()?;
    update_status(app, response.shortcuts());

    let app = app.clone();
    let session = Arc::clone(session);
    tauri::async_runtime::spawn(async move {
        let closed = async {
            if let Ok(stream) = session.receive_closed().await {
                pin_mut!(stream);
                stream.next().await;
            }
        };
        pin_mut!(pressed, released, changed, closed);
        let mut held = false;
        loop {
            tokio::select! {
                biased;
                event = pressed.next() => {
                    let Some(event) = event else { break };
                    if event.session_handle().as_str() == path.as_str()
                        && event.shortcut_id() == SHORTCUT_ID
                        && !held
                    {
                        held = true;
                        super::on_shortcut(&app, ShortcutState::Pressed);
                    }
                }
                event = released.next() => {
                    let Some(event) = event else { break };
                    if event.session_handle().as_str() == path.as_str()
                        && event.shortcut_id() == SHORTCUT_ID
                        && held
                    {
                        held = false;
                        super::on_shortcut(&app, ShortcutState::Released);
                    }
                }
                event = changed.next() => {
                    let Some(event) = event else { break };
                    if event.session_handle().as_str() == path.as_str() {
                        update_status(&app, event.shortcuts());
                    }
                }
                _ = &mut closed => break,
            }
        }

        if held {
            super::on_shortcut(&app, ShortcutState::Released);
        }
        let state = app.state::<PortalShortcut>();
        let mut binding = state.0.lock().await;
        *binding = None;
        update_status(&app, &[]);
    });
    Ok(())
}

fn update_status(app: &AppHandle, shortcuts: &[Shortcut]) {
    let trigger = shortcuts
        .iter()
        .find(|shortcut| shortcut.id() == SHORTCUT_ID)
        .map(Shortcut::trigger_description)
        .filter(|description| !description.is_empty())
        .map(str::to_owned);
    publish_status(app, trigger);
}

pub(super) fn publish_status(app: &AppHandle, trigger: Option<String>) {
    tracing::info!(?trigger, "Wayland shortcut assignment");
    app.state::<AppState>().set_registered_shortcut(trigger);
    events::emit_bare(app, events::SETTINGS_CHANGED);
}

fn is_desktop(name: &str) -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
        desktop
            .split(':')
            .any(|part| part.eq_ignore_ascii_case(name))
    })
}
