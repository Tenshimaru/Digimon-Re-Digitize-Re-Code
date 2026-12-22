//! Runtime dynamic font-sprite synthesis for plain UI-font texture atlases.
//!
//! Replaces static localized PNG packs for flat `A4` label grids, `LA4` outlined overlays,
//! and glowing voice-cast endroll cards by rasterizing the active locale's text directly
//! into RGBA8 mipmapped pictures via `ab_glyph`.

use crate::pack::{Level, PackLocale, Picture, PromptVariant};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Deserialize)]
struct Manifest {
    sprites: Vec<SpriteEntry>,
}

#[derive(Debug, Deserialize)]
pub struct SpriteEntry {
    pub id: String,
    pub hash_rows: String,
    pub native_size: [u32; 2],
    #[serde(default = "default_scale")]
    pub scale: u32,
    pub recipe: Recipe,
}

fn default_scale() -> u32 {
    2
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Recipe {
    A4GridAtlas {
        #[serde(default = "default_ui_font")]
        font: String,
        #[serde(default = "default_pad_x")]
        pad_x: i32,
        #[serde(default = "default_pad_y")]
        pad_y: i32,
        #[serde(default = "default_min_x_scale")]
        min_x_scale: f32,
        #[serde(default)]
        keep_boxes_1x: Vec<[u32; 4]>,
        cells: Vec<GridCell>,
    },
    LaOutlinedOverlay {
        #[serde(rename = "box")]
        rect: [u32; 4],
        #[serde(default = "default_ui_font")]
        font: String,
        #[serde(default = "default_center")]
        align: String,
        #[serde(default = "default_fill_lum")]
        fill_lum: f32,
        #[serde(default = "default_stroke_lum")]
        stroke_lum: f32,
        #[serde(default = "default_stroke_px")]
        stroke_px: i32,
        text: HashMap<String, String>,
    },
    EndrollCard {
        subkind: String,
        #[serde(default)]
        logical_size: [u32; 2],
        #[serde(default)]
        role: HashMap<String, String>,
        #[serde(default)]
        actor: HashMap<String, String>,
        #[serde(default)]
        text: HashMap<String, String>,
    },
}

#[derive(Debug, Deserialize)]
pub struct GridCell {
    #[serde(rename = "box")]
    pub rect: [u32; 4],
    #[serde(default = "default_center")]
    pub align: String,
    pub text: HashMap<String, String>,
}

fn default_ui_font() -> String {
    "ui".to_owned()
}
fn default_center() -> String {
    "center".to_owned()
}
fn default_pad_x() -> i32 {
    3
}
fn default_pad_y() -> i32 {
    1
}
fn default_min_x_scale() -> f32 {
    0.66
}
fn default_fill_lum() -> f32 {
    20.0
}
fn default_stroke_lum() -> f32 {
    242.0
}
fn default_stroke_px() -> i32 {
    5
}

struct FontSet {
    ui: FontArc,
    condensed: FontArc,
    serif: FontArc,
}

impl FontSet {
    fn pick(&self, role: &str) -> &FontArc {
        match role {
            "condensed" | "bold" | "narrow" => &self.condensed,
            "serif" => &self.serif,
            _ => &self.ui,
        }
    }
}

fn load_font_file(candidates: &[&str]) -> Option<FontArc> {
    let dirs: &[&str] = if cfg!(windows) {
        &["C:\\Windows\\Fonts"]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts", "/Library/Fonts"]
    } else {
        &[
            "/usr/share/fonts/truetype/dejavu",
            "/usr/share/fonts/truetype/liberation",
            "/usr/share/fonts/truetype/noto",
            "/usr/share/fonts/TTF",
        ]
    };
    for name in candidates {
        for dir in dirs {
            let p = Path::new(dir).join(name);
            if let Ok(bytes) = std::fs::read(&p) {
                if let Ok(font) = FontArc::try_from_vec(bytes) {
                    return Some(font);
                }
            }
        }
    }
    None
}

fn load_custom_ui_font(texture_dirs: &[PathBuf]) -> Option<FontArc> {
    let mut candidates = Vec::new();
    for dir in texture_dirs {
        candidates.push(dir.join("ReCodeUI.ttf"));
        if let Some(parent) = dir.parent() {
            candidates.push(parent.join("fonts").join("ReCodeUI.ttf"));
        }
        // Typical layout: <data>/mods/<tid>/textures -> <data>/fonts/ReCodeUI.ttf
        if let Some(data_dir) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
            candidates.push(data_dir.join("fonts").join("ReCodeUI.ttf"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("data").join("fonts").join("ReCodeUI.ttf"));
            if let Some(parent) = dir.parent() {
                candidates.push(parent.join("data").join("fonts").join("ReCodeUI.ttf"));
            }
        }
    }
    for path in candidates {
        if !path.is_file() {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&path) {
            if let Ok(font) = FontArc::try_from_vec(bytes) {
                log::info!("loaded native UI font {}", path.display());
                return Some(font);
            }
        }
    }
    None
}

fn fonts(custom_ui: Option<&FontArc>) -> Option<FontSet> {
    static OS_FONTS: OnceLock<Option<FontSet>> = OnceLock::new();
    let os = OS_FONTS
        .get_or_init(|| {
            let ui = load_font_file(&[
                "segoeuib.ttf",
                "segoeui.ttf",
                "arialbd.ttf",
                "arial.ttf",
                "LiberationSans-Bold.ttf",
                "DejaVuSans-Bold.ttf",
                "DejaVuSans.ttf",
            ])?;
            let condensed = load_font_file(&[
                "arialnb.ttf",
                "ARIALNB.TTF",
                "segoeuib.ttf",
                "arialbd.ttf",
                "LiberationSansNarrow-Bold.ttf",
                "DejaVuSans-Bold.ttf",
            ])
            .unwrap_or_else(|| ui.clone());
            let serif = load_font_file(&[
                "georgiab.ttf",
                "timesbd.ttf",
                "georgia.ttf",
                "LiberationSerif-Bold.ttf",
                "DejaVuSerif-Bold.ttf",
            ])
            .unwrap_or_else(|| ui.clone());
            Some(FontSet { ui, condensed, serif })
        })
        .as_ref()?;
    match custom_ui {
        Some(f) => Some(FontSet {
            ui: f.clone(),
            condensed: f.clone(),
            serif: os.serif.clone(),
        }),
        None => Some(FontSet {
            ui: os.ui.clone(),
            condensed: os.condensed.clone(),
            serif: os.serif.clone(),
        }),
    }
}

pub struct DynamicTextAtlas {
    entries: HashMap<u64, Arc<SpriteEntry>>,
    custom_ui_font: Option<FontArc>,
}

impl DynamicTextAtlas {
    pub fn load_from_texture_dirs(texture_dirs: &[PathBuf]) -> Option<Self> {
        let custom_ui_font = load_custom_ui_font(texture_dirs);
        let mut candidates = Vec::new();
        for dir in texture_dirs {
            candidates.push(dir.join("dynamic_text_sprites.json"));
            // Typical layout: <data>/mods/<tid>/textures -> <data>/textures/dynamic_text_sprites.json
            if let Some(data_dir) = dir.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
                candidates.push(data_dir.join("textures").join("dynamic_text_sprites.json"));
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("data").join("textures").join("dynamic_text_sprites.json"));
                if let Some(parent) = dir.parent() {
                    candidates.push(parent.join("data").join("textures").join("dynamic_text_sprites.json"));
                }
            }
        }
        for path in candidates {
            if !path.is_file() {
                continue;
            }
            match std::fs::read_to_string(&path).and_then(|s| {
                serde_json::from_str::<Manifest>(&s)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
            }) {
                Ok(manifest) => {
                    let mut entries = HashMap::new();
                    for sprite in manifest.sprites {
                        if let Ok(h) = u64::from_str_radix(sprite.hash_rows.trim_start_matches("0x"), 16) {
                            entries.insert(h, Arc::new(sprite));
                        }
                    }
                    if !entries.is_empty() {
                        log::info!(
                            "dynamic UI-font sprites loaded from {} ({} entries)",
                            path.display(),
                            entries.len()
                        );
                        return Some(Self { entries, custom_ui_font });
                    }
                }
                Err(err) => {
                    log::warn!("failed to parse {}: {err}", path.display());
                }
            }
        }
        None
    }

    pub fn entry(&self, hash_rows: u64) -> Option<Arc<SpriteEntry>> {
        self.entries.get(&hash_rows).cloned()
    }

    pub fn custom_ui_font(&self) -> Option<&FontArc> {
        self.custom_ui_font.as_ref()
    }
}

fn locale_key(locale: PackLocale) -> &'static str {
    match locale {
        PackLocale::English => "en",
        PackLocale::Portuguese => "pt",
        PackLocale::Spanish => "es",
        PackLocale::Japanese => "ja",
    }
}

fn resolve_tokens(text: &str, prompt: PromptVariant) -> String {
    if !text.contains('{') {
        return text.to_owned();
    }
    let (confirm, cancel, view, lr) = match prompt {
        PromptVariant::PlayStation => ("Cross", "Circle", "Square", "L1/R1"),
        PromptVariant::Xbox => ("A", "B", "X", "LB/RB"),
        PromptVariant::KeyboardMouse => ("X", "Z", "S", "Q/W"),
        PromptVariant::Nintendo => ("A", "B", "X", "L/R"),
    };
    text.replace("{btn_confirm}", confirm)
        .replace("{btn_cancel}", cancel)
        .replace("{btn_view}", view)
        .replace("{btn_lr}", lr)
}

fn pick_text(map: &HashMap<String, String>, locale: PackLocale, prompt: PromptVariant) -> String {
    let raw = map
        .get(locale_key(locale))
        .or_else(|| map.get("en"))
        .map(String::as_str)
        .unwrap_or("");
    resolve_tokens(raw, prompt)
}

/// Renders a multi-line string into a normalized coverage mask `[0.0, 1.0]` of size `width x height`.
fn render_text_mask(
    font: &FontArc,
    text: &str,
    width: usize,
    height: usize,
    align: &str,
    pad_x: i32,
    pad_y: i32,
    min_x_scale: f32,
) -> Vec<f32> {
    let mut mask = vec![0.0f32; width * height];
    let lines: Vec<&str> = text.split('\n').map(str::trim_end).collect();
    if lines.is_empty() || lines.iter().all(|l| l.trim().is_empty()) {
        return mask;
    }
    let inner_w = (width as i32 - pad_x * 2).max(1) as f32;
    let inner_h = (height as i32 - pad_y * 2).max(1) as f32;
    let line_count = lines.len() as f32;
    let line_gap_ratio = if lines.len() > 1 { 1.18 } else { 1.0 };

    // Choose the largest pixel size where all lines fit vertically and horizontally (with optional horizontal squeeze).
    let max_px = (inner_h / (line_count * line_gap_ratio)).clamp(6.0, 200.0);
    let mut chosen_px = max_px;
    let mut chosen_x_scale = 1.0f32;
    for step in 0..=40 {
        let px = (max_px * (1.0 - step as f32 * 0.018)).max(6.0);
        let sf = font.as_scaled(PxScale::from(px));
        let max_line_w = lines
            .iter()
            .map(|line| measure_line(&sf, line))
            .fold(0.0f32, f32::max);
        if max_line_w <= inner_w {
            chosen_px = px;
            chosen_x_scale = 1.0;
            break;
        }
        let needed_x = inner_w / max_line_w.max(1.0);
        if needed_x >= min_x_scale {
            chosen_px = px;
            chosen_x_scale = needed_x;
            break;
        }
        chosen_px = px;
        chosen_x_scale = min_x_scale;
    }

    let sf = font.as_scaled(PxScale::from(chosen_px));
    let ascent = sf.ascent();
    let descent = sf.descent().abs();
    let glyph_h = (ascent + descent).max(1.0);
    let step_y = if lines.len() > 1 {
        (inner_h / line_count).min(glyph_h * line_gap_ratio)
    } else {
        glyph_h
    };
    let total_block_h = if lines.len() > 1 {
        step_y * (line_count - 1.0) + glyph_h
    } else {
        glyph_h
    };
    let start_y = pad_y as f32 + (inner_h - total_block_h) * 0.5 + ascent;

    for (li, line) in lines.iter().enumerate() {
        let line_w_unscaled = measure_line(&sf, line);
        let line_w = line_w_unscaled * chosen_x_scale;
        let x_start = match align {
            "left" => pad_x as f32,
            "right" => pad_x as f32 + (inner_w - line_w),
            _ => pad_x as f32 + (inner_w - line_w) * 0.5,
        };
        let baseline_y = start_y + li as f32 * step_y;

        // Rasterize unscaled into a temporary horizontal strip if squeezing, otherwise directly.
        if (chosen_x_scale - 1.0).abs() < 0.01 {
            let mut cursor = x_start;
            let mut prev = None;
            for ch in line.chars() {
                let gid = font.glyph_id(ch);
                if let Some(p) = prev {
                    cursor += sf.kern(p, gid);
                }
                let g = gid.with_scale_and_position(PxScale::from(chosen_px), ab_glyph::point(cursor, baseline_y));
                if let Some(outlined) = font.outline_glyph(g) {
                    let bb = outlined.px_bounds();
                    outlined.draw(|gx, gy, cov| {
                        let px = bb.min.x as i32 + gx as i32;
                        let py = bb.min.y as i32 + gy as i32;
                        if px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < height {
                            let idx = py as usize * width + px as usize;
                            if cov > mask[idx] {
                                mask[idx] = cov;
                            }
                        }
                    });
                }
                cursor += sf.h_advance(gid);
                prev = Some(gid);
            }
        } else {
            let src_w = (line_w_unscaled.ceil() as usize).saturating_add(4).max(1);
            let mut strip = vec![0.0f32; src_w * height];
            let mut cursor = 2.0f32;
            let mut prev = None;
            for ch in line.chars() {
                let gid = font.glyph_id(ch);
                if let Some(p) = prev {
                    cursor += sf.kern(p, gid);
                }
                let g = gid.with_scale_and_position(PxScale::from(chosen_px), ab_glyph::point(cursor, baseline_y));
                if let Some(outlined) = font.outline_glyph(g) {
                    let bb = outlined.px_bounds();
                    outlined.draw(|gx, gy, cov| {
                        let px = bb.min.x as i32 + gx as i32;
                        let py = bb.min.y as i32 + gy as i32;
                        if px >= 0 && py >= 0 && (px as usize) < src_w && (py as usize) < height {
                            let idx = py as usize * src_w + px as usize;
                            if cov > strip[idx] {
                                strip[idx] = cov;
                            }
                        }
                    });
                }
                cursor += sf.h_advance(gid);
                prev = Some(gid);
            }
            let dst_w = (line_w.ceil() as usize).max(1);
            let x0_i = x_start.round() as i32;
            for y in 0..height {
                for dx in 0..dst_w {
                    let px = x0_i + dx as i32;
                    if px < 0 || (px as usize) >= width {
                        continue;
                    }
                    let sx_f = (dx as f32 + 0.5) / chosen_x_scale + 1.5;
                    let sx0 = (sx_f.floor() as isize).clamp(0, src_w as isize - 1) as usize;
                    let sx1 = (sx0 + 1).min(src_w - 1);
                    let frac = (sx_f - sx0 as f32).clamp(0.0, 1.0);
                    let v = strip[y * src_w + sx0] * (1.0 - frac) + strip[y * src_w + sx1] * frac;
                    let idx = y * width + px as usize;
                    if v > mask[idx] {
                        mask[idx] = v;
                    }
                }
            }
        }
    }
    mask
}

fn measure_line(sf: &ab_glyph::PxScaleFont<&FontArc>, line: &str) -> f32 {
    let mut w = 0.0f32;
    let mut prev = None;
    for ch in line.chars() {
        let gid = sf.glyph_id(ch);
        if let Some(p) = prev {
            w += sf.kern(p, gid);
        }
        w += sf.h_advance(gid);
        prev = Some(gid);
    }
    w
}

fn dilate_circular(src: &[f32], width: usize, height: usize, radius: i32) -> Vec<f32> {
    if radius <= 0 {
        return src.to_vec();
    }
    let mut out = src.to_vec();
    let r2 = radius * radius;
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let mut m = src[y as usize * width + x as usize];
            if m >= 0.999 {
                continue;
            }
            for dy in -radius..=radius {
                let ny = y + dy;
                if ny < 0 || ny >= height as i32 {
                    continue;
                }
                for dx in -radius..=radius {
                    if dx * dx + dy * dy > r2 {
                        continue;
                    }
                    let nx = x + dx;
                    if nx < 0 || nx >= width as i32 {
                        continue;
                    }
                    let v = src[ny as usize * width + nx as usize];
                    if v > m {
                        m = v;
                    }
                }
            }
            out[y as usize * width + x as usize] = m;
        }
    }
    out
}

fn box_blur_separable(src: &[f32], width: usize, height: usize, radius: usize) -> Vec<f32> {
    if radius == 0 || width == 0 || height == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0.0f32; width * height];
    let mut out = vec![0.0f32; width * height];
    let inv = 1.0 / (2 * radius + 1) as f32;
    for y in 0..height {
        let row = y * width;
        for x in 0..width {
            let mut sum = 0.0f32;
            for k in -(radius as isize)..=(radius as isize) {
                let nx = (x as isize + k).clamp(0, width as isize - 1) as usize;
                sum += src[row + nx];
            }
            tmp[row + x] = sum * inv;
        }
    }
    for x in 0..width {
        for y in 0..height {
            let mut sum = 0.0f32;
            for k in -(radius as isize)..=(radius as isize) {
                let ny = (y as isize + k).clamp(0, height as isize - 1) as usize;
                sum += tmp[ny * width + x];
            }
            out[y * width + x] = sum * inv;
        }
    }
    out
}

fn render_glow_credit(
    canvas: &mut [u8],
    canvas_w: usize,
    dx0: usize,
    dy0: usize,
    dx1: usize,
    dy1: usize,
    font: &FontArc,
    text: &str,
    align: &str,
    scale: u32,
) {
    let bw = dx1.saturating_sub(dx0);
    let bh = dy1.saturating_sub(dy0);
    if bw == 0 || bh == 0 || text.trim().is_empty() {
        return;
    }
    let pad_x = (2 * scale) as i32;
    let pad_y = scale as i32;
    let core = render_text_mask(font, text, bw, bh, align, pad_x, pad_y, 0.72);
    let g1 = box_blur_separable(&core, bw, bh, (scale.max(1) as usize).min(4));
    let g2 = box_blur_separable(&g1, bw, bh, (scale.max(1) as usize).min(4));
    for y in 0..bh {
        for x in 0..bw {
            let c = core[y * bw + x];
            let glow = (g1[y * bw + x] * 1.15 + g2[y * bw + x] * 0.85).clamp(0.0, 1.0);
            let a = c.max(glow * 0.90).clamp(0.0, 1.0);
            if a <= 0.01 {
                continue;
            }
            let halo = (a - c).max(0.0);
            let denom = a.max(0.08);
            let r = ((c * 255.0 + halo * 4.0) / denom).clamp(0.0, 255.0) as u8;
            let g = ((c * 255.0 + halo * 32.0) / denom).clamp(0.0, 255.0) as u8;
            let b = ((c * 255.0 + halo * 88.0) / denom).clamp(0.0, 255.0) as u8;
            let au = (a * 255.0).round() as u8;
            let idx = ((dy0 + y) * canvas_w + (dx0 + x)) * 4;
            if au >= canvas[idx + 3] {
                canvas[idx] = r;
                canvas[idx + 1] = g;
                canvas[idx + 2] = b;
                canvas[idx + 3] = au;
            }
        }
    }
}

/// Synthesizes a ready-to-upload `pack::Picture` (with mip chain) for the requested sprite entry.
pub fn synthesize_picture(
    entry: &SpriteEntry,
    locale: PackLocale,
    prompt: PromptVariant,
    orig_texels_1x: Option<&[[u8; 4]]>,
) -> Option<Picture> {
    synthesize_picture_with_font(entry, locale, prompt, orig_texels_1x, None)
}

pub fn synthesize_picture_with_font(
    entry: &SpriteEntry,
    locale: PackLocale,
    prompt: PromptVariant,
    orig_texels_1x: Option<&[[u8; 4]]>,
    custom_ui_font: Option<&FontArc>,
) -> Option<Picture> {
    if locale == PackLocale::Japanese {
        return None;
    }
    let fontset = fonts(custom_ui_font)?;
    let [nw, nh] = entry.native_size;
    // Keep dynamic synthesis crisp yet lightweight (2x default -> <= 512x1024 = 2 MiB, instant upload).
    let scale = entry.scale.clamp(1, 2);
    let out_w = (nw * scale) as usize;
    let out_h = (nh * scale) as usize;
    let mut rgba = vec![0u8; out_w * out_h * 4];

    match &entry.recipe {
        Recipe::A4GridAtlas {
            font,
            pad_x,
            pad_y,
            min_x_scale,
            keep_boxes_1x,
            cells,
        } => {
            if let Some(orig) = orig_texels_1x {
                if orig.len() >= (nw * nh) as usize {
                    for &[x0, y0, x1, y1] in keep_boxes_1x {
                        let (x0, y0, x1, y1) = (x0.min(nw), y0.min(nh), x1.min(nw), y1.min(nh));
                        for oy in (y0 * scale)..(y1 * scale) {
                            let sy = (oy / scale) as usize;
                            for ox in (x0 * scale)..(x1 * scale) {
                                let sx = (ox / scale) as usize;
                                let src_a = orig[sy * nw as usize + sx][3];
                                let dst = (oy as usize * out_w + ox as usize) * 4;
                                rgba[dst + 3] = src_a;
                            }
                        }
                    }
                }
            }
            let f = fontset.pick(font);
            for cell in cells {
                let [x0, y0, x1, y1] = cell.rect;
                let (dx0, dy0) = ((x0 * scale) as usize, (y0 * scale) as usize);
                let (dx1, dy1) = ((x1.min(nw) * scale) as usize, (y1.min(nh) * scale) as usize);
                let (cw, ch) = (dx1.saturating_sub(dx0), dy1.saturating_sub(dy0));
                if cw == 0 || ch == 0 {
                    continue;
                }
                let text = pick_text(&cell.text, locale, prompt);
                let mask = render_text_mask(
                    f,
                    &text,
                    cw,
                    ch,
                    &cell.align,
                    pad_x * scale as i32,
                    pad_y * scale as i32,
                    *min_x_scale,
                );
                for y in 0..ch {
                    for x in 0..cw {
                        let a = (mask[y * cw + x].powf(0.82) * 255.0).round().clamp(0.0, 255.0) as u8;
                        let dst = ((dy0 + y) * out_w + (dx0 + x)) * 4;
                        if a > rgba[dst + 3] {
                            rgba[dst + 3] = a;
                        }
                    }
                }
            }
        }
        Recipe::LaOutlinedOverlay {
            rect,
            font,
            align,
            fill_lum,
            stroke_lum,
            stroke_px,
            text,
        } => {
            let [x0, y0, x1, y1] = *rect;
            let (dx0, dy0) = ((x0 * scale) as usize, (y0 * scale) as usize);
            let (dx1, dy1) = ((x1.min(nw) * scale) as usize, (y1.min(nh) * scale) as usize);
            let (cw, ch) = (dx1.saturating_sub(dx0), dy1.saturating_sub(dy0));
            if cw > 0 && ch > 0 {
                let f = fontset.pick(font);
                let txt = pick_text(text, locale, prompt);
                let core = render_text_mask(f, &txt, cw, ch, align, (2 * scale) as i32, scale as i32, 0.66);
                let s_px = ((*stroke_px as f32 * scale as f32) / 4.0).round().max(1.0) as i32;
                let stroke = dilate_circular(&core, cw, ch, s_px);
                for y in 0..ch {
                    for x in 0..cw {
                        let c = core[y * cw + x];
                        let s = stroke[y * cw + x];
                        let a = c.max(s);
                        if a <= 0.001 {
                            continue;
                        }
                        let lum = ((c * fill_lum + (s - c).max(0.0) * stroke_lum) / a.max(0.001))
                            .round()
                            .clamp(0.0, 255.0) as u8;
                        let dst = ((dy0 + y) * out_w + (dx0 + x)) * 4;
                        rgba[dst] = lum;
                        rgba[dst + 1] = lum;
                        rgba[dst + 2] = lum;
                        rgba[dst + 3] = (a * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
        Recipe::EndrollCard {
            subkind,
            logical_size,
            role,
            actor,
            text,
        } => {
            let lw = (logical_size[0].max(1).min(nw) * scale) as usize;
            let lh = (logical_size[1].max(1).min(nh) * scale) as usize;
            let f = fontset.pick("serif");
            if subkind == "role_actor" {
                let role_t = pick_text(role, locale, prompt);
                let actor_t = pick_text(actor, locale, prompt);
                let split_y = (lh as f32 * 0.44).round() as usize;
                render_glow_credit(&mut rgba, out_w, 0, 0, lw, split_y, f, &role_t, "center", scale);
                render_glow_credit(&mut rgba, out_w, 0, split_y, lw, lh, f, &actor_t, "center", scale);
            } else {
                let body = pick_text(text, locale, prompt);
                render_glow_credit(&mut rgba, out_w, 0, 0, lw, lh, f, &body, "center", scale);
            }
        }
    }

    rgba.reserve(rgba.len() / 3 + 64);
    let top = Level { offset: 0, width: out_w as u32, height: out_h as u32 };
    let mut levels = vec![top];
    while let Some(&above) = levels.last().filter(|level| level.width > 1 || level.height > 1) {
        levels.push(crate::pack::halve(&mut rgba, above));
    }
    Some(Picture { width: top.width, height: top.height, texels: rgba, levels })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("port")
            .join("data")
            .join("textures")
            .join("dynamic_text_sprites.json")
    }

    #[test]
    fn synthesizes_dynamic_a4_la_and_endroll_for_en_pt_es() {
        let path = sample_manifest_path();
        if !path.is_file() {
            return;
        }
        let dir = path.parent().unwrap().to_path_buf();
        let atlas = DynamicTextAtlas::load_from_texture_dirs(&[dir]).expect("load dynamic_text_sprites.json");
        assert!(atlas.entries.len() >= 15);

        // keep_map_nameplates_56 (A4 grid)
        let map_entry = atlas.entry(0xF0005D8C3DBCF486).expect("map56 entry");
        let en = synthesize_picture(&map_entry, PackLocale::English, PromptVariant::Xbox, None).unwrap();
        assert_eq!((en.width, en.height), (512, 1024));
        assert!(en.texels.chunks_exact(4).any(|p| p[3] > 200), "map56 EN must draw crisp alpha text");
        assert!(synthesize_picture(&map_entry, PackLocale::Japanese, PromptVariant::Nintendo, None).is_none());

        let pt = synthesize_picture(&map_entry, PackLocale::Portuguese, PromptVariant::PlayStation, None).unwrap();
        assert!(pt.texels.chunks_exact(4).any(|p| p[3] > 200));

        // area_map_read_error (LA4 outlined overlay)
        let err_entry = atlas.entry(0x6367C076AEC6D3B3).expect("read error entry");
        let err_pic = synthesize_picture(&err_entry, PackLocale::Spanish, PromptVariant::KeyboardMouse, None).unwrap();
        assert!(err_pic.texels.chunks_exact(4).any(|p| p[3] > 200 && p[0] > 180));

        // endroll_cast_00_protagonist (glow credit)
        let cast_entry = atlas.entry(0xDDA7AD694554013F).expect("endroll cast entry");
        let cast_pic = synthesize_picture(&cast_entry, PackLocale::English, PromptVariant::Xbox, None).unwrap();
        assert!(cast_pic.texels.chunks_exact(4).any(|p| p[3] > 200 && p[0] > 220));
    }

    #[test]
    fn resolves_button_prompt_tokens() {
        assert_eq!(resolve_tokens("{btn_confirm} OK / {btn_cancel} Back", PromptVariant::PlayStation), "Cross OK / Circle Back");
        assert_eq!(resolve_tokens("{btn_confirm} OK / {btn_cancel} Back", PromptVariant::Xbox), "A OK / B Back");
        assert_eq!(resolve_tokens("{btn_view} / {btn_lr}", PromptVariant::KeyboardMouse), "S / Q/W");
        assert_eq!(resolve_tokens("{btn_confirm} / {btn_lr}", PromptVariant::Nintendo), "A / L/R");
    }
}
