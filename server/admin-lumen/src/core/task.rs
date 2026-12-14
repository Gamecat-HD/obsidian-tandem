//! Async-Hilfen für den Browser-Event-Loop.
use std::future::Future;
use std::pin::Pin;

/// Boxed, nicht-`Send` Future (WASM ist single-threaded).
pub type BoxFut<T> = Pin<Box<dyn Future<Output = T>>>;

/// Future auf dem Browser-Event-Loop starten (`wasm_bindgen_futures::spawn_local`).
pub fn spawn(fut: impl Future<Output = ()> + 'static) {
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(fut);
    // Nicht-WASM (natives `cargo check`): kein Event-Loop, Future verwerfen.
    #[cfg(not(target_arch = "wasm32"))]
    drop(fut);
}

/// Löst nach `ms` Millisekunden auf (setTimeout + Promise).
pub async fn sleep(ms: u32) {
    #[cfg(target_arch = "wasm32")]
    {
        // web-sys erwartet i32; große Werte auf das Browser-Maximum begrenzen.
        let timeout = i32::try_from(ms).unwrap_or(i32::MAX);
        let promise = js_sys::Promise::new(&mut |resolve, _reject| {
            // Fallback: Promise sofort auflösen, statt es offen zu lassen.
            let resolve_now = |resolve: &js_sys::Function| {
                let _: Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> = resolve.call1(
                    &wasm_bindgen::JsValue::UNDEFINED,
                    &wasm_bindgen::JsValue::UNDEFINED,
                );
            };
            match web_sys::window() {
                Some(window) => {
                    if window
                        .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, timeout)
                        .is_err()
                    {
                        resolve_now(&resolve);
                    }
                }
                None => resolve_now(&resolve),
            }
        });
        let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
    }
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::sleep(std::time::Duration::from_millis(ms as u64));
}
