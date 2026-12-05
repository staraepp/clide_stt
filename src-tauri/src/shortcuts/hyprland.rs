//! Hyprland's own shortcut protocol keeps the binding tied to the current process.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::ShortcutState;
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::wl_registry::WlRegistry,
    Connection, Dispatch, QueueHandle,
};

mod protocol {
    use wayland_client;
    pub mod __interfaces {
        wayland_scanner::generate_interfaces!(
            "resources/protocols/hyprland-global-shortcuts-v1.xml"
        );
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("resources/protocols/hyprland-global-shortcuts-v1.xml");
}

use protocol::{
    hyprland_global_shortcut_v1::{Event, HyprlandGlobalShortcutV1},
    hyprland_global_shortcuts_manager_v1::HyprlandGlobalShortcutsManagerV1,
};

const SHORTCUT_ID: &str = "dictation";
const BIND_DESCRIPTION: &str = "Clide dictation";

#[derive(Default)]
struct Connected(AtomicBool);

pub fn active_desktop() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
        desktop
            .split(':')
            .any(|part| part.eq_ignore_ascii_case("Hyprland"))
    })
}

pub fn setup(app: &AppHandle) {
    app.manage(Connected::default());
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(error) = listen(&app) {
            tracing::warn!(%error, "Hyprland global shortcut disconnected");
            app.state::<Connected>().0.store(false, Ordering::Release);
            super::portal::publish_status(&app, None);
        }
    });
}

pub fn check_binding(app: &AppHandle) -> Result<(), String> {
    let registered = app.state::<Connected>().0.load(Ordering::Acquire);
    let trigger = registered.then(|| configured_trigger(app)).flatten();
    let configured = trigger.is_some();
    super::portal::publish_status(app, trigger);
    if configured {
        Ok(())
    } else {
        Err(concat!(
            "Add a Hyprland global bind for com.staraep.clide:dictation. ",
            "Use “Clide dictation” as its description in Lua configurations, then check again."
        )
        .into())
    }
}

fn listen(app: &AppHandle) -> anyhow::Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Listener>(&connection)?;
    let handle = queue.handle();
    let manager: HyprlandGlobalShortcutsManagerV1 = globals.bind(&handle, 1..=1, ())?;
    let _shortcut = manager.register_shortcut(
        SHORTCUT_ID.into(),
        app.config().identifier.clone(),
        BIND_DESCRIPTION.into(),
        String::new(),
        &handle,
        (),
    );
    let mut listener = Listener {
        app: app.clone(),
        held: false,
    };
    queue.roundtrip(&mut listener)?;

    app.state::<Connected>().0.store(true, Ordering::Release);
    let _ = check_binding(app);
    loop {
        queue.blocking_dispatch(&mut listener)?;
    }
}

struct Listener {
    app: AppHandle,
    held: bool,
}

impl Dispatch<WlRegistry, GlobalListContents> for Listener {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Listener: ignore HyprlandGlobalShortcutsManagerV1);

impl Dispatch<HyprlandGlobalShortcutV1, ()> for Listener {
    fn event(
        state: &mut Self,
        _: &HyprlandGlobalShortcutV1,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            Event::Pressed { .. } if !state.held => {
                state.held = true;
                super::on_shortcut(&state.app, ShortcutState::Pressed);
            }
            Event::Released { .. } if state.held => {
                state.held = false;
                super::on_shortcut(&state.app, ShortcutState::Released);
            }
            _ => {}
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        if self.held {
            super::on_shortcut(&self.app, ShortcutState::Released);
        }
    }
}

/// The Wayland protocol carries key transitions. Hyprland's bind listing
/// identifies the configured keys. Lua bindings expose the description.
fn configured_trigger(app: &AppHandle) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Bind {
        dispatcher: String,
        arg: String,
        description: String,
        key: String,
        modmask: u32,
        submap: String,
    }

    let output = std::process::Command::new("hyprctl")
        .args(["-j", "binds"])
        .output()
        .ok()?;
    let binds: Vec<Bind> = serde_json::from_slice(&output.stdout).ok()?;
    let action = format!("{}:{SHORTCUT_ID}", app.config().identifier);
    let bind = binds.iter().find(|bind| {
        bind.submap.is_empty()
            && !bind.key.is_empty()
            && ((bind.dispatcher == "global" && bind.arg == action)
                || (bind.dispatcher == "HL.Dispatcher(global)"
                    && bind.description == BIND_DESCRIPTION))
    })?;
    let mut keys = [(64, "Super"), (4, "Ctrl"), (8, "Alt"), (1, "Shift")]
        .into_iter()
        .filter_map(|(mask, label)| (bind.modmask & mask != 0).then_some(label))
        .collect::<Vec<_>>();
    keys.push(&bind.key);
    Some(keys.join("+"))
}
