//! Tandem Admin auf Lumivy: Oberfläche in Rust/WASM.
//! Ansichten baut Lumivy; was Lumivy fehlt (weitere Events, SVG, fetch, Fokus),
//! liegt in `core` als App-Code. Lumivy selbst wird nicht verändert.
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
