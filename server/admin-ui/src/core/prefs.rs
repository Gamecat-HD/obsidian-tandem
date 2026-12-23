//! localStorage mit Präfix "tandem-admin." (readPref/writePref).

fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

pub fn read_pref(key: &str) -> Option<String> {
    let full = format!("tandem-admin.{key}");
    storage()?.get_item(&full).ok()?
}
pub fn write_pref(key: &str, value: &str) {
    // Fehler still schlucken (privater Modus o. ä.).
    if let Some(storage) = storage() {
        let full = format!("tandem-admin.{key}");
        let _ = storage.set_item(&full, value);
    }
}
