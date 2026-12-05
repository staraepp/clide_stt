//! Linux delivers text through the desktop clipboard. The user chooses where to paste.

use crate::dictation::machine::InsertionMethod;

pub mod focus {
    #[derive(Clone, Debug, Default, serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct FocusTarget {
        pub app_name: Option<String>,
        pub bundle_id: Option<String>,
        #[serde(skip)]
        pub pid: Option<i32>,
    }

    impl FocusTarget {
        pub fn label(&self) -> &str {
            self.app_name.as_deref().unwrap_or("Unknown")
        }

        pub fn is_clide(&self) -> bool {
            self.bundle_id.as_deref() == Some("com.staraep.clide")
        }
    }

    pub fn frontmost() -> FocusTarget {
        FocusTarget::default()
    }
}

pub use focus::FocusTarget;

pub mod ax {
    pub fn is_process_trusted() -> bool {
        false
    }
}

pub mod clipboard {
    use std::sync::Mutex;

    // Retain ownership of the X11 clipboard after the write returns.
    static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

    pub fn set_text(text: &str) -> bool {
        let mut slot = CLIPBOARD.lock().unwrap_or_else(|error| error.into_inner());
        let result = (|| {
            if slot.is_none() {
                *slot = Some(arboard::Clipboard::new()?);
            }
            slot.as_mut().expect("clipboard initialized").set_text(text)
        })();
        if let Err(error) = result {
            tracing::warn!(%error, "desktop clipboard unavailable");
            return false;
        }
        true
    }
}

#[derive(Debug)]
pub struct InsertionFailure {
    pub message: String,
    pub on_clipboard: bool,
}

pub fn insert(text: &str, _target: &FocusTarget) -> Result<InsertionMethod, InsertionFailure> {
    if !text.is_empty() && clipboard::set_text(text) {
        Ok(InsertionMethod::Clipboard)
    } else {
        Err(InsertionFailure {
            message: "Clide could not copy the transcript. You can recover the text from history."
                .into(),
            on_clipboard: false,
        })
    }
}
