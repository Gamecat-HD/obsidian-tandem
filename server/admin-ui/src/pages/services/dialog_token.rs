//! Dialog „Token für …“: der nur einmal sichtbare Token mit
//! Kopier-Knöpfen und curl-Beispiel — JS `tokenDialog` (app.js 2308-2324).
use lumivy::{signal, view, Signal};

use crate::core::clipboard::copy_text_in;
use crate::core::dom;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};

/// JS `tokenDialog(who, token, space)` (app.js 2308). Zeigt den Token
/// einmalig an; `space` kommt in die Beispiel-URL (`<vault>`, wenn `None`).
/// Das JS-Ergebnis (`true` über „Fertig“) wird von den Aufrufern ignoriert,
/// daher hier kein Rückgabewert.
pub async fn token_dialog(who: &str, token: &str, space: Option<&str>) {
    // Herkunft wie JS `location.origin`; Fehler -> leerer String.
    let origin = match crate::core::dom::window().location().origin() {
        Ok(o) => o,
        Err(_) => String::new(),
    };
    // JS `space || '<vault>'`: auch ein leerer String fällt zurück.
    let space_part = space.filter(|s| !s.is_empty()).unwrap_or("<vault>");
    let curl = format!(
        r#"curl -H "Authorization: Bearer {token}" {origin}/api/files/{space_part}"#
    );

    let body = view! {
        <p class="warn-note">"Der Token ist nur jetzt sichtbar. Jetzt kopieren und im Dienst hinterlegen."</p>
        <div class="code-big token">{token.to_string()}</div>
        <div class="field">
            <span class="label">"Beispiel"</span>
            <div class="cmd"><code>{curl.clone()}</code></div>
        </div>
    };

    let example_label = signal("Beispiel kopieren".to_string());
    let curl_button = curl.clone();
    let example_button = DialogButton::new("Beispiel kopieren", None, Kind::Tonal)
        .left()
        .label_sig(example_label)
        .on_click(move |ctl| {
            let curl = curl_button.clone();
            Box::pin(async move {
                copy_with_feedback(&ctl, "Beispiel kopieren", example_label, &curl).await;
            })
        });
    let token_label = signal("Token kopieren".to_string());
    let token_button_text = token.to_string();
    let token_button = DialogButton::new("Token kopieren", None, Kind::Tonal)
        .label_sig(token_label)
        .on_click(move |ctl| {
            let text = token_button_text.clone();
            Box::pin(async move {
                copy_with_feedback(&ctl, "Token kopieren", token_label, &text).await;
            })
        });
    let done_button =
        DialogButton::new("Fertig", Some("true"), Kind::Filled).default_btn();

    let mut spec = DialogSpec::new(
        &format!("Token für {who}"),
        body,
        vec![example_button, token_button, done_button],
    );
    spec.wide = true;
    // Rückgabewert („true“ über „Fertig“) wird nicht ausgewiesen (Signatur).
    let _ = open_dialog(spec).await;
}

/// Kopieren mit Rückmeldung am Dialogknopf („Kopiert“/„Nicht möglich“, 1,6 s)
/// wie JS `copyText(text, btn)`; der Dialog bleibt dabei offen.
async fn copy_with_feedback(
    ctl: &DialogCtl,
    label: &str,
    label_sig: Signal<String>,
    text: &str,
) {
    // Rückfall-Textarea in den eigenen Dialog hängen (JS `btn.closest('dialog')`),
    // nicht in den body — der ist unter einem modalen Dialog inert.
    let dlg = ctl.element();
    let host: Option<&web_sys::Element> = dlg.as_ref().map(|d| -> &web_sys::Element { &**d });
    let ok = copy_text_in(text, host).await;
    label_sig.set(if ok { "Kopiert" } else { "Nicht möglich" }.to_string());
    let original = label.to_string();
    dom::set_timeout(1600, move || {
        label_sig.set(original.clone());
    })
    .forget();
}
