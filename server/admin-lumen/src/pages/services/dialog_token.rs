//! Dialog „Token für …“: der nur einmal sichtbare Token mit
//! Kopier-Knöpfen und curl-Beispiel — JS `tokenDialog` (app.js 2308-2324).
use lumen::{el, fragment};
use wasm_bindgen::JsCast;
use web_sys::Element;

use crate::core::clipboard::copy_text_in;
use crate::ui::btn::Kind;
use crate::ui::dialog::{open_dialog, DialogButton, DialogCtl, DialogSpec};
use crate::ui::toast::{toast, ToastKind};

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

    let body = fragment(vec![
        el("p")
            .class("warn-note")
            .child("Der Token ist nur jetzt sichtbar. Jetzt kopieren und im Dienst hinterlegen.")
            .build(),
        el("div")
            .class("code-big token")
            .child(token.to_string())
            .build(),
        el("div")
            .class("field")
            .children(vec![
                el("span").class("label").child("Beispiel").build(),
                el("div")
                    .class("cmd")
                    .child(el("code").child(curl.clone()).build())
                    .build(),
            ])
            .build(),
    ]);

    let curl_button = curl.clone();
    let example_button = DialogButton::new("Beispiel kopieren", None, Kind::Tonal)
        .left()
        .on_click(move |ctl| {
            let curl = curl_button.clone();
            Box::pin(async move {
                copy_with_feedback(&ctl, &curl).await;
            })
        });
    let token_button_text = token.to_string();
    let token_button = DialogButton::new("Token kopieren", None, Kind::Tonal).on_click(
        move |ctl| {
            let text = token_button_text.clone();
            Box::pin(async move {
                copy_with_feedback(&ctl, &text).await;
            })
        },
    );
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

/// Kopieren mit Rückmeldung; der Dialog bleibt dabei offen (kein Schließen).
/// `busy_label` der Dialog-Knöpfe zeigt Text nur *während* der Aktion und
/// kann weder das ergebnisabhängige „Kopiert“/„Nicht möglich“ des JS-Knopfs
/// noch dessen 1,6-s-Anzeige nach dem Kopieren abbilden — daher Toast wie
/// im JS-Zweig von `copyText` ohne Knopf.
async fn copy_with_feedback(ctl: &DialogCtl, text: &str) {
    // Rückfall-Textarea in den eigenen Dialog hängen (JS `btn.closest('dialog')`),
    // nicht in den body — der ist unter einem modalen Dialog inert.
    let dlg = ctl.element().map(|d| d.unchecked_into::<Element>());
    if copy_text_in(text, dlg.as_ref()).await {
        toast("Kopiert", ToastKind::Ok);
    } else {
        toast(
            "Kopieren nicht möglich – bitte markieren und kopieren",
            ToastKind::Error,
        );
    }
}
