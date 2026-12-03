//! Gemeinsames der Module: Aufrufe der Hülle (`host`) und Fotos verkleinern.

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

pub fn js_err(e: JsValue) -> String {
    if let Some(err) = e.dyn_ref::<js_sys::Error>() {
        return err.message().into();
    }
    e.as_string()
        .or_else(|| js_sys::JSON::stringify(&e).ok().and_then(|s| s.as_string()))
        .unwrap_or_else(|| "unbekannter Fehler".into())
}

pub async fn call(host: &JsValue, method: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let f = js_sys::Reflect::get(host, &JsValue::from_str(method)).map_err(js_err)?;
    let f: js_sys::Function = f.dyn_into().map_err(|_| format!("Schnittstelle {method} fehlt – App aktualisieren"))?;
    let arr = js_sys::Array::new();
    for a in args {
        arr.push(a);
    }
    let p = f.apply(host, &arr).map_err(js_err)?;
    JsFuture::from(js_sys::Promise::from(p)).await.map_err(js_err)
}

/// Bild lesen und als JPEG liefern: auf höchstens max_px verkleinert und als kleines Vorschaubild.
pub async fn foto(file: &web_sys::File, max_px: u32, q: f64) -> Result<(Vec<u8>, Vec<u8>), String> {
    let w = web_sys::window().ok_or("kein Fenster")?;
    let bmp = JsFuture::from(w.create_image_bitmap_with_blob(file).map_err(js_err)?)
        .await
        .map_err(|_| format!("{}: Bildformat wird nicht unterstützt (bitte als JPEG oder PNG)", file.name()))?;
    let bmp: web_sys::ImageBitmap = bmp.dyn_into().map_err(|_| "kein Bild".to_string())?;
    let gross = zeichne(&bmp, max_px, q).await?;
    let klein = zeichne(&bmp, 160, 0.6).await?;
    bmp.close();
    Ok((gross, klein))
}

/// Bild auf höchstens max_px (längste Seite) zeichnen und als JPEG holen.
async fn zeichne(bmp: &web_sys::ImageBitmap, max_px: u32, q: f64) -> Result<Vec<u8>, String> {
    let (w, h) = (bmp.width().max(1), bmp.height().max(1));
    let f = (max_px as f64 / w.max(h) as f64).min(1.0);
    let (cw, ch) = (((w as f64) * f).round().max(1.0) as u32, ((h as f64) * f).round().max(1.0) as u32);
    let doc = web_sys::window().and_then(|w| w.document()).ok_or("kein Dokument")?;
    let canvas: web_sys::HtmlCanvasElement = doc.create_element("canvas").map_err(js_err)?.dyn_into().map_err(|_| "kein Canvas".to_string())?;
    canvas.set_width(cw);
    canvas.set_height(ch);
    let ctx: web_sys::CanvasRenderingContext2d = canvas
        .get_context("2d")
        .map_err(js_err)?
        .ok_or("kein 2D-Kontext")?
        .dyn_into()
        .map_err(|_| "kein 2D-Kontext".to_string())?;
    ctx.draw_image_with_image_bitmap_and_dw_and_dh(bmp, 0.0, 0.0, cw as f64, ch as f64).map_err(js_err)?;
    let p = js_sys::Promise::new(&mut |ok, fehler| {
        let cb = Closure::once_into_js(move |b: JsValue| {
            let _ = ok.call1(&JsValue::NULL, &b);
        });
        if let Err(e) = canvas.to_blob_with_type_and_encoder_options(cb.unchecked_ref(), "image/jpeg", &JsValue::from_f64(q)) {
            let _ = fehler.call1(&JsValue::NULL, &e);
        }
    });
    let blob = JsFuture::from(p).await.map_err(js_err)?;
    let blob: web_sys::Blob = blob.dyn_into().map_err(|_| "Bild nicht erzeugt".to_string())?;
    let buf = JsFuture::from(blob.array_buffer()).await.map_err(js_err)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

/// Base64 (Standard, mit Auffüllung).
pub fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64() {
        assert_eq!(super::b64(b""), "");
        assert_eq!(super::b64(b"f"), "Zg==");
        assert_eq!(super::b64(b"fo"), "Zm8=");
        assert_eq!(super::b64(b"foobar"), "Zm9vYmFy");
        assert_eq!(super::b64(&[0xfb, 0xff]), "+/8=");
    }
}
