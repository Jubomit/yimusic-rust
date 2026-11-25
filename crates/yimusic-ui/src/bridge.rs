use serde::de::DeserializeOwned;
use serde::Serialize;
use wasm_bindgen::prelude::*;
use yimusic_types::AppError;

#[wasm_bindgen]
extern "C" {
    // `withGlobalTauri` está desligado: a ponte empacotada usa o interno do
    // Tauri; o shim da janela principal instala `__yimusicBridge__`.
    #[wasm_bindgen(js_namespace = ["__TAURI_INTERNALS__"], js_name = invoke, catch)]
    async fn tauri_invoke(cmd: &str, args: JsValue) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["__yimusicBridge__"], js_name = listen, catch)]
    async fn tauri_listen(
        event: &str,
        handler: &Closure<dyn FnMut(JsValue)>,
    ) -> Result<JsValue, JsValue>;
}

fn to_js<T: Serialize>(value: &T) -> Result<JsValue, AppError> {
    value
        .serialize(&serde_wasm_bindgen::Serializer::json_compatible())
        .map_err(|e| AppError::new("bridge", e.to_string()))
}

fn from_js<T: DeserializeOwned>(value: JsValue) -> Result<T, AppError> {
    serde_wasm_bindgen::from_value(value).map_err(|e| AppError::new("bridge", e.to_string()))
}

fn to_app_error(err: JsValue) -> AppError {
    if let Some(text) = err.as_string() {
        return AppError::new("ipc", text);
    }
    serde_wasm_bindgen::from_value(err)
        .unwrap_or_else(|_| AppError::new("ipc", "Falha na comunicação com o app."))
}

pub async fn invoke<A: Serialize, R: DeserializeOwned>(cmd: &str, args: &A) -> Result<R, AppError> {
    let value = tauri_invoke(cmd, to_js(args)?)
        .await
        .map_err(to_app_error)?;
    from_js(value)
}

pub async fn invoke0<R: DeserializeOwned>(cmd: &str) -> Result<R, AppError> {
    let value = tauri_invoke(cmd, js_sys::Object::new().into())
        .await
        .map_err(to_app_error)?;
    from_js(value)
}

pub async fn listen_raw<F>(event: &str, mut handler: F) -> Result<(), AppError>
where
    F: FnMut(JsValue) + 'static,
{
    let closure = Closure::<dyn FnMut(JsValue)>::new(move |raw: JsValue| {
        let payload =
            js_sys::Reflect::get(&raw, &JsValue::from_str("payload")).unwrap_or(JsValue::NULL);
        handler(payload);
    });
    tauri_listen(event, &closure).await.map_err(to_app_error)?;
    closure.forget();
    Ok(())
}

pub async fn listen_forever<T, F>(event: &str, mut handler: F) -> Result<(), AppError>
where
    T: DeserializeOwned,
    F: FnMut(T) + 'static,
{
    listen_raw(event, move |payload| {
        if let Ok(value) = serde_wasm_bindgen::from_value::<T>(payload) {
            handler(value);
        }
    })
    .await
}
