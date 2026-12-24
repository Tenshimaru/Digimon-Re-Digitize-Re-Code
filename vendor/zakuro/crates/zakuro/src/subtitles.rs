//! Synchronized `.moflex` FMV cutscene subtitle loader and cinema overlay renderer.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use egui::{Color32, FontId, Vec2};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct SubtitleFile {
    #[serde(default)]
    pub movies: BTreeMap<String, MovieSubtitles>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MovieSubtitles {
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub cues: Vec<SubtitleCue>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct SubtitleCue {
    pub start_ms: u64,
    pub end_ms: u64,
    #[serde(default)]
    pub speaker: String,
    #[serde(default)]
    pub ja: String,
    #[serde(default)]
    pub en: String,
    #[serde(default)]
    pub pt: String,
    #[serde(default)]
    pub es: String,
}

impl SubtitleCue {
    pub fn text_for(&self, lang: &str) -> &str {
        match lang {
            "pt" => {
                if !self.pt.is_empty() {
                    &self.pt
                } else {
                    &self.en
                }
            }
            "es" => {
                if !self.es.is_empty() {
                    &self.es
                } else {
                    &self.en
                }
            }
            "ja" => {
                if !self.ja.is_empty() {
                    &self.ja
                } else {
                    &self.en
                }
            }
            _ => &self.en,
        }
    }
}

#[derive(Debug, Default)]
pub struct SubtitleOverlay {
    loaded_from: Option<PathBuf>,
    tried_load: bool,
    movies: BTreeMap<String, MovieSubtitles>,
}

impl SubtitleOverlay {
    pub fn new(data_dir: Option<&Path>) -> Self {
        let mut s = Self::default();
        s.ensure_loaded(data_dir);
        s
    }

    pub fn ensure_loaded(&mut self, data_dir: Option<&Path>) {
        let env_file = std::env::var_os("DECODE_SUBTITLES_FILE").map(PathBuf::from);
        if self.tried_load && env_file.is_none() {
            return;
        }
        self.tried_load = true;
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = env_file {
            candidates.push(p);
        }
        if let Some(dir) = data_dir {
            candidates.push(dir.join("subtitles").join("moflex_subtitles.json"));
        }
        candidates.push(PathBuf::from("port/data/subtitles/moflex_subtitles.json"));
        candidates.push(PathBuf::from("data/subtitles/moflex_subtitles.json"));
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join("subtitles").join("moflex_subtitles.json"));
                candidates.push(dir.join("data").join("subtitles").join("moflex_subtitles.json"));
                if let Some(port_dir) = dir.parent() {
                    candidates.push(
                        port_dir
                            .join("data")
                            .join("subtitles")
                            .join("moflex_subtitles.json"),
                    );
                }
            }
        }
        for path in candidates {
            if !path.is_file() {
                continue;
            }
            if self.loaded_from.as_deref() == Some(path.as_path()) {
                return;
            }
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(parsed) = serde_json::from_str::<SubtitleFile>(&raw) {
                    log::info!(
                        "subtitles: loaded {} movie track(s) from {}",
                        parsed.movies.len(),
                        path.display()
                    );
                    self.movies = parsed.movies;
                    self.loaded_from = Some(path);
                    return;
                }
            }
        }
    }

    pub fn active_cue(&self, movie_path: &str, elapsed_ms: u64, lang: &str) -> Option<(&str, &str)> {
        if lang == "ja" && std::env::var("DECODE_SUBTITLES_FORCE_JA").as_deref() != Ok("1") {
            return None;
        }
        let key = normalize_movie_key(movie_path);
        let movie = self.movies.get(&key).or_else(|| {
            let file_name = key.rsplit('/').next().unwrap_or(&key);
            self.movies
                .iter()
                .find(|(k, _)| k.rsplit('/').next().unwrap_or(k).eq_ignore_ascii_case(file_name))
                .map(|(_, v)| v)
        })?;
        let cue = movie
            .cues
            .iter()
            .find(|c| elapsed_ms >= c.start_ms && elapsed_ms <= c.end_ms)?;
        let text = cue.text_for(lang);
        if text.trim().is_empty() {
            return None;
        }
        Some((cue.speaker.as_str(), text))
    }

    /// Draws borderless native cinema subtitles with a crisp dark outline directly over the video frame.
    pub fn draw(
        &self,
        ctx: &egui::Context,
        movie_path: &str,
        elapsed_ms: u64,
        lang: &str,
        enabled: bool,
    ) {
        if !enabled || env_truthy("DECODE_VANILLA") || env_truthy("DECODE_NO_SUBTITLES") {
            return;
        }
        let Some((_speaker, text)) = self.active_cue(movie_path, elapsed_ms, lang) else {
            return;
        };
        let rect = ctx.content_rect();
        let screen_w = rect.width().max(320.0);
        let screen_h = rect.height().max(240.0);
        let font_px = (screen_h * 0.038).clamp(16.0, 28.0);
        let bottom_margin = (screen_h * 0.072).clamp(20.0, 58.0);
        let max_w = (screen_w * 0.84).max(260.0);
        let font_id = FontId::proportional(font_px);
        let outline_col = Color32::from_rgba_unmultiplied(6, 10, 16, 245);
        let shadow_col = Color32::from_rgba_unmultiplied(4, 6, 10, 190);
        let text_col = Color32::from_rgb(244, 247, 250);
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("decode cutscene subtitles"),
        ));
        let galley = painter.layout(text.to_owned(), font_id, text_col, max_w);
        let pos = egui::pos2(
            rect.center().x - galley.size().x * 0.5,
            rect.bottom() - bottom_margin - galley.size().y,
        );
        let stroke_r = (font_px * 0.085).clamp(1.2, 2.2);
        painter.galley_with_override_text_color(
            pos + Vec2::new(stroke_r * 0.7, stroke_r * 1.1),
            galley.clone(),
            shadow_col,
        );
        for (dx, dy) in [
            (-1.0, 0.0),
            (1.0, 0.0),
            (0.0, -1.0),
            (0.0, 1.0),
            (-0.71, -0.71),
            (0.71, -0.71),
            (-0.71, 0.71),
            (0.71, 0.71),
        ] {
            painter.galley_with_override_text_color(
                pos + Vec2::new(dx * stroke_r, dy * stroke_r),
                galley.clone(),
                outline_col,
            );
        }
        painter.galley(pos, galley, text_col);
    }
}

fn normalize_movie_key(raw: &str) -> String {
    let stripped = raw
        .trim()
        .replace('\\', "/")
        .trim_start_matches("romfs:/")
        .trim_start_matches("patch:/")
        .trim_start_matches('/')
        .to_ascii_lowercase();
    stripped
}

fn env_truthy(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| {
        let t = v.trim();
        !t.is_empty() && t != "0" && !t.eq_ignore_ascii_case("false")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_active_cue_by_movie_and_language() {
        let json = r#"{
            "movies": {
                "movie/op3d.moflex": {
                    "duration_ms": 10000,
                    "cues": [
                        {
                            "start_ms": 1000,
                            "end_ms": 4000,
                            "speaker": "Taiga",
                            "ja": "行くぞ！",
                            "en": "Let's go!",
                            "pt": "Vamos lá!",
                            "es": "¡Vamos!"
                        }
                    ]
                }
            }
        }"#;
        let parsed: SubtitleFile = serde_json::from_str(json).unwrap();
        let overlay = SubtitleOverlay {
            loaded_from: None,
            tried_load: true,
            movies: parsed.movies,
        };
        assert_eq!(overlay.active_cue("romfs:/movie/op3d.moflex", 500, "en"), None);
        assert_eq!(
            overlay.active_cue("movie/op3d.moflex", 2000, "en"),
            Some(("Taiga", "Let's go!"))
        );
        assert_eq!(
            overlay.active_cue("MOVIE\\OP3D.MOFLEX", 2500, "pt"),
            Some(("Taiga", "Vamos lá!"))
        );
        assert_eq!(
            overlay.active_cue("movie/op3d.moflex", 2500, "es"),
            Some(("Taiga", "¡Vamos!"))
        );
        assert_eq!(overlay.active_cue("movie/op3d.moflex", 2500, "ja"), None);
    }
}
