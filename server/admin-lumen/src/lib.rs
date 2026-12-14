//! Tandem Admin auf Lumen: Port von `server/admin-ui/app.js` nach Rust/WASM.
//! Ansichten baut Lumen; was Lumen fehlt (weitere Events, SVG, fetch, Fokus),
//! liegt in `core` als App-Code. Lumen selbst wird nicht verändert.
#![allow(dead_code, unused_variables, unused_imports, clippy::all)]

pub mod app;
pub mod auth;
pub mod core;
pub mod pages;
pub mod router;
pub mod shared;
pub mod state;
pub mod ui;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    app::start();
}
