//! Grandes plaques de verre. La photo derrière elles est immobile : la réfraction est
//! calculée une fois dans un canvas, sans `backdrop-filter` à recomposer à chaque image.

use crate::{
    settings::{self, Look},
    Glass,
};
use std::cell::Cell;
use wasm_bindgen::{prelude::*, Clamped, JsCast};
use web_sys::{
    js_sys, CanvasRenderingContext2d, Document, HtmlCanvasElement, HtmlElement, HtmlImageElement,
    ImageData,
};

/// Limite de pixels calculés par plaque.
const MAX_PIXELS: f64 = 4_000_000.0;

#[derive(Clone, Copy, PartialEq, Default)]
pub struct Frame {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
    /// Taille de la fenêtre, que la photo recouvre entièrement.
    pub window: (f64, f64),
}

pub struct Plate {
    pub target: &'static str,
    root: HtmlElement,
    canvas: HtmlCanvasElement,
    frame: Cell<Frame>,
    /// Dessinée pendant un redimensionnement, à refaire en pleine définition.
    draft: Cell<bool>,
    /// Les réglages ont changé depuis le dernier dessin.
    stale: Cell<bool>,
}

fn context(canvas: &HtmlCanvasElement) -> Result<CanvasRenderingContext2d, JsValue> {
    let options = js_sys::Object::new();
    js_sys::Reflect::set(&options, &"willReadFrequently".into(), &true.into())?;
    Ok(canvas
        .get_context_with_context_options("2d", &options)?
        .ok_or("canvas 2d")?
        .dyn_into()?)
}

/// Copie de la photo ramenée à la taille de l'écran, bien plus rapide à relire.
pub fn reduce(doc: &Document, photo: &HtmlImageElement) -> Result<HtmlCanvasElement, JsValue> {
    let window = web_sys::window().ok_or("window")?;
    let (screen, ratio) = (window.screen()?, window.device_pixel_ratio());
    let (pw, ph) = (photo.natural_width() as f64, photo.natural_height() as f64);
    let cover = (screen.width()? as f64 / pw).max(screen.height()? as f64 / ph) * ratio;
    let cover = cover.min(1.0);
    let canvas: HtmlCanvasElement = doc.create_element("canvas")?.dyn_into()?;
    canvas.set_width((pw * cover).round() as u32);
    canvas.set_height((ph * cover).round() as u32);
    context(&canvas)?.draw_image_with_html_image_element_and_dw_and_dh(
        photo,
        0.0,
        0.0,
        canvas.width() as f64,
        canvas.height() as f64,
    )?;
    Ok(canvas)
}

/// Lecture bilinéaire d'un canal.
fn sample(src: &[u8], w: usize, h: usize, x: f64, y: f64, channel: usize) -> u8 {
    let x = (x - 0.5).clamp(0.0, (w - 1) as f64) as f32;
    let y = (y - 0.5).clamp(0.0, (h - 1) as f64) as f32;
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |x: usize, y: usize| src[(y * w + x) * 4 + channel] as f32;
    let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
    let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
    (top * (1.0 - fy) + bottom * fy + 0.5) as u8
}

impl Plate {
    pub fn new(doc: &Document, target: &'static str, id: &str) -> Result<Self, JsValue> {
        let body = doc.body().ok_or("body")?;
        let root: HtmlElement = doc.create_element("div")?.dyn_into()?;
        root.set_id(id);
        root.set_class_name("lg-plate");
        let canvas: HtmlCanvasElement = doc.create_element("canvas")?.dyn_into()?;
        root.append_child(&canvas)?;
        body.insert_before(&root, body.first_child().as_ref())?;
        Ok(Self {
            target,
            root,
            canvas,
            frame: Cell::default(),
            draft: Cell::new(false),
            stale: Cell::new(false),
        })
    }

    pub fn refresh(&self) {
        self.stale.set(true);
    }

    pub fn hide(&self) -> Result<(), JsValue> {
        self.root.style().set_property("visibility", "hidden")
    }

    /// Place la plaque. Renvoie `true` s'il faudra la redessiner en pleine définition.
    pub fn place(
        &self,
        photo: Option<&HtmlCanvasElement>,
        frame: Frame,
        look: &Look,
    ) -> Result<bool, JsValue> {
        let style = self.root.style();
        style.set_property("visibility", "visible")?;
        let before = self.frame.get();
        let stale = self.stale.replace(false);
        if (before == frame && !stale) || frame.width < 8.0 || frame.height < 8.0 {
            return Ok(false);
        }
        for (name, value) in [
            ("left", frame.left),
            ("top", frame.top),
            ("width", frame.width),
            ("height", frame.height),
        ] {
            style.set_property(name, &format!("{value}px"))?;
        }
        self.frame.set(frame);
        let Some(photo) = photo else {
            return Ok(false);
        };
        let first = before == Frame::default();
        self.draft.set(!first);
        self.draw(photo, look, if first { 1.0 } else { 0.5 })?;
        Ok(!first)
    }

    pub fn sharpen(&self, photo: &HtmlCanvasElement, look: &Look) -> Result<(), JsValue> {
        if self.draft.replace(false) {
            self.draw(photo, look, 1.0)?;
        }
        Ok(())
    }

    fn draw(&self, photo: &HtmlCanvasElement, look: &Look, quality: f64) -> Result<(), JsValue> {
        let f = self.frame.get();
        let ratio = web_sys::window().ok_or("window")?.device_pixel_ratio();
        let scale = ratio.min((MAX_PIXELS / (f.width * f.height)).sqrt()) * quality;
        let w = (f.width * scale).round().max(1.0) as usize;
        let h = (f.height * scale).round().max(1.0) as usize;
        self.canvas.set_width(w as u32);
        self.canvas.set_height(h as u32);
        let ctx = context(&self.canvas)?;

        // Même cadrage que la photo de fond (`center / cover`).
        let (pw, ph) = (photo.width() as f64, photo.height() as f64);
        let cover = (f.window.0 / pw).max(f.window.1 / ph);
        let (cw, ch) = (pw * cover, ph * cover);
        ctx.draw_image_with_html_canvas_element_and_dw_and_dh(
            photo,
            ((f.window.0 - cw) / 2.0 - f.left) * scale,
            ((f.window.1 - ch) / 2.0 - f.top) * scale,
            cw * scale,
            ch * scale,
        )?;
        let src = ctx.get_image_data(0.0, 0.0, w as f64, h as f64)?.data().0;

        let (hw, hh) = (f.width / 2.0, f.height / 2.0);
        let mut out = Vec::with_capacity(w * h * 4);
        for j in 0..h {
            let y = (j as f64 + 0.5) / scale;
            for i in 0..w {
                let x = (i as f64 + 0.5) / scale;
                let (dx, dy) =
                    Glass::refraction(x - hw, y - hh, hw, hh, look.values[settings::RADIUS], look);
                for channel in 0..3 {
                    let k = 1.0 + (channel as f64 - 1.0) * look.dispersion();
                    let (sx, sy) = ((x + dx * k) * scale, (y + dy * k) * scale);
                    out.push(sample(&src, w, h, sx, sy, channel));
                }
                out.push(255);
            }
        }
        let image = ImageData::new_with_u8_clamped_array_and_sh(Clamped(&out), w as u32, h as u32)?;
        ctx.put_image_data(&image, 0.0, 0.0)
    }
}
