//! Async-Hilfen für den Browser-Event-Loop.
use std::future::Future;
use std::pin::Pin;

/// Boxed, nicht-`Send` Future (WASM ist single-threaded).
pub type BoxFut<T> = Pin<Box<dyn Future<Output = T>>>;

/// Future auf dem Browser-Event-Loop starten (`wasm_bindgen_futures::spawn_local`).
pub fn spawn(fut: impl Future<Output = ()> + 'static) {
    todo!()
}

/// Löst nach `ms` Millisekunden auf (setTimeout + Promise).
pub async fn sleep(ms: u32) {
    todo!()
}
