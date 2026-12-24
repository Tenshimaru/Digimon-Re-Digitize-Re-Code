//! Graphical First-Run ROM Selector & Configuration UI plus deterministic offscreen PNG dump.

use std::path::{Path, PathBuf};

use egui::epaint::{Mesh, PathShape, Vertex, WHITE_UV};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Vec2,
};
use zakuro_gpu::ScreenLayout;

use crate::settings::{DecodeTextLang, Screens, Settings, TopShape};

pub const DECODE_PROGRAM_ID: u64 = 0x0004_0000_000A_FC00;
const DECODE_MOD_ID_DIR: &str = "00040000000AFC00";

/// Native Digimon World Re:Digitize / Decode color system distilled from P10_EXE dual-screen chrome.
mod palette {
    use egui::Color32;

    // Cosmic cobalt-teal backdrop
    pub const VOID_TOP: Color32 = Color32::from_rgb(5, 16, 34);
    pub const VOID_BOT: Color32 = Color32::from_rgb(4, 12, 26);
    pub const ZENITH_GLOW: Color32 = Color32::from_rgb(28, 118, 152);
    pub const LOWER_GLOW: Color32 = Color32::from_rgb(14, 52, 92);

    // Cyber grid and orbital motifs (premultiplied RGBA: r,g,b <= a)
    pub const GRID_MINOR: Color32 = Color32::from_rgba_premultiplied(6, 18, 28, 60);
    pub const GRID_MAJOR: Color32 = Color32::from_rgba_premultiplied(16, 47, 64, 90);
    pub const ORBIT_SOFT: Color32 = Color32::from_rgba_premultiplied(11, 33, 39, 42);
    pub const ORBIT_CRISP: Color32 = Color32::from_rgba_premultiplied(30, 74, 84, 84);
    pub const SCANLINE: Color32 = Color32::from_rgba_premultiplied(0, 0, 1, 32);

    // Chamfered glass panels (premultiplied RGBA: r,g,b <= a)
    pub const GLASS_TOP: Color32 = Color32::from_rgba_premultiplied(9, 31, 51, 232);
    pub const GLASS_BOT: Color32 = Color32::from_rgba_premultiplied(5, 17, 32, 240);
    pub const WELL_TOP: Color32 = Color32::from_rgba_premultiplied(6, 19, 35, 236);
    pub const WELL_BOT: Color32 = Color32::from_rgba_premultiplied(4, 12, 25, 242);
    pub const HEADER_LEFT: Color32 = Color32::from_rgb(14, 56, 86);
    pub const HEADER_RIGHT: Color32 = Color32::from_rgb(7, 29, 50);
    pub const STRIP_FILL: Color32 = Color32::from_rgb(18, 66, 98);
    pub const STRIP_TAIL: Color32 = Color32::from_rgb(10, 36, 58);

    // Borders and highlights
    pub const CYAN: Color32 = Color32::from_rgb(91, 224, 255);
    pub const CYAN_DIM: Color32 = Color32::from_rgb(44, 132, 174);
    pub const ICE_WHITE: Color32 = Color32::from_rgb(196, 244, 255);
    pub const INNER_HAIRLINE: Color32 = Color32::from_rgba_premultiplied(51, 67, 72, 72);
    pub const DIVIDER: Color32 = Color32::from_rgba_premultiplied(21, 57, 74, 95);

    // Signature Digivice amber-orange active / confirm accents
    pub const AMBER_TOP: Color32 = Color32::from_rgb(255, 174, 58);
    pub const AMBER_BOT: Color32 = Color32::from_rgb(228, 118, 16);
    pub const AMBER_HOVER_TOP: Color32 = Color32::from_rgb(255, 196, 96);
    pub const AMBER_HOVER_BOT: Color32 = Color32::from_rgb(242, 136, 26);
    pub const AMBER_EDGE: Color32 = Color32::from_rgb(255, 241, 207);
    pub const AMBER_INK: Color32 = Color32::from_rgb(22, 10, 0);

    // Secondary cyber-teal buttons
    pub const BTN_TEAL_TOP: Color32 = Color32::from_rgb(20, 74, 106);
    pub const BTN_TEAL_BOT: Color32 = Color32::from_rgb(12, 46, 70);
    pub const BTN_TEAL_HOVER_TOP: Color32 = Color32::from_rgb(30, 98, 138);
    pub const BTN_TEAL_HOVER_BOT: Color32 = Color32::from_rgb(18, 66, 96);
    pub const BTN_TEAL_EDGE: Color32 = Color32::from_rgb(66, 196, 234);

    // Disabled / danger plates
    pub const BTN_OFF_FILL: Color32 = Color32::from_rgb(14, 34, 48);
    pub const BTN_OFF_EDGE: Color32 = Color32::from_rgb(40, 78, 98);
    pub const BTN_OFF_TEXT: Color32 = Color32::from_rgb(106, 138, 154);
    pub const DANGER_TOP: Color32 = Color32::from_rgb(106, 36, 36);
    pub const DANGER_BOT: Color32 = Color32::from_rgb(72, 22, 24);
    pub const DANGER_EDGE: Color32 = Color32::from_rgb(236, 108, 98);

    // Status readouts (premultiplied RGBA: r,g,b <= a)
    pub const OK_BG: Color32 = Color32::from_rgba_premultiplied(8, 40, 35, 210);
    pub const OK_ACCENT: Color32 = Color32::from_rgb(68, 226, 168);
    pub const ERR_BG: Color32 = Color32::from_rgba_premultiplied(55, 16, 19, 220);
    pub const ERR_ACCENT: Color32 = Color32::from_rgb(244, 106, 96);

    // Typography
    pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(238, 249, 255);
    pub const TEXT_SUB: Color32 = Color32::from_rgb(174, 208, 226);
    pub const TEXT_MUTED: Color32 = Color32::from_rgb(122, 160, 182);
}

#[derive(Debug, Clone)]
pub struct ValidatedRomInfo {
    pub path: PathBuf,
    pub product_code: String,
    pub version: u16,
    pub program_id: u64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub enum SetupAction {
    BrowseRom,
    AddModFolder,
    AddPatchFile,
    ClearMods,
    InstallAndLaunch(ValidatedRomInfo),
    OpenLibrary,
}

#[derive(Debug, Default)]
pub struct SetupState {
    pub selected_rom: Option<PathBuf>,
    pub validated: Option<ValidatedRomInfo>,
    pub validation_error: Option<String>,
    pub mod_paths: Vec<PathBuf>,
    pub dragging_hover: bool,
    pub status_message: Option<String>,
}

#[derive(Clone, Copy)]
enum ButtonStyle {
    PrimaryAmber,
    SecondaryTeal,
    SubtleDanger,
}

impl SetupState {
    pub fn validate_and_select_rom(&mut self, path: PathBuf) {
        self.selected_rom = Some(path.clone());
        match validate_decode_rom(&path) {
            Ok(info) => {
                self.validated = Some(info);
                self.validation_error = None;
                self.status_message = None;
            }
            Err(err) => {
                self.validated = None;
                self.validation_error = Some(err);
            }
        }
    }

    pub fn add_mod_or_patch(&mut self, path: PathBuf) {
        if !self.mod_paths.contains(&path) {
            self.mod_paths.push(path);
        }
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        settings: &mut Settings,
        can_open_library: bool,
    ) -> Vec<SetupAction> {
        let mut actions = Vec::new();
        apply_digivice_visuals(ui.ctx());

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let full = ui.max_rect();
                let painter = ui.painter().clone();
                paint_backdrop(&painter, full, self.dragging_hover);

                // Outer margin reserves room for HUD framing brackets and micro telemetry tags.
                let panel_w = (full.width() - 88.0).clamp(640.0, 1192.0);
                let panel_h = (full.height() - 68.0).clamp(520.0, 652.0);
                let panel_rect = Rect::from_center_size(full.center(), Vec2::new(panel_w, panel_h));

                paint_hud_frame_labels(&painter, full, panel_rect);

                // Main chamfered Digivice glass frame with dual cyan border and corner ticks.
                let frame_border = if self.dragging_hover {
                    Stroke::new(2.4, palette::AMBER_TOP)
                } else {
                    Stroke::new(1.8, palette::CYAN)
                };
                paint_chamfer_panel(
                    &painter,
                    panel_rect,
                    16.0,
                    palette::GLASS_TOP,
                    palette::GLASS_BOT,
                    frame_border,
                    6.0,
                    Stroke::new(1.0, palette::INNER_HAIRLINE),
                    if self.dragging_hover {
                        palette::AMBER_TOP
                    } else {
                        palette::ICE_WHITE
                    },
                    true,
                );
                // Mosaic pixel cluster inside bottom-right glass echoing in-game dialogue boxes.
                paint_mosaic_squares(
                    &painter,
                    Pos2::new(panel_rect.max.x - 16.0, panel_rect.max.y - 78.0),
                    7,
                    4,
                    9.0,
                    3.0,
                    palette::CYAN,
                );

                // Fixed internal bands inside the main panel so vertical balance holds at 1280x720.
                let inner = panel_rect.shrink2(Vec2::new(22.0, 18.0));
                let header_h = 84.0;
                let footer_h = 62.0;
                let gap = 14.0;

                let header_rect =
                    Rect::from_min_size(inner.min, Vec2::new(inner.width(), header_h));
                let footer_rect = Rect::from_min_size(
                    Pos2::new(inner.min.x, inner.max.y - footer_h),
                    Vec2::new(inner.width(), footer_h),
                );
                let body_rect = Rect::from_min_max(
                    Pos2::new(inner.min.x, header_rect.max.y + gap),
                    Pos2::new(inner.max.x, footer_rect.min.y - gap),
                );

                self.paint_header(&painter, header_rect);

                let gutter = 22.0;
                let left_w = ((body_rect.width() - gutter) * 0.525).round();
                let left_rect =
                    Rect::from_min_size(body_rect.min, Vec2::new(left_w, body_rect.height()));
                let right_rect = Rect::from_min_max(
                    Pos2::new(left_rect.max.x + gutter, body_rect.min.y),
                    body_rect.max,
                );

                // Vertical cyber divider line with diamond nodes between columns.
                let div_x = left_rect.max.x + gutter * 0.5;
                painter.line_segment(
                    [
                        Pos2::new(div_x, body_rect.min.y + 8.0),
                        Pos2::new(div_x, body_rect.max.y - 8.0),
                    ],
                    Stroke::new(1.0, palette::DIVIDER),
                );
                paint_diamond(&painter, Pos2::new(div_x, body_rect.min.y + 8.0), 4.0, palette::CYAN);
                paint_diamond(&painter, Pos2::new(div_x, body_rect.max.y - 8.0), 4.0, palette::CYAN_DIM);

                self.draw_left_column(ui, &painter, left_rect, settings, &mut actions);
                self.draw_right_column(ui, &painter, right_rect, settings);
                self.draw_footer(ui, &painter, footer_rect, can_open_library, &mut actions);
            });

        actions
    }

    fn paint_header(&self, painter: &egui::Painter, rect: Rect) {
        let pts = chamfer_points(rect, 0.0, 14.0, 0.0, 14.0);
        paint_horizontal_polygon_gradient(
            painter,
            &pts,
            rect,
            palette::HEADER_LEFT,
            palette::HEADER_RIGHT,
        );

        // Subtle diagonal cyber sheen slash bands behind the title mark.
        let clip_painter = painter.with_clip_rect(rect);
        for offset in [220.0, 268.0, 560.0] {
            let x0 = rect.min.x + offset;
            let slash = vec![
                Pos2::new(x0, rect.min.y),
                Pos2::new(x0 + 22.0, rect.min.y),
                Pos2::new(x0 - 26.0, rect.max.y),
                Pos2::new(x0 - 48.0, rect.max.y),
            ];
            clip_painter.add(Shape::Path(PathShape::convex_polygon(
                slash,
                Color32::from_rgba_unmultiplied(91, 224, 255, 16),
                Stroke::NONE,
            )));
        }

        // Outer top/side trim and dual bottom luminous bar.
        painter.add(Shape::Path(PathShape::closed_line(
            pts,
            Stroke::new(1.2, palette::CYAN_DIM),
        )));
        painter.line_segment(
            [
                Pos2::new(rect.min.x + 14.0, rect.max.y),
                Pos2::new(rect.max.x, rect.max.y),
            ],
            Stroke::new(2.0, palette::CYAN),
        );
        painter.line_segment(
            [
                Pos2::new(rect.min.x + 14.0, rect.max.y - 3.0),
                Pos2::new(rect.min.x + 250.0, rect.max.y - 3.0),
            ],
            Stroke::new(2.0, palette::AMBER_TOP),
        );

        // Left Digivice crest emblem.
        let emblem_center = Pos2::new(rect.min.x + 42.0, rect.center().y - 2.0);
        paint_recode_emblem(painter, emblem_center, 22.0);

        // Main title split: "Digimon Re:Digitize" in ice-white + "Re:Code" in luminous cyan with amber underline.
        let title_x = rect.min.x + 78.0;
        let title_y = rect.min.y + 15.0;
        let title_font = FontId::proportional(28.0);
        let prefix_galley = painter.layout_no_wrap(
            "Digimon Re:Digitize ".to_owned(),
            title_font.clone(),
            palette::TEXT_PRIMARY,
        );
        let prefix_w = prefix_galley.size().x;
        painter.galley(Pos2::new(title_x, title_y), prefix_galley, palette::TEXT_PRIMARY);

        let recode_galley = painter.layout_no_wrap("Re:Code".to_owned(), title_font, palette::CYAN);
        let recode_w = recode_galley.size().x;
        let recode_pos = Pos2::new(title_x + prefix_w, title_y);
        // Subtle glow back-pass behind Re:Code.
        painter.text(
            recode_pos + Vec2::new(1.0, 1.0),
            Align2::LEFT_TOP,
            "Re:Code",
            FontId::proportional(28.0),
            Color32::from_rgba_unmultiplied(24, 148, 198, 110),
        );
        painter.galley(recode_pos, recode_galley, palette::CYAN);
        painter.line_segment(
            [
                Pos2::new(recode_pos.x, recode_pos.y + 33.0),
                Pos2::new(recode_pos.x + recode_w, recode_pos.y + 33.0),
            ],
            Stroke::new(2.2, palette::AMBER_TOP),
        );

        // Concise subtitle below title.
        painter.text(
            Pos2::new(title_x, rect.min.y + 56.0),
            Align2::LEFT_TOP,
            "FIRST-RUN CONFIGURATION  //  Decrypted game image setup and launch preferences.",
            FontId::proportional(12.5),
            palette::TEXT_SUB,
        );

        // Right-side beveled telemetry plates echoing in-game status header chips.
        let chip_right = rect.max.x - 18.0;
        let chip_w = 304.0;
        let top_chip = Rect::from_min_size(
            Pos2::new(chip_right - chip_w, rect.min.y + 14.0),
            Vec2::new(chip_w, 26.0),
        );
        paint_chamfer_chip(
            painter,
            top_chip,
            6.0,
            Color32::from_rgb(7, 25, 44),
            Stroke::new(1.0, palette::CYAN),
        );
        painter.text(
            Pos2::new(top_chip.min.x + 12.0, top_chip.center().y),
            Align2::LEFT_CENTER,
            "TITLE ID",
            FontId::monospace(10.5),
            palette::TEXT_MUTED,
        );
        painter.text(
            Pos2::new(top_chip.max.x - 12.0, top_chip.center().y),
            Align2::RIGHT_CENTER,
            "00040000000AFC00",
            FontId::monospace(12.0),
            palette::CYAN,
        );

        let bot_y = top_chip.max.y + 6.0;
        let sub_w = (chip_w - 8.0) * 0.5;
        let prod_chip = Rect::from_min_size(Pos2::new(top_chip.min.x, bot_y), Vec2::new(sub_w, 24.0));
        let mode_chip = Rect::from_min_size(
            Pos2::new(prod_chip.max.x + 8.0, bot_y),
            Vec2::new(sub_w, 24.0),
        );
        paint_chamfer_chip(
            painter,
            prod_chip,
            5.0,
            Color32::from_rgb(7, 25, 44),
            Stroke::new(1.0, palette::CYAN_DIM),
        );
        painter.text(
            Pos2::new(prod_chip.min.x + 10.0, prod_chip.center().y),
            Align2::LEFT_CENTER,
            "CODE",
            FontId::monospace(9.5),
            palette::TEXT_MUTED,
        );
        painter.text(
            Pos2::new(prod_chip.max.x - 10.0, prod_chip.center().y),
            Align2::RIGHT_CENTER,
            "CTR-P-ADJJ",
            FontId::monospace(10.5),
            palette::ICE_WHITE,
        );

        paint_chamfer_chip(
            painter,
            mode_chip,
            5.0,
            Color32::from_rgb(28, 22, 10),
            Stroke::new(1.0, Color32::from_rgb(198, 134, 42)),
        );
        painter.text(
            Pos2::new(mode_chip.min.x + 10.0, mode_chip.center().y),
            Align2::LEFT_CENTER,
            "BUILD",
            FontId::monospace(9.5),
            Color32::from_rgb(220, 182, 122),
        );
        painter.text(
            Pos2::new(mode_chip.max.x - 10.0, mode_chip.center().y),
            Align2::RIGHT_CENTER,
            "AOT NATIVE",
            FontId::monospace(10.5),
            palette::AMBER_TOP,
        );
    }

    fn draw_left_column(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        settings: &Settings,
        actions: &mut Vec<SetupAction>,
    ) {
        let strip_h = 26.0;
        let small_gap = 8.0;
        let sec_gap = 12.0;

        // 1. Game Image section
        let rom_strip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), strip_h));
        paint_section_strip(painter, rom_strip, "GAME IMAGE", ".3DS / .CCI / .CXI / .CIA", palette::CYAN);

        let rom_card = Rect::from_min_size(
            Pos2::new(rect.min.x, rom_strip.max.y + small_gap),
            Vec2::new(rect.width(), 150.0),
        );
        let rom_stroke = if self.dragging_hover {
            Stroke::new(2.0, palette::AMBER_TOP)
        } else if self.validated.is_some() {
            Stroke::new(1.4, palette::OK_ACCENT)
        } else if self.validation_error.is_some() {
            Stroke::new(1.4, palette::ERR_ACCENT)
        } else {
            Stroke::new(1.2, palette::CYAN_DIM)
        };
        paint_chamfer_panel(
            painter,
            rom_card,
            9.0,
            palette::WELL_TOP,
            palette::WELL_BOT,
            rom_stroke,
            4.0,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 210, 240, 38)),
            if self.dragging_hover {
                palette::AMBER_TOP
            } else {
                palette::CYAN
            },
            false,
        );

        let rom_inner = rom_card.shrink2(Vec2::new(16.0, 14.0));
        let top_row_h = 34.0;
        let browse_w = 132.0;
        let browse_rect = Rect::from_min_size(
            Pos2::new(rom_inner.max.x - browse_w, rom_inner.min.y),
            Vec2::new(browse_w, top_row_h),
        );
        let file_label_rect = Rect::from_min_max(
            rom_inner.min,
            Pos2::new(browse_rect.min.x - 12.0, rom_inner.min.y + top_row_h),
        );

        painter.text(
            Pos2::new(file_label_rect.min.x, file_label_rect.min.y + 1.0),
            Align2::LEFT_TOP,
            if self.selected_rom.is_some() {
                "SELECTED CARTRIDGE IMAGE"
            } else {
                "DROP ZONE"
            },
            FontId::monospace(9.5),
            palette::TEXT_MUTED,
        );
        let path_label = match &self.selected_rom {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string()),
            None => "Drop a decrypted ROM here or click Browse ROM...".to_owned(),
        };
        let path_clipped = truncate_to_fit(
            painter,
            &path_label,
            FontId::proportional(14.0),
            file_label_rect.width(),
        );
        painter.text(
            Pos2::new(file_label_rect.min.x, file_label_rect.min.y + 14.0),
            Align2::LEFT_TOP,
            path_clipped,
            FontId::proportional(14.0),
            if self.selected_rom.is_some() {
                palette::TEXT_PRIMARY
            } else {
                palette::TEXT_SUB
            },
        );

        if chamfer_button(
            ui,
            browse_rect,
            "browse_rom_btn",
            "Browse ROM...",
            ButtonStyle::SecondaryTeal,
            true,
        )
        .clicked()
        {
            actions.push(SetupAction::BrowseRom);
        }

        // Verification / Error / Empty hint strip inside bottom of Game Image deck.
        let status_rect = Rect::from_min_max(
            Pos2::new(rom_inner.min.x, rom_inner.min.y + top_row_h + 12.0),
            rom_inner.max,
        );
        if let Some(info) = &self.validated {
            paint_chamfer_chip(
                painter,
                status_rect,
                6.0,
                palette::OK_BG,
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(68, 226, 168, 120)),
            );
            // Solid luminous left status bar.
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(status_rect.min.x + 1.0, status_rect.min.y + 6.0),
                    Vec2::new(3.5, status_rect.height() - 12.0),
                ),
                CornerRadius::ZERO,
                palette::OK_ACCENT,
            );
            let mb = info.size_bytes as f64 / (1024.0 * 1024.0);
            painter.text(
                Pos2::new(status_rect.min.x + 14.0, status_rect.min.y + 9.0),
                Align2::LEFT_TOP,
                "VERIFIED  //  DECRYPTED CTR IMAGE READY",
                FontId::monospace(11.0),
                palette::OK_ACCENT,
            );
            painter.line_segment(
                [
                    Pos2::new(status_rect.min.x + 14.0, status_rect.min.y + 28.0),
                    Pos2::new(status_rect.max.x - 14.0, status_rect.min.y + 28.0),
                ],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(68, 226, 168, 56)),
            );

            let col_w = (status_rect.width() - 52.0) * 0.5;
            let x_l = status_rect.min.x + 14.0;
            let mid_x = x_l + col_w + 12.0;
            let x_r = mid_x + 12.0;
            let y1 = status_rect.min.y + 36.0;
            let y2 = status_rect.min.y + 56.0;
            painter.line_segment(
                [Pos2::new(mid_x, y1), Pos2::new(mid_x, y2 + 12.0)],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(68, 226, 168, 56)),
            );
            draw_inline_kv(painter, x_l, y1, col_w, "PRODUCT", &info.product_code, palette::TEXT_PRIMARY);
            draw_inline_kv(painter, x_r, y1, col_w, "VERSION", &format!("v{}", info.version), palette::TEXT_PRIMARY);
            draw_inline_kv(
                painter,
                x_l,
                y2,
                col_w,
                "TITLE ID",
                &format!("{:016X}", info.program_id),
                palette::ICE_WHITE,
            );
            draw_inline_kv(
                painter,
                x_r,
                y2,
                col_w,
                "SIZE",
                &format!("{mb:.1} MB"),
                palette::ICE_WHITE,
            );
        } else if let Some(err) = &self.validation_error {
            paint_chamfer_chip(
                painter,
                status_rect,
                6.0,
                palette::ERR_BG,
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(244, 106, 96, 150)),
            );
            painter.rect_filled(
                Rect::from_min_size(
                    Pos2::new(status_rect.min.x + 1.0, status_rect.min.y + 6.0),
                    Vec2::new(3.5, status_rect.height() - 12.0),
                ),
                CornerRadius::ZERO,
                palette::ERR_ACCENT,
            );
            painter.text(
                Pos2::new(status_rect.min.x + 14.0, status_rect.min.y + 10.0),
                Align2::LEFT_TOP,
                "VALIDATION FAILED",
                FontId::monospace(11.0),
                palette::ERR_ACCENT,
            );
            let err_clip = truncate_to_fit(
                painter,
                err,
                FontId::proportional(12.0),
                status_rect.width() - 28.0,
            );
            painter.text(
                Pos2::new(status_rect.min.x + 14.0, status_rect.min.y + 32.0),
                Align2::LEFT_TOP,
                err_clip,
                FontId::proportional(12.0),
                palette::TEXT_PRIMARY,
            );
        } else {
            paint_chamfer_chip(
                painter,
                status_rect,
                6.0,
                Color32::from_rgba_unmultiplied(12, 42, 66, 140),
                Stroke::new(1.0, palette::DIVIDER),
            );
            let hint = if self.dragging_hover {
                "Release to inspect and verify your cartridge image."
            } else {
                "Expected decrypted Title ID 00040000000AFC00 (CTR-P-ADJJ)."
            };
            painter.text(
                Pos2::new(status_rect.min.x + 14.0, status_rect.center().y),
                Align2::LEFT_CENTER,
                hint,
                FontId::proportional(12.5),
                if self.dragging_hover {
                    palette::AMBER_TOP
                } else {
                    palette::TEXT_MUTED
                },
            );
        }

        // 2. Mods & Patches section
        let mod_strip = Rect::from_min_size(
            Pos2::new(rect.min.x, rom_card.max.y + sec_gap),
            Vec2::new(rect.width(), strip_h),
        );
        paint_section_strip(painter, mod_strip, "MODS & PATCHES", "OPTIONAL", palette::CYAN);

        let mod_card = Rect::from_min_size(
            Pos2::new(rect.min.x, mod_strip.max.y + small_gap),
            Vec2::new(rect.width(), 110.0),
        );
        paint_chamfer_panel(
            painter,
            mod_card,
            9.0,
            palette::WELL_TOP,
            palette::WELL_BOT,
            Stroke::new(1.1, palette::CYAN_DIM),
            4.0,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 210, 240, 32)),
            palette::CYAN_DIM,
            false,
        );

        let mod_inner = mod_card.shrink2(Vec2::new(16.0, 12.0));
        let btn_h = 30.0;
        let folder_rect = Rect::from_min_size(mod_inner.min, Vec2::new(152.0, btn_h));
        let patch_rect = Rect::from_min_size(
            Pos2::new(folder_rect.max.x + 10.0, mod_inner.min.y),
            Vec2::new(186.0, btn_h),
        );
        if chamfer_button(
            ui,
            folder_rect,
            "add_mod_folder_btn",
            "Add Mod Folder...",
            ButtonStyle::SecondaryTeal,
            true,
        )
        .clicked()
        {
            actions.push(SetupAction::AddModFolder);
        }
        if chamfer_button(
            ui,
            patch_rect,
            "add_patch_btn",
            "Add Patch (.ips / .bps)...",
            ButtonStyle::SecondaryTeal,
            true,
        )
        .clicked()
        {
            actions.push(SetupAction::AddPatchFile);
        }
        if !self.mod_paths.is_empty() {
            let clear_rect = Rect::from_min_size(
                Pos2::new(mod_inner.max.x - 74.0, mod_inner.min.y),
                Vec2::new(74.0, btn_h),
            );
            if chamfer_button(
                ui,
                clear_rect,
                "clear_mods_btn",
                "Clear",
                ButtonStyle::SubtleDanger,
                true,
            )
            .clicked()
            {
                actions.push(SetupAction::ClearMods);
            }
        }

        let list_rect = Rect::from_min_max(
            Pos2::new(mod_inner.min.x, mod_inner.min.y + btn_h + 10.0),
            mod_inner.max,
        );
        if let Some(msg) = &self.status_message {
            let clipped = truncate_to_fit(painter, msg, FontId::proportional(12.0), list_rect.width());
            painter.text(
                list_rect.min,
                Align2::LEFT_TOP,
                clipped,
                FontId::proportional(12.0),
                palette::ERR_ACCENT,
            );
        } else if self.mod_paths.is_empty() {
            paint_chamfer_chip(
                painter,
                list_rect,
                5.0,
                Color32::from_rgba_unmultiplied(10, 32, 52, 130),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(56, 152, 198, 60)),
            );
            painter.text(
                Pos2::new(list_rect.min.x + 12.0, list_rect.center().y),
                Align2::LEFT_CENTER,
                "No external mods queued. LayeredFS folders and .ips / .bps ExeFS patches are supported.",
                FontId::proportional(11.8),
                palette::TEXT_MUTED,
            );
        } else {
            let mut list_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(list_rect)
                    .layout(Layout::top_down(Align::LEFT)),
            );
            egui::ScrollArea::vertical()
                .id_salt("setup_mods_scroll")
                .max_height(list_rect.height())
                .show(&mut list_ui, |ui| {
                    for p in &self.mod_paths {
                        let line = truncate_to_fit(
                            ui.painter(),
                            &p.display().to_string(),
                            FontId::monospace(11.0),
                            list_rect.width() - 18.0,
                        );
                        ui.label(
                            RichText::new(format!("> {line}"))
                                .font(FontId::monospace(11.0))
                                .color(palette::TEXT_PRIMARY),
                        );
                    }
                });
        }

        // 3. Active Profile Summary (dynamically mirrors real Settings + SetupState)
        let summary_strip = Rect::from_min_size(
            Pos2::new(rect.min.x, mod_card.max.y + sec_gap),
            Vec2::new(rect.width(), strip_h),
        );
        paint_section_strip(
            painter,
            summary_strip,
            "ACTIVE PROFILE",
            "LIVE READOUT",
            palette::AMBER_TOP,
        );

        let summary_card = Rect::from_min_max(
            Pos2::new(rect.min.x, summary_strip.max.y + small_gap),
            rect.max,
        );
        paint_chamfer_panel(
            painter,
            summary_card,
            8.0,
            palette::WELL_TOP,
            palette::WELL_BOT,
            Stroke::new(1.0, palette::DIVIDER),
            3.0,
            Stroke::NONE,
            palette::AMBER_TOP,
            false,
        );

        let sum_in = summary_card.shrink2(Vec2::new(14.0, 10.0));
        let cols = 3.0;
        let cell_gap = 10.0;
        let cell_w = (sum_in.width() - cell_gap * (cols - 1.0)) / cols;
        let cell_h = (sum_in.height() - 8.0) * 0.5;

        let rom_val = if self.validated.is_some() {
            "READY"
        } else if self.validation_error.is_some() {
            "INVALID"
        } else {
            "PENDING"
        };
        let rom_col = if self.validated.is_some() {
            palette::OK_ACCENT
        } else if self.validation_error.is_some() {
            palette::ERR_ACCENT
        } else {
            palette::AMBER_TOP
        };
        let lang_val = match settings.decode_lang {
            DecodeTextLang::English => "ENGLISH",
            DecodeTextLang::Portuguese => "PT-BR",
            DecodeTextLang::Spanish => "ESPAÑOL",
            DecodeTextLang::Japanese => "JAPANESE",
        };
        let fps_val = if settings.decode_fps_60 {
            "60 FPS"
        } else {
            "30 FPS"
        };
        let layout_val = match settings.layout {
            Screens::SingleScreen => "SINGLE HUD",
            Screens::LargeTop => "LARGE TOP",
            Screens::SideBySide => "SIDE BY SIDE",
            Screens::Stacked => "STACKED",
            Screens::TopOnly => "TOP ONLY",
            Screens::BottomOnly => "BOTTOM ONLY",
        };
        let fmv_val = if settings.cutscene_subtitles {
            "SUBTITLES ON"
        } else {
            "SUBTITLES OFF"
        };
        let mods_val = format!("{} QUEUED", self.mod_paths.len());

        let cells = [
            ("IMAGE", rom_val, rom_col),
            ("TEXT", lang_val, palette::CYAN),
            ("RATE", fps_val, palette::TEXT_PRIMARY),
            ("LAYOUT", layout_val, palette::TEXT_PRIMARY),
            ("FMV", fmv_val, palette::ICE_WHITE),
            ("MODS", mods_val.as_str(), palette::TEXT_SUB),
        ];
        for (idx, (k, v, vc)) in cells.iter().enumerate() {
            let col = (idx % 3) as f32;
            let row = (idx / 3) as f32;
            let r = Rect::from_min_size(
                Pos2::new(sum_in.min.x + col * (cell_w + cell_gap), sum_in.min.y + row * (cell_h + 8.0)),
                Vec2::new(cell_w, cell_h),
            );
            paint_chamfer_chip(
                painter,
                r,
                4.0,
                Color32::from_rgba_unmultiplied(10, 32, 52, 165),
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(56, 152, 198, 72)),
            );
            painter.text(
                Pos2::new(r.min.x + 8.0, r.center().y),
                Align2::LEFT_CENTER,
                *k,
                FontId::monospace(9.5),
                palette::TEXT_MUTED,
            );
            painter.text(
                Pos2::new(r.max.x - 8.0, r.center().y),
                Align2::RIGHT_CENTER,
                *v,
                FontId::monospace(10.5),
                *vc,
            );
        }
    }

    fn draw_right_column(
        &mut self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        settings: &mut Settings,
    ) {
        let strip_h = 26.0;
        let small_gap = 8.0;
        let sec_gap = 12.0;

        // 1. Launch Preferences Deck
        let pref_strip = Rect::from_min_size(rect.min, Vec2::new(rect.width(), strip_h));
        paint_section_strip(
            painter,
            pref_strip,
            "LAUNCH PREFERENCES",
            "DISPLAY & LOCALE",
            palette::CYAN,
        );

        let pref_card = Rect::from_min_size(
            Pos2::new(rect.min.x, pref_strip.max.y + small_gap),
            Vec2::new(rect.width(), 272.0),
        );
        paint_chamfer_panel(
            painter,
            pref_card,
            9.0,
            palette::WELL_TOP,
            palette::WELL_BOT,
            Stroke::new(1.2, palette::CYAN_DIM),
            4.0,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(120, 210, 240, 38)),
            palette::CYAN,
            false,
        );

        let pref_in = pref_card.shrink2(Vec2::new(16.0, 10.0));
        let row_h = 50.0;
        let combo_w = (pref_in.width() * 0.56).clamp(220.0, 290.0);

        // Draw crisp row separators behind the interactive widgets.
        for r in 1..5 {
            let y = pref_in.min.y + r as f32 * row_h;
            painter.line_segment(
                [Pos2::new(pref_in.min.x, y), Pos2::new(pref_in.max.x, y)],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(52, 134, 174, 62)),
            );
        }

        // Helper closure draws left label + subtitle and allocates right-aligned widget slot.
        let mut draw_pref_row =
            |row_idx: usize, title: &str, hint: &str, widget: &mut dyn FnMut(&mut egui::Ui)| {
                let y0 = pref_in.min.y + row_idx as f32 * row_h;
                let row_rect = Rect::from_min_size(
                    Pos2::new(pref_in.min.x, y0),
                    Vec2::new(pref_in.width(), row_h),
                );
                let cy = row_rect.center().y;
                painter.text(
                    Pos2::new(row_rect.min.x + 2.0, cy - 8.0),
                    Align2::LEFT_CENTER,
                    title,
                    FontId::proportional(13.5),
                    palette::TEXT_PRIMARY,
                );
                painter.text(
                    Pos2::new(row_rect.min.x + 2.0, cy + 9.0),
                    Align2::LEFT_CENTER,
                    hint,
                    FontId::proportional(11.0),
                    palette::TEXT_MUTED,
                );
                let slot = Rect::from_min_size(
                    Pos2::new(row_rect.max.x - combo_w, cy - 14.0),
                    Vec2::new(combo_w, 28.0),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(slot)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                widget(&mut child);
            };

        draw_pref_row(0, "Game language", "In-game text and menus", &mut |ui| {
            egui::ComboBox::from_id_salt("setup_lang")
                .width(combo_w)
                .selected_text(match settings.decode_lang {
                    DecodeTextLang::English => "English (100% translated)",
                    DecodeTextLang::Portuguese => "Português (PT-BR, 100% translated)",
                    DecodeTextLang::Spanish => "Español (ES, 100% translated)",
                    DecodeTextLang::Japanese => "Japanese (original)",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut settings.decode_lang,
                        DecodeTextLang::English,
                        "English (100% translated)",
                    );
                    ui.selectable_value(
                        &mut settings.decode_lang,
                        DecodeTextLang::Portuguese,
                        "Português (PT-BR, 100% translated)",
                    );
                    ui.selectable_value(
                        &mut settings.decode_lang,
                        DecodeTextLang::Spanish,
                        "Español (ES, 100% translated)",
                    );
                    ui.selectable_value(
                        &mut settings.decode_lang,
                        DecodeTextLang::Japanese,
                        "Japanese (original)",
                    );
                });
        });

        draw_pref_row(1, "Frame rate", "Simulation tick cadence", &mut |ui| {
            egui::ComboBox::from_id_salt("setup_fps")
                .width(combo_w)
                .selected_text(if settings.decode_fps_60 {
                    "60 FPS (native delta-scaled)"
                } else {
                    "30 FPS (console original)"
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut settings.decode_fps_60,
                        true,
                        "60 FPS (native delta-scaled)",
                    );
                    ui.selectable_value(
                        &mut settings.decode_fps_60,
                        false,
                        "30 FPS (console original)",
                    );
                });
        });

        draw_pref_row(2, "Screen layout", "Dual-screen arrangement", &mut |ui| {
            egui::ComboBox::from_id_salt("setup_layout")
                .width(combo_w)
                .selected_text(settings.layout.name())
                .show_ui(ui, |ui| {
                    for layout in [
                        Screens::SingleScreen,
                        Screens::LargeTop,
                        Screens::SideBySide,
                        Screens::Stacked,
                    ] {
                        ui.selectable_value(&mut settings.layout, layout, layout.name());
                    }
                });
        });

        draw_pref_row(3, "Aspect ratio", "Top viewport projection", &mut |ui| {
            egui::ComboBox::from_id_salt("setup_aspect")
                .width(combo_w)
                .selected_text(settings.top_shape.name())
                .show_ui(ui, |ui| {
                    for shape in TopShape::ALL {
                        ui.selectable_value(&mut settings.top_shape, shape, shape.name());
                    }
                });
        });

        draw_pref_row(4, "Cutscene subtitles", "Overlay during FMV playback", &mut |ui| {
            ui.checkbox(&mut settings.cutscene_subtitles, "Show synchronized FMV subtitles");
        });

        // 2. Live Screen Schematic Preview (matches minimap / HUD wireframe aesthetic)
        let prev_strip = Rect::from_min_size(
            Pos2::new(rect.min.x, pref_card.max.y + sec_gap),
            Vec2::new(rect.width(), strip_h),
        );
        paint_section_strip(
            painter,
            prev_strip,
            "VIEWPORT SCHEMATIC",
            &format!("{}  //  {}", settings.top_shape.name(), layout_short_tag(settings.layout)),
            palette::CYAN,
        );

        let prev_card = Rect::from_min_max(
            Pos2::new(rect.min.x, prev_strip.max.y + small_gap),
            rect.max,
        );
        paint_chamfer_panel(
            painter,
            prev_card,
            8.0,
            Color32::from_rgb(5, 22, 42),
            Color32::from_rgb(4, 14, 28),
            Stroke::new(1.1, palette::CYAN_DIM),
            3.0,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(91, 224, 255, 36)),
            palette::CYAN,
            false,
        );
        paint_screen_preview(painter, prev_card.shrink2(Vec2::new(14.0, 10.0)), settings.layout, settings.top_shape);
    }

    fn draw_footer(
        &self,
        ui: &mut egui::Ui,
        painter: &egui::Painter,
        rect: Rect,
        can_open_library: bool,
        actions: &mut Vec<SetupAction>,
    ) {
        let pts = chamfer_points(rect, 0.0, 0.0, 10.0, 10.0);
        paint_vertical_polygon_gradient(
            painter,
            &pts,
            rect,
            Color32::from_rgba_premultiplied(7, 25, 44, 232),
            Color32::from_rgba_premultiplied(5, 15, 28, 240),
        );
        painter.line_segment(
            [rect.min, Pos2::new(rect.max.x, rect.min.y)],
            Stroke::new(1.4, palette::CYAN),
        );
        painter.add(Shape::Path(PathShape::closed_line(
            pts,
            Stroke::new(1.0, palette::DIVIDER),
        )));

        let inner = rect.shrink2(Vec2::new(16.0, 10.0));
        let mut legend_x = inner.min.x;

        if can_open_library {
            let lib_rect = Rect::from_min_size(
                Pos2::new(inner.min.x, inner.center().y - 17.0),
                Vec2::new(138.0, 34.0),
            );
            if chamfer_button(
                ui,
                lib_rect,
                "open_library_btn",
                "Open Library",
                ButtonStyle::SecondaryTeal,
                true,
            )
            .clicked()
            {
                actions.push(SetupAction::OpenLibrary);
            }
            legend_x = lib_rect.max.x + 18.0;
        }

        // Bottom control legend strip echoing the in-game Digivice command bar.
        let legends = [
            ("DROP", "Image File", palette::CYAN),
            ("SELECT", "Preferences", palette::CYAN),
            ("CONFIRM", "Install & Launch", palette::AMBER_TOP),
        ];
        for (key, desc, key_col) in legends {
            let key_w = painter
                .layout_no_wrap(key.to_owned(), FontId::monospace(10.0), key_col)
                .size()
                .x
                + 12.0;
            let key_rect = Rect::from_min_size(
                Pos2::new(legend_x, inner.center().y - 10.0),
                Vec2::new(key_w, 20.0),
            );
            paint_chamfer_chip(
                painter,
                key_rect,
                3.0,
                Color32::from_rgb(10, 36, 56),
                Stroke::new(1.0, key_col),
            );
            painter.text(
                key_rect.center(),
                Align2::CENTER_CENTER,
                key,
                FontId::monospace(10.0),
                key_col,
            );
            let desc_g = painter.layout_no_wrap(
                desc.to_owned(),
                FontId::proportional(12.0),
                palette::TEXT_SUB,
            );
            let desc_w = desc_g.size().x;
            painter.galley(
                Pos2::new(key_rect.max.x + 7.0, inner.center().y - desc_g.size().y * 0.5),
                desc_g,
                palette::TEXT_SUB,
            );
            legend_x = key_rect.max.x + 7.0 + desc_w + 18.0;
        }

        // Primary Digivice Amber-Orange confirm CTA.
        let ready = self.validated.is_some();
        let cta_w = 224.0;
        let cta_rect = Rect::from_min_size(
            Pos2::new(inner.max.x - cta_w, inner.center().y - 21.0),
            Vec2::new(cta_w, 42.0),
        );
        if chamfer_button(
            ui,
            cta_rect,
            "install_launch_btn",
            "Install & Launch",
            ButtonStyle::PrimaryAmber,
            ready,
        )
        .clicked()
        {
            if let Some(info) = self.validated.clone() {
                actions.push(SetupAction::InstallAndLaunch(info));
            }
        }
    }
}

/// Applies the unified Digivice cobalt-blue / cyan / amber visual theme across all
/// Re:Code egui overlays (ROM setup, library, pause menu, settings, cheats, multiplayer).
pub(crate) fn apply_digivice_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(6, 20, 36);
    visuals.window_fill = Color32::from_rgb(8, 28, 48);
    visuals.window_stroke = Stroke::new(1.2, palette::CYAN);
    visuals.window_corner_radius = CornerRadius::same(2);
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.window_shadow = egui::Shadow::NONE;

    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(8, 26, 44);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette::CYAN_DIM);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette::TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(1);

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(13, 45, 70);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(13, 45, 70);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, palette::CYAN_DIM);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, palette::TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(1);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(20, 68, 102);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(20, 68, 102);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2, palette::CYAN);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(1);

    visuals.widgets.active.bg_fill = palette::AMBER_BOT;
    visuals.widgets.active.weak_bg_fill = palette::AMBER_BOT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2, palette::AMBER_EDGE);
    visuals.widgets.active.fg_stroke = Stroke::new(1.2, palette::AMBER_INK);
    visuals.widgets.active.corner_radius = CornerRadius::same(1);

    visuals.widgets.open.bg_fill = Color32::from_rgb(20, 68, 102);
    visuals.widgets.open.bg_stroke = Stroke::new(1.2, palette::AMBER_TOP);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.open.corner_radius = CornerRadius::same(1);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(242, 140, 24, 150);
    visuals.selection.stroke = Stroke::new(1.0, palette::AMBER_EDGE);
    ctx.set_visuals(visuals);
}

fn layout_short_tag(layout: Screens) -> &'static str {
    match layout {
        Screens::SingleScreen => "SINGLE HUD",
        Screens::LargeTop => "LARGE TOP",
        Screens::SideBySide => "SIDE BY SIDE",
        Screens::Stacked => "STACKED",
        Screens::TopOnly => "TOP ONLY",
        Screens::BottomOnly => "BOTTOM ONLY",
    }
}

fn paint_backdrop(painter: &egui::Painter, rect: Rect, drag_hover: bool) {
    // Deep cobalt-teal vertical gradient sky.
    let sky = vec![
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    paint_vertical_polygon_gradient(painter, &sky, rect, palette::VOID_TOP, palette::VOID_BOT);

    // Title-screen inspired zenith cyan radial bloom and lower cobalt depth bloom.
    paint_radial_glow(
        painter,
        Pos2::new(rect.center().x, rect.min.y + rect.height() * 0.08),
        rect.width() * 0.56,
        rect.height() * 0.58,
        if drag_hover {
            Color32::from_rgba_unmultiplied(238, 146, 36, 62)
        } else {
            Color32::from_rgba_unmultiplied(
                palette::ZENITH_GLOW.r(),
                palette::ZENITH_GLOW.g(),
                palette::ZENITH_GLOW.b(),
                108,
            )
        },
        Color32::TRANSPARENT,
        36,
    );
    paint_radial_glow(
        painter,
        Pos2::new(rect.min.x + rect.width() * 0.82, rect.max.y * 0.92),
        rect.width() * 0.42,
        rect.height() * 0.46,
        Color32::from_rgba_unmultiplied(
            palette::LOWER_GLOW.r(),
            palette::LOWER_GLOW.g(),
            palette::LOWER_GLOW.b(),
            84,
        ),
        Color32::TRANSPARENT,
        28,
    );

    // Fine orthogonal digital grid with stronger major lines every 4 cells.
    let step = 32.0;
    let mut x = rect.min.x;
    let mut col = 0u32;
    while x <= rect.max.x {
        let stroke = if col % 4 == 0 {
            Stroke::new(1.0, palette::GRID_MAJOR)
        } else {
            Stroke::new(1.0, palette::GRID_MINOR)
        };
        painter.line_segment([Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)], stroke);
        x += step;
        col += 1;
    }
    let mut y = rect.min.y;
    let mut row = 0u32;
    while y <= rect.max.y {
        let stroke = if row % 4 == 0 {
            Stroke::new(1.0, palette::GRID_MAJOR)
        } else {
            Stroke::new(1.0, palette::GRID_MINOR)
        };
        painter.line_segment([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)], stroke);
        y += step;
        row += 1;
    }

    // Concentric Digivice orbital rings and gear ticks in the margins / backdrop.
    let gear_c = Pos2::new(rect.max.x - 140.0, rect.min.y + 110.0);
    paint_gear_ring(painter, gear_c, 190.0, 210.0, 24, palette::ORBIT_SOFT, palette::ORBIT_CRISP);
    paint_ring_arc(painter, gear_c, 260.0, 0.2, 5.2, 64, Stroke::new(1.2, palette::ORBIT_SOFT));

    let gear_l = Pos2::new(rect.min.x + 80.0, rect.max.y - 90.0);
    paint_gear_ring(painter, gear_l, 150.0, 166.0, 18, palette::ORBIT_SOFT, palette::ORBIT_CRISP);

    // Subtle diagonal technical stripes in top-left and bottom-right corners.
    for i in 0..5 {
        let off = i as f32 * 14.0;
        let stripe_col = if i == 0 {
            Color32::from_rgba_unmultiplied(255, 174, 58, 95)
        } else {
            Color32::from_rgba_unmultiplied(91, 224, 255, 58)
        };
        painter.line_segment(
            [
                Pos2::new(rect.min.x + off, rect.min.y + 4.0),
                Pos2::new(rect.min.x + off + 18.0, rect.min.y + 22.0),
            ],
            Stroke::new(3.0, stripe_col),
        );
        painter.line_segment(
            [
                Pos2::new(rect.max.x - off - 18.0, rect.max.y - 22.0),
                Pos2::new(rect.max.x - off, rect.max.y - 4.0),
            ],
            Stroke::new(3.0, stripe_col),
        );
    }

    // Deterministic luminous square data particles echoing the title screen.
    let motes: [(f32, f32, f32, u8); 28] = [
        (0.03, 0.14, 2.5, 140),
        (0.06, 0.31, 2.0, 90),
        (0.02, 0.56, 3.0, 155),
        (0.05, 0.78, 2.0, 110),
        (0.11, 0.06, 2.0, 130),
        (0.18, 0.03, 3.0, 0),
        (0.24, 0.96, 2.5, 120),
        (0.32, 0.04, 2.0, 110),
        (0.41, 0.97, 2.0, 100),
        (0.48, 0.02, 3.5, 175),
        (0.55, 0.05, 2.0, 135),
        (0.62, 0.96, 2.5, 115),
        (0.71, 0.03, 3.0, 150),
        (0.79, 0.05, 2.0, 105),
        (0.86, 0.02, 2.5, 145),
        (0.93, 0.12, 3.0, 160),
        (0.97, 0.28, 2.0, 120),
        (0.95, 0.44, 2.5, 140),
        (0.98, 0.62, 2.0, 100),
        (0.94, 0.79, 3.0, 150),
        (0.88, 0.95, 2.5, 130),
        (0.74, 0.97, 2.0, 95),
        (0.36, 0.95, 2.0, 125),
        (0.14, 0.95, 3.0, 140),
        (0.02, 0.23, 2.0, 85),
        (0.97, 0.18, 2.0, 90),
        (0.98, 0.88, 2.5, 120),
        (0.01, 0.89, 2.0, 100),
    ];
    for (fx, fy, sz, alpha) in motes {
        let p = Pos2::new(rect.min.x + fx * rect.width(), rect.min.y + fy * rect.height());
        let r = Rect::from_center_size(p, Vec2::splat(sz));
        painter.rect_filled(
            r,
            CornerRadius::ZERO,
            Color32::from_rgba_unmultiplied(150, 238, 255, alpha),
        );
    }

    // Subtle horizontal scanlines across backdrop.
    let mut sy = rect.min.y;
    while sy < rect.max.y {
        painter.line_segment(
            [Pos2::new(rect.min.x, sy), Pos2::new(rect.max.x, sy)],
            Stroke::new(1.0, palette::SCANLINE),
        );
        sy += 3.0;
    }
}

fn paint_hud_frame_labels(painter: &egui::Painter, full: Rect, panel: Rect) {
    let pad = 16.0;
    let arm = 22.0;
    let stroke = Stroke::new(1.5, palette::CYAN_DIM);

    // Outer viewport L-brackets.
    let l = full.min.x + pad;
    let r = full.max.x - pad;
    let t = full.min.y + pad;
    let b = full.max.y - pad;
    for seg in [
        (Pos2::new(l, t), Pos2::new(l + arm, t)),
        (Pos2::new(l, t), Pos2::new(l, t + arm)),
        (Pos2::new(r, t), Pos2::new(r - arm, t)),
        (Pos2::new(r, t), Pos2::new(r, t + arm)),
        (Pos2::new(l, b), Pos2::new(l + arm, b)),
        (Pos2::new(l, b), Pos2::new(l, b - arm)),
        (Pos2::new(r, b), Pos2::new(r - arm, b)),
        (Pos2::new(r, b), Pos2::new(r, b - arm)),
    ] {
        painter.line_segment([seg.0, seg.1], stroke);
    }

    // Top and bottom micro HUD readouts cleanly centered in outer margin bands.
    let top_y = (full.min.y + panel.min.y) * 0.5;
    let bot_y = (panel.max.y + full.max.y) * 0.5;
    painter.text(
        Pos2::new(panel.min.x + 18.0, top_y),
        Align2::LEFT_CENTER,
        "SYS.INIT  //  RE:CODE TERMINAL",
        FontId::monospace(10.0),
        palette::CYAN_DIM,
    );
    painter.text(
        Pos2::new(panel.max.x - 18.0, top_y),
        Align2::RIGHT_CENTER,
        format!("VIEW  //  {}x{}", full.width().round() as i32, full.height().round() as i32),
        FontId::monospace(10.0),
        palette::CYAN_DIM,
    );
    painter.text(
        Pos2::new(panel.min.x + 18.0, bot_y),
        Align2::LEFT_CENTER,
        "DIGIMON RE:DIGITIZE RE:CODE  //  NATIVE WINDOWS X86_64 PORT",
        FontId::monospace(10.0),
        palette::TEXT_MUTED,
    );
    painter.text(
        Pos2::new(panel.max.x - 18.0, bot_y),
        Align2::RIGHT_CENTER,
        "CTR-P-ADJJ  |  00040000000AFC00",
        FontId::monospace(10.0),
        palette::TEXT_MUTED,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_chamfer_panel(
    painter: &egui::Painter,
    rect: Rect,
    cut: f32,
    fill_top: Color32,
    fill_bot: Color32,
    outer_stroke: Stroke,
    inner_inset: f32,
    inner_stroke: Stroke,
    corner_accent: Color32,
    outer_glow: bool,
) {
    let pts = chamfer_points(rect, cut, cut, cut, cut);
    if outer_glow {
        let glow_rect = rect.expand(3.0);
        let glow_pts = chamfer_points(glow_rect, cut + 2.0, cut + 2.0, cut + 2.0, cut + 2.0);
        painter.add(Shape::Path(PathShape::closed_line(
            glow_pts,
            Stroke::new(
                6.0,
                Color32::from_rgba_unmultiplied(
                    outer_stroke.color.r(),
                    outer_stroke.color.g(),
                    outer_stroke.color.b(),
                    34,
                ),
            ),
        )));
    }
    paint_vertical_polygon_gradient(painter, &pts, rect, fill_top, fill_bot);
    painter.add(Shape::Path(PathShape::closed_line(pts, outer_stroke)));

    if inner_inset > 0.0 && inner_stroke.width > 0.0 && inner_stroke.color.a() > 0 {
        let in_rect = rect.shrink(inner_inset);
        let in_cut = (cut - inner_inset * 0.6).max(2.0);
        let in_pts = chamfer_points(in_rect, in_cut, in_cut, in_cut, in_cut);
        painter.add(Shape::Path(PathShape::closed_line(in_pts, inner_stroke)));
    }

    // Bright corner bevel accent ticks reinforcing the chamfered edges.
    let tick = (cut * 0.95).clamp(6.0, 16.0);
    let accent_stroke = Stroke::new(2.2, corner_accent);
    // Top-left bevel
    painter.line_segment(
        [
            Pos2::new(rect.min.x, rect.min.y + cut),
            Pos2::new(rect.min.x + cut, rect.min.y),
        ],
        accent_stroke,
    );
    painter.line_segment(
        [
            Pos2::new(rect.min.x + cut, rect.min.y),
            Pos2::new(rect.min.x + cut + tick, rect.min.y),
        ],
        accent_stroke,
    );
    // Bottom-right bevel
    painter.line_segment(
        [
            Pos2::new(rect.max.x, rect.max.y - cut),
            Pos2::new(rect.max.x - cut, rect.max.y),
        ],
        accent_stroke,
    );
    painter.line_segment(
        [
            Pos2::new(rect.max.x - cut, rect.max.y),
            Pos2::new(rect.max.x - cut - tick, rect.max.y),
        ],
        accent_stroke,
    );
}

fn paint_chamfer_chip(painter: &egui::Painter, rect: Rect, cut: f32, fill: Color32, stroke: Stroke) {
    let pts = chamfer_points(rect, cut, 0.0, cut, 0.0);
    painter.add(Shape::Path(PathShape::convex_polygon(pts, fill, stroke)));
}

fn paint_section_strip(
    painter: &egui::Painter,
    rect: Rect,
    title: &str,
    tag: &str,
    accent: Color32,
) {
    let bar_w = (rect.width() * 0.48).clamp(168.0, 260.0);
    let slant = 12.0;
    let bar = vec![
        Pos2::new(rect.min.x, rect.min.y),
        Pos2::new(rect.min.x + bar_w, rect.min.y),
        Pos2::new(rect.min.x + bar_w - slant, rect.max.y),
        Pos2::new(rect.min.x, rect.max.y),
    ];
    paint_horizontal_polygon_gradient(painter, &bar, rect, palette::STRIP_FILL, palette::STRIP_TAIL);
    painter.add(Shape::Path(PathShape::closed_line(
        bar,
        Stroke::new(1.0, palette::CYAN_DIM),
    )));

    // Solid luminous left notch.
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(4.0, rect.height())),
        CornerRadius::ZERO,
        accent,
    );
    // Diamond glyph + section title.
    let dc = Pos2::new(rect.min.x + 16.0, rect.center().y);
    paint_diamond(painter, dc, 4.0, accent);
    painter.text(
        Pos2::new(rect.min.x + 28.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::monospace(12.5),
        palette::TEXT_PRIMARY,
    );

    // Extending horizontal rule + right-aligned tag.
    painter.line_segment(
        [
            Pos2::new(rect.min.x + bar_w - slant + 4.0, rect.max.y - 1.0),
            Pos2::new(rect.max.x, rect.max.y - 1.0),
        ],
        Stroke::new(1.2, palette::CYAN_DIM),
    );
    painter.text(
        Pos2::new(rect.max.x - 2.0, rect.center().y + 1.0),
        Align2::RIGHT_CENTER,
        tag,
        FontId::monospace(10.0),
        palette::TEXT_MUTED,
    );
}

fn paint_recode_emblem(painter: &egui::Painter, c: Pos2, r: f32) {
    // Outer chamfered octagon crest.
    let outer = Rect::from_center_size(c, Vec2::splat(r * 2.0));
    let outer_pts = chamfer_points(outer, r * 0.42, r * 0.42, r * 0.42, r * 0.42);
    painter.add(Shape::Path(PathShape::convex_polygon(
        outer_pts,
        Color32::from_rgb(8, 34, 56),
        Stroke::new(1.6, palette::CYAN),
    )));
    // Left and right cyan chevron wings.
    let left_wing = vec![
        Pos2::new(c.x - r * 0.58, c.y),
        Pos2::new(c.x - r * 0.14, c.y - r * 0.46),
        Pos2::new(c.x - r * 0.04, c.y - r * 0.28),
        Pos2::new(c.x - r * 0.30, c.y),
        Pos2::new(c.x - r * 0.04, c.y + r * 0.28),
        Pos2::new(c.x - r * 0.14, c.y + r * 0.46),
    ];
    let right_wing = vec![
        Pos2::new(c.x + r * 0.58, c.y),
        Pos2::new(c.x + r * 0.14, c.y - r * 0.46),
        Pos2::new(c.x + r * 0.04, c.y - r * 0.28),
        Pos2::new(c.x + r * 0.30, c.y),
        Pos2::new(c.x + r * 0.04, c.y + r * 0.28),
        Pos2::new(c.x + r * 0.14, c.y + r * 0.46),
    ];
    painter.add(Shape::Path(PathShape::convex_polygon(
        vec![left_wing[0], left_wing[1], left_wing[2], left_wing[3]],
        palette::CYAN,
        Stroke::NONE,
    )));
    painter.add(Shape::Path(PathShape::convex_polygon(
        vec![left_wing[0], left_wing[3], left_wing[4], left_wing[5]],
        palette::ICE_WHITE,
        Stroke::NONE,
    )));
    painter.add(Shape::Path(PathShape::convex_polygon(
        vec![right_wing[0], right_wing[1], right_wing[2], right_wing[3]],
        palette::CYAN,
        Stroke::NONE,
    )));
    painter.add(Shape::Path(PathShape::convex_polygon(
        vec![right_wing[0], right_wing[3], right_wing[4], right_wing[5]],
        palette::ICE_WHITE,
        Stroke::NONE,
    )));
    // Glowing amber inner core diamond.
    paint_diamond(painter, c, r * 0.28, palette::AMBER_TOP);
    paint_diamond(painter, c, r * 0.12, palette::AMBER_EDGE);
}

fn paint_screen_preview(
    painter: &egui::Painter,
    rect: Rect,
    layout: Screens,
    shape: TopShape,
) {
    // Minimap-style cobalt fine grid behind schematic.
    let clip = painter.with_clip_rect(rect);
    let step = 16.0;
    let mut x = rect.min.x;
    while x <= rect.max.x {
        clip.line_segment(
            [Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(46, 128, 198, 42)),
        );
        x += step;
    }
    let mut y = rect.min.y;
    while y <= rect.max.y {
        clip.line_segment(
            [Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(46, 128, 198, 42)),
        );
        y += step;
    }

    let top_aspect = shape.width() / 240.0;
    let bot_aspect = 320.0 / 240.0;
    let area = rect.shrink2(Vec2::new(18.0, 4.0));
    let avail_h = area.height();

    let (top_rect, bot_rect) = match layout {
        Screens::SingleScreen => {
            let h = avail_h.min(area.width() * 0.56 / top_aspect.max(1.0));
            let w = (h * top_aspect).min(area.width() * 0.72);
            let t = Rect::from_center_size(Pos2::new(area.center().x, area.center().y), Vec2::new(w, w / top_aspect));
            let pip_w = t.width() * 0.25;
            let pip_h = pip_w / bot_aspect;
            let b = Rect::from_min_size(
                Pos2::new(t.max.x - pip_w - 6.0, t.min.y + 6.0),
                Vec2::new(pip_w, pip_h),
            );
            (Some(t), Some(b))
        }
        Screens::LargeTop => {
            let h = avail_h;
            let t_w = (h * top_aspect).min(area.width() * 0.62);
            let b_w = (h * 0.54 * bot_aspect).min(area.width() * 0.30);
            let total = t_w + 8.0 + b_w;
            let x0 = area.center().x - total * 0.5;
            let t = Rect::from_min_size(
                Pos2::new(x0, area.center().y - (t_w / top_aspect) * 0.5),
                Vec2::new(t_w, t_w / top_aspect),
            );
            let b_h = b_w / bot_aspect;
            let b = Rect::from_min_size(
                Pos2::new(t.max.x + 8.0, t.max.y - b_h),
                Vec2::new(b_w, b_h),
            );
            (Some(t), Some(b))
        }
        Screens::SideBySide => {
            let h = avail_h * 0.88;
            let t_w = h * top_aspect;
            let b_w = h * bot_aspect;
            let scale = (area.width() * 0.9 / (t_w + 8.0 + b_w)).min(1.0);
            let (tw, bh, bw, th) = (t_w * scale, h * scale, b_w * scale, h * scale);
            let total = tw + 8.0 + bw;
            let x0 = area.center().x - total * 0.5;
            let t = Rect::from_min_size(Pos2::new(x0, area.center().y - th * 0.5), Vec2::new(tw, th));
            let b = Rect::from_min_size(Pos2::new(t.max.x + 8.0, area.center().y - bh * 0.5), Vec2::new(bw, bh));
            (Some(t), Some(b))
        }
        Screens::Stacked => {
            let sh = (avail_h - 6.0) * 0.5;
            let tw = sh * top_aspect;
            let bw = sh * bot_aspect;
            let t = Rect::from_center_size(Pos2::new(area.center().x, area.min.y + sh * 0.5), Vec2::new(tw, sh));
            let b = Rect::from_center_size(Pos2::new(area.center().x, t.max.y + 6.0 + sh * 0.5), Vec2::new(bw, sh));
            (Some(t), Some(b))
        }
        Screens::TopOnly => {
            let h = avail_h;
            let w = (h * top_aspect).min(area.width() * 0.72);
            (
                Some(Rect::from_center_size(area.center(), Vec2::new(w, w / top_aspect))),
                None,
            )
        }
        Screens::BottomOnly => {
            let h = avail_h;
            let w = h * bot_aspect;
            (
                None,
                Some(Rect::from_center_size(area.center(), Vec2::new(w, h))),
            )
        }
    };

    if let Some(t) = top_rect {
        painter.rect_filled(t, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(36, 134, 188, 66));
        painter.rect_stroke(t, CornerRadius::ZERO, Stroke::new(1.5, palette::CYAN), StrokeKind::Inside);
        if matches!(layout, Screens::SingleScreen) {
            painter.text(
                Pos2::new(t.min.x + 8.0, t.max.y - 6.0),
                Align2::LEFT_BOTTOM,
                format!("TOP {}", shape.name()),
                FontId::monospace(10.0),
                palette::ICE_WHITE,
            );
        } else {
            painter.text(
                t.center(),
                Align2::CENTER_CENTER,
                format!("TOP {}", shape.name()),
                FontId::monospace(10.0),
                palette::ICE_WHITE,
            );
        }
    }
    if let Some(b) = bot_rect {
        painter.rect_filled(b, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(242, 140, 24, 58));
        painter.rect_stroke(b, CornerRadius::ZERO, Stroke::new(1.3, palette::AMBER_TOP), StrokeKind::Inside);
        let lbl = if matches!(layout, Screens::SingleScreen) {
            "HUD"
        } else {
            "BOTTOM"
        };
        painter.text(
            b.center(),
            Align2::CENTER_CENTER,
            lbl,
            FontId::monospace(8.5),
            palette::AMBER_EDGE,
        );
    }

    // Small axis markers in corners of schematic matching the in-game minimap.
    painter.text(
        Pos2::new(rect.min.x + 2.0, rect.min.y + 1.0),
        Align2::LEFT_TOP,
        "MAP.PREVIEW",
        FontId::monospace(9.5),
        Color32::from_rgb(91, 200, 236),
    );
    painter.text(
        Pos2::new(rect.max.x - 2.0, rect.max.y - 1.0),
        Align2::RIGHT_BOTTOM,
        "1:1 RATIO",
        FontId::monospace(9.0),
        palette::TEXT_MUTED,
    );
}

fn chamfer_button(
    ui: &mut egui::Ui,
    rect: Rect,
    id_salt: &str,
    text: &str,
    style: ButtonStyle,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(rect, Id::new(id_salt), sense);
    let hovered = enabled && resp.hovered();
    let pressed = enabled && resp.is_pointer_button_down_on();

    let painter = ui.painter();
    let cut = match style {
        ButtonStyle::PrimaryAmber => 9.0,
        _ => 6.0,
    };
    let pts = chamfer_points(rect, cut, 0.0, cut, 0.0);

    let (top, bot, border, fg, glow) = if !enabled {
        (
            palette::BTN_OFF_FILL,
            palette::BTN_OFF_FILL,
            palette::BTN_OFF_EDGE,
            palette::BTN_OFF_TEXT,
            None,
        )
    } else {
        match style {
            ButtonStyle::PrimaryAmber => {
                if pressed {
                    (
                        palette::AMBER_BOT,
                        palette::AMBER_TOP,
                        Color32::WHITE,
                        palette::AMBER_INK,
                        Some(Color32::from_rgba_unmultiplied(255, 174, 58, 72)),
                    )
                } else if hovered {
                    (
                        palette::AMBER_HOVER_TOP,
                        palette::AMBER_HOVER_BOT,
                        Color32::WHITE,
                        palette::AMBER_INK,
                        Some(Color32::from_rgba_unmultiplied(255, 186, 78, 86)),
                    )
                } else {
                    (
                        palette::AMBER_TOP,
                        palette::AMBER_BOT,
                        palette::AMBER_EDGE,
                        palette::AMBER_INK,
                        Some(Color32::from_rgba_unmultiplied(245, 146, 30, 56)),
                    )
                }
            }
            ButtonStyle::SecondaryTeal => {
                if pressed {
                    (
                        palette::CYAN,
                        palette::BTN_TEAL_TOP,
                        Color32::WHITE,
                        palette::AMBER_INK,
                        None,
                    )
                } else if hovered {
                    (
                        palette::BTN_TEAL_HOVER_TOP,
                        palette::BTN_TEAL_HOVER_BOT,
                        palette::CYAN,
                        Color32::WHITE,
                        Some(Color32::from_rgba_unmultiplied(91, 224, 255, 36)),
                    )
                } else {
                    (
                        palette::BTN_TEAL_TOP,
                        palette::BTN_TEAL_BOT,
                        palette::BTN_TEAL_EDGE,
                        palette::TEXT_PRIMARY,
                        None,
                    )
                }
            }
            ButtonStyle::SubtleDanger => {
                if hovered || pressed {
                    (
                        Color32::from_rgb(138, 42, 42),
                        palette::DANGER_TOP,
                        Color32::WHITE,
                        Color32::WHITE,
                        None,
                    )
                } else {
                    (
                        palette::DANGER_TOP,
                        palette::DANGER_BOT,
                        palette::DANGER_EDGE,
                        palette::TEXT_PRIMARY,
                        None,
                    )
                }
            }
        }
    };

    if let Some(glow_col) = glow {
        let gpts = chamfer_points(rect.expand(2.5), cut + 1.5, 0.0, cut + 1.5, 0.0);
        painter.add(Shape::Path(PathShape::closed_line(gpts, Stroke::new(4.5, glow_col))));
    }
    paint_vertical_polygon_gradient(painter, &pts, rect, top, bot);
    painter.add(Shape::Path(PathShape::closed_line(
        pts,
        Stroke::new(if matches!(style, ButtonStyle::PrimaryAmber) { 1.6 } else { 1.2 }, border),
    )));

    let font = match style {
        ButtonStyle::PrimaryAmber => FontId::proportional(15.5),
        _ => FontId::proportional(12.5),
    };
    if matches!(style, ButtonStyle::PrimaryAmber) {
        let g = painter.layout_no_wrap(text.to_owned(), font.clone(), fg);
        let total_w = g.size().x + 18.0;
        let start_x = rect.center().x - total_w * 0.5;
        let tri_c = Pos2::new(start_x + 5.0, rect.center().y + 0.5);
        painter.add(Shape::Path(PathShape::convex_polygon(
            vec![
                Pos2::new(tri_c.x - 4.0, tri_c.y - 5.5),
                Pos2::new(tri_c.x + 5.0, tri_c.y),
                Pos2::new(tri_c.x - 4.0, tri_c.y + 5.5),
            ],
            fg,
            Stroke::NONE,
        )));
        let text_pos = Pos2::new(start_x + 16.0, rect.center().y - g.size().y * 0.5);
        // Subtle crisp double-pass weight for primary CTA readability.
        painter.text(
            Pos2::new(start_x + 16.5, rect.center().y),
            Align2::LEFT_CENTER,
            text,
            font,
            fg,
        );
        painter.galley(text_pos, g, fg);
    } else {
        painter.text(rect.center(), Align2::CENTER_CENTER, text, font, fg);
    }
    resp
}

fn draw_inline_kv(
    painter: &egui::Painter,
    x: f32,
    y: f32,
    width: f32,
    key: &str,
    value: &str,
    val_col: Color32,
) {
    painter.text(
        Pos2::new(x, y),
        Align2::LEFT_TOP,
        key,
        FontId::monospace(10.0),
        palette::TEXT_MUTED,
    );
    painter.text(
        Pos2::new(x + width, y),
        Align2::RIGHT_TOP,
        value,
        FontId::monospace(11.0),
        val_col,
    );
}

fn truncate_to_fit(painter: &egui::Painter, text: &str, font: FontId, max_w: f32) -> String {
    if painter
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE)
        .size()
        .x
        <= max_w
    {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let cand: String = chars[..mid].iter().copied().chain("...".chars()).collect();
        if painter
            .layout_no_wrap(cand, font.clone(), Color32::WHITE)
            .size()
            .x
            <= max_w
        {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().copied().chain("...".chars()).collect()
}

fn chamfer_points(rect: Rect, cut_tl: f32, cut_tr: f32, cut_br: f32, cut_bl: f32) -> Vec<Pos2> {
    let mut pts = Vec::with_capacity(8);
    if cut_tl > 0.0 {
        pts.push(Pos2::new(rect.min.x + cut_tl, rect.min.y));
    } else {
        pts.push(rect.left_top());
    }
    if cut_tr > 0.0 {
        pts.push(Pos2::new(rect.max.x - cut_tr, rect.min.y));
        pts.push(Pos2::new(rect.max.x, rect.min.y + cut_tr));
    } else {
        pts.push(rect.right_top());
    }
    if cut_br > 0.0 {
        pts.push(Pos2::new(rect.max.x, rect.max.y - cut_br));
        pts.push(Pos2::new(rect.max.x - cut_br, rect.max.y));
    } else {
        pts.push(rect.right_bottom());
    }
    if cut_bl > 0.0 {
        pts.push(Pos2::new(rect.min.x + cut_bl, rect.max.y));
        pts.push(Pos2::new(rect.min.x, rect.max.y - cut_bl));
    } else {
        pts.push(rect.left_bottom());
    }
    if cut_tl > 0.0 {
        pts.push(Pos2::new(rect.min.x, rect.min.y + cut_tl));
    }
    pts
}

fn paint_vertical_polygon_gradient(
    painter: &egui::Painter,
    pts: &[Pos2],
    bounds: Rect,
    top: Color32,
    bot: Color32,
) {
    if pts.len() < 3 {
        return;
    }
    let h = bounds.height().max(1.0);
    let mut mesh = Mesh::default();
    for &p in pts {
        let t = ((p.y - bounds.min.y) / h).clamp(0.0, 1.0);
        mesh.vertices.push(Vertex {
            pos: p,
            uv: WHITE_UV,
            color: lerp_color(top, bot, t),
        });
    }
    for i in 1..(pts.len() as u32 - 1) {
        mesh.indices.extend_from_slice(&[0, i, i + 1]);
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_horizontal_polygon_gradient(
    painter: &egui::Painter,
    pts: &[Pos2],
    bounds: Rect,
    left: Color32,
    right: Color32,
) {
    if pts.len() < 3 {
        return;
    }
    let w = bounds.width().max(1.0);
    let mut mesh = Mesh::default();
    for &p in pts {
        let t = ((p.x - bounds.min.x) / w).clamp(0.0, 1.0);
        mesh.vertices.push(Vertex {
            pos: p,
            uv: WHITE_UV,
            color: lerp_color(left, right, t),
        });
    }
    for i in 1..(pts.len() as u32 - 1) {
        mesh.indices.extend_from_slice(&[0, i, i + 1]);
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_radial_glow(
    painter: &egui::Painter,
    center: Pos2,
    rx: f32,
    ry: f32,
    inner: Color32,
    outer: Color32,
    segments: usize,
) {
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: WHITE_UV,
        color: inner,
    });
    for i in 0..=segments {
        let a = (i as f32 / segments as f32) * std::f32::consts::TAU;
        mesh.vertices.push(Vertex {
            pos: Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry),
            uv: WHITE_UV,
            color: outer,
        });
    }
    for i in 1..=(segments as u32) {
        mesh.indices.extend_from_slice(&[0, i, i + 1]);
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_gear_ring(
    painter: &egui::Painter,
    center: Pos2,
    r_inner: f32,
    r_outer: f32,
    teeth: usize,
    soft: Color32,
    crisp: Color32,
) {
    paint_ring_arc(painter, center, r_inner, 0.0, std::f32::consts::TAU, 64, Stroke::new(1.5, crisp));
    paint_ring_arc(painter, center, r_inner - 14.0, 0.0, std::f32::consts::TAU, 64, Stroke::new(4.0, soft));
    for i in 0..teeth {
        let a = (i as f32 / teeth as f32) * std::f32::consts::TAU;
        let p0 = Pos2::new(center.x + a.cos() * r_inner, center.y + a.sin() * r_inner);
        let p1 = Pos2::new(center.x + a.cos() * r_outer, center.y + a.sin() * r_outer);
        painter.line_segment([p0, p1], Stroke::new(if i % 3 == 0 { 6.0 } else { 2.5 }, soft));
    }
}

fn paint_ring_arc(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    a0: f32,
    a1: f32,
    segs: usize,
    stroke: Stroke,
) {
    let mut prev = Pos2::new(center.x + a0.cos() * radius, center.y + a0.sin() * radius);
    for i in 1..=segs {
        let a = a0 + (a1 - a0) * (i as f32 / segs as f32);
        let cur = Pos2::new(center.x + a.cos() * radius, center.y + a.sin() * radius);
        painter.line_segment([prev, cur], stroke);
        prev = cur;
    }
}

fn paint_mosaic_squares(
    painter: &egui::Painter,
    bottom_right: Pos2,
    cols: usize,
    rows: usize,
    cell: f32,
    gap: f32,
    base: Color32,
) {
    let step = cell + gap;
    for r in 0..rows {
        for c in 0..cols {
            let hash = (r * 31 + c * 17 + 7) % 11;
            let weight = (c + r) as f32 / (cols + rows - 2).max(1) as f32;
            if hash < 3 && weight < 0.7 {
                continue;
            }
            let alpha = (weight * 48.0 + (hash as f32 * 2.5)).clamp(8.0, 56.0) as u8;
            let x = bottom_right.x - (cols - c) as f32 * step;
            let y = bottom_right.y - (rows - r) as f32 * step;
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(x, y), Vec2::splat(cell)),
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha),
            );
        }
    }
}

fn paint_diamond(painter: &egui::Painter, c: Pos2, r: f32, color: Color32) {
    let pts = vec![
        Pos2::new(c.x, c.y - r),
        Pos2::new(c.x + r, c.y),
        Pos2::new(c.x, c.y + r),
        Pos2::new(c.x - r, c.y),
    ];
    painter.add(Shape::Path(PathShape::convex_polygon(pts, color, Stroke::NONE)));
}

#[inline]
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let inv = 1.0 - t;
    let r = (a.r() as f32 * inv + b.r() as f32 * t).round().clamp(0.0, 255.0) as u8;
    let g = (a.g() as f32 * inv + b.g() as f32 * t).round().clamp(0.0, 255.0) as u8;
    let bl = (a.b() as f32 * inv + b.b() as f32 * t).round().clamp(0.0, 255.0) as u8;
    let al = (a.a() as f32 * inv + b.a() as f32 * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(r, g, bl, al)
}

pub fn validate_decode_rom(path: &Path) -> Result<ValidatedRomInfo, String> {
    if !path.is_file() {
        return Err(format!("ROM file not found: {}", path.display()));
    }
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("Cannot read metadata for '{}': {e}", path.display()))?;
    let title = zakuro_fs::Title::load(path)
        .map_err(|e| format!("Invalid or encrypted 3DS image: {e}"))?;
    let program_id = title.program_id();
    if program_id != DECODE_PROGRAM_ID {
        return Err(format!(
            "Title ID mismatch: expected {:016X} (CTR-P-ADJJ), got {:016X}",
            DECODE_PROGRAM_ID, program_id
        ));
    }
    if !title.ncch.is_decrypted() {
        return Err("NCCH NoCrypto flag is false. Supply a decrypted 3DS cartridge dump.".to_owned());
    }
    title
        .code()
        .map_err(|e| format!("ExeFS .code decompression failed: {e}"))?;
    Ok(ValidatedRomInfo {
        path: clean_canonical_path(path).unwrap_or_else(|_| path.to_path_buf()),
        product_code: title.ncch.product_code.clone(),
        version: title.ncch.version,
        program_id,
        size_bytes: meta.len(),
    })
}

pub fn install_from_setup(
    info: &ValidatedRomInfo,
    data_dir: &Path,
    lang: DecodeTextLang,
    mod_paths: &[PathBuf],
) -> Result<(), String> {
    std::fs::create_dir_all(data_dir)
        .map_err(|e| format!("Cannot create data directory '{}': {e}", data_dir.display()))?;
    let mod_root = data_dir.join("mods").join(DECODE_MOD_ID_DIR);
    let exefs_dir = mod_root.join("exefs");
    let romfs_dir = mod_root.join("romfs");
    std::fs::create_dir_all(&exefs_dir).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&romfs_dir).map_err(|e| e.to_string())?;

    std::fs::write(
        data_dir.join("installed_rom.txt"),
        format!("{}\n", info.path.display()),
    )
    .map_err(|e| format!("Failed to save installed_rom.txt: {e}"))?;
    std::fs::write(data_dir.join("lang.txt"), format!("{}\n", lang.code_str()))
        .map_err(|e| format!("Failed to save lang.txt: {e}"))?;

    for src in mod_paths {
        if !src.exists() {
            continue;
        }
        if src.is_dir() {
            let has_layered = src.join("romfs").is_dir() || src.join("exefs").is_dir();
            let dst = if has_layered { &mod_root } else { &romfs_dir };
            copy_dir_recursive(src, dst)?;
        } else {
            let ext = src
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let dest = if ext == "ips" {
                exefs_dir.join("code.ips")
            } else if ext == "bps" {
                exefs_dir.join("code.bps")
            } else {
                continue;
            };
            std::fs::copy(src, &dest)
                .map_err(|e| format!("Failed to copy patch '{}': {e}", src.display()))?;
        }
    }
    Ok(())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let sp = entry.path();
        let dp = dst.join(entry.file_name());
        let ft = entry.file_type().map_err(|e| e.to_string())?;
        if ft.is_dir() {
            copy_dir_recursive(&sp, &dp)?;
        } else if ft.is_file() {
            std::fs::copy(&sp, &dp).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn clean_canonical_path(path: &Path) -> Result<PathBuf, String> {
    let canon = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        let s = canon.to_string_lossy();
        if let Some(stripped) = s.strip_prefix(r"\\?\") {
            if !stripped.starts_with(r"UNC\") {
                return Ok(PathBuf::from(stripped));
            }
        }
    }
    Ok(canon)
}

/// Renders the First-Run Setup UI offscreen via `egui` and a software triangle rasterizer
/// (no OS window created, zero focus steal) and saves a crisp PNG for QA verification.
pub fn render_setup_ui_to_png(out_path: &Path, sample_rom: Option<&Path>) -> Result<(), String> {
    let width = 1280u32;
    let height = 720u32;
    let ctx = egui::Context::default();
    let mut setup = SetupState::default();
    if let Some(rom) = sample_rom {
        if rom.is_file() {
            setup.validate_and_select_rom(rom.to_path_buf());
        }
    }
    if setup.validated.is_none() {
        setup.selected_rom = Some(PathBuf::from("Digimon World Re-Digitize Decode (Japan).3ds"));
        setup.validated = Some(ValidatedRomInfo {
            path: PathBuf::from("Digimon World Re-Digitize Decode (Japan).3ds"),
            product_code: "CTR-P-ADJJ".to_owned(),
            version: 2,
            program_id: DECODE_PROGRAM_ID,
            size_bytes: 1_073_741_824,
        });
    }
    let mut settings = Settings {
        layout: Screens::SingleScreen,
        top_shape: TopShape::Wide16x9,
        decode_lang: DecodeTextLang::English,
        decode_fps_60: true,
        cutscene_subtitles: true,
        ..Settings::default()
    };

    let screen_rect =
        egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(width as f32, height as f32));
    let mut font_atlas =
        std::collections::HashMap::<egui::TextureId, (u32, u32, Vec<[u8; 4]>)>::new();
    let mut last_shapes = Vec::new();
    for _ in 0..3 {
        let raw = egui::RawInput {
            screen_rect: Some(screen_rect),
            ..Default::default()
        };
        let out = ctx.run_ui(raw, |ui| {
            let _ = setup.draw(ui, &mut settings, false);
        });
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                let egui::ImageData::Color(img) = &delta.image;
                let (tw, th) = (img.width() as u32, img.height() as u32);
                let entry = font_atlas
                    .entry(*id)
                    .or_insert_with(|| (tw, th, vec![[0u8; 4]; (tw * th) as usize]));
                let [ox, oy] = delta.pos.unwrap_or([0, 0]);
                if delta.pos.is_none() && (entry.0 != tw || entry.1 != th) {
                    *entry = (tw, th, vec![[0u8; 4]; (tw * th) as usize]);
                }
                for y in 0..th {
                    for x in 0..tw {
                        let px = img.pixels[(y * tw + x) as usize].to_array();
                        let dx = ox as u32 + x;
                        let dy = oy as u32 + y;
                        if dx < entry.0 && dy < entry.1 {
                            entry.2[(dy * entry.0 + dx) as usize] = px;
                        }
                    }
                }
            }
        }
        last_shapes = out.shapes;
    }

    let primitives = ctx.tessellate(last_shapes, 1.0);
    let mut canvas = vec![0u8; (width * height * 4) as usize];
    for px in canvas.chunks_exact_mut(4) {
        px.copy_from_slice(&[5, 16, 34, 255]);
    }

    for clipped in primitives {
        let egui::epaint::Primitive::Mesh(mesh) = clipped.primitive else {
            continue;
        };
        let Some((tw, th, tex)) = font_atlas.get(&mesh.texture_id) else {
            continue;
        };
        let clip_x0 = (clipped.clip_rect.min.x.floor().max(0.0) as i32).min(width as i32);
        let clip_y0 = (clipped.clip_rect.min.y.floor().max(0.0) as i32).min(height as i32);
        let clip_x1 = (clipped.clip_rect.max.x.ceil().max(0.0) as i32).min(width as i32);
        let clip_y1 = (clipped.clip_rect.max.y.ceil().max(0.0) as i32).min(height as i32);

        for tri in mesh.indices.chunks_exact(3) {
            let v0 = mesh.vertices[tri[0] as usize];
            let v1 = mesh.vertices[tri[1] as usize];
            let v2 = mesh.vertices[tri[2] as usize];
            let area = edge(v0.pos, v1.pos, v2.pos);
            if area.abs() < 1e-4 {
                continue;
            }
            let min_x = v0.pos.x.min(v1.pos.x).min(v2.pos.x).floor() as i32;
            let max_x = v0.pos.x.max(v1.pos.x).max(v2.pos.x).ceil() as i32;
            let min_y = v0.pos.y.min(v1.pos.y).min(v2.pos.y).floor() as i32;
            let max_y = v0.pos.y.max(v1.pos.y).max(v2.pos.y).ceil() as i32;
            let x0 = min_x.max(clip_x0);
            let x1 = max_x.min(clip_x1 - 1);
            let y0 = min_y.max(clip_y0);
            let y1 = max_y.min(clip_y1 - 1);
            if x0 > x1 || y0 > y1 {
                continue;
            }
            let inv_area = 1.0 / area;
            for py in y0..=y1 {
                for px in x0..=x1 {
                    let p = egui::pos2(px as f32 + 0.5, py as f32 + 0.5);
                    let w0 = edge(v1.pos, v2.pos, p) * inv_area;
                    let w1 = edge(v2.pos, v0.pos, p) * inv_area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                        continue;
                    }
                    let u = (v0.uv.x * w0 + v1.uv.x * w1 + v2.uv.x * w2).clamp(0.0, 1.0);
                    let v = (v0.uv.y * w0 + v1.uv.y * w1 + v2.uv.y * w2).clamp(0.0, 1.0);
                    let tc = sample_bilinear(tex, *tw, *th, u, v);
                    let vc = [
                        v0.color.r() as f32 * w0 + v1.color.r() as f32 * w1 + v2.color.r() as f32 * w2,
                        v0.color.g() as f32 * w0 + v1.color.g() as f32 * w1 + v2.color.g() as f32 * w2,
                        v0.color.b() as f32 * w0 + v1.color.b() as f32 * w1 + v2.color.b() as f32 * w2,
                        v0.color.a() as f32 * w0 + v1.color.a() as f32 * w1 + v2.color.a() as f32 * w2,
                    ];
                    let sr = (tc[0] * vc[0] / 255.0).clamp(0.0, 255.0);
                    let sg = (tc[1] * vc[1] / 255.0).clamp(0.0, 255.0);
                    let sb = (tc[2] * vc[2] / 255.0).clamp(0.0, 255.0);
                    let sa = (tc[3] * vc[3] / (255.0 * 255.0)).clamp(0.0, 1.0);
                    if sa <= 0.0 {
                        continue;
                    }
                    let off = ((py as u32 * width + px as u32) * 4) as usize;
                    let dr = canvas[off] as f32;
                    let dg = canvas[off + 1] as f32;
                    let db = canvas[off + 2] as f32;
                    // egui outputs premultiplied alpha RGB values.
                    canvas[off] = (sr + dr * (1.0 - sa)).clamp(0.0, 255.0) as u8;
                    canvas[off + 1] = (sg + dg * (1.0 - sa)).clamp(0.0, 255.0) as u8;
                    canvas[off + 2] = (sb + db * (1.0 - sa)).clamp(0.0, 255.0) as u8;
                    canvas[off + 3] = 255;
                }
            }
        }
    }

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let img = image::RgbaImage::from_raw(width, height, canvas)
        .ok_or_else(|| "Failed to allocate RGBA image buffer".to_owned())?;
    img.save(out_path)
        .map_err(|e| format!("Failed to save Setup UI PNG '{}': {e}", out_path.display()))?;
    let _ = ScreenLayout::SingleScreen;
    Ok(())
}

#[inline]
fn edge(a: egui::Pos2, b: egui::Pos2, c: egui::Pos2) -> f32 {
    (c.x - a.x) * (b.y - a.y) - (c.y - a.y) * (b.x - a.x)
}

#[inline]
fn sample_bilinear(tex: &[[u8; 4]], w: u32, h: u32, u: f32, v: f32) -> [f32; 4] {
    if w == 0 || h == 0 || tex.is_empty() {
        return [255.0; 4];
    }
    let fx = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
    let fy = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
    let x0 = fx.floor() as u32;
    let y0 = fy.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = fx - x0 as f32;
    let ty = fy - y0 as f32;
    let p00 = tex[(y0 * w + x0) as usize];
    let p10 = tex[(y0 * w + x1) as usize];
    let p01 = tex[(y1 * w + x0) as usize];
    let p11 = tex[(y1 * w + x1) as usize];
    let mut out = [0.0f32; 4];
    for c in 0..4 {
        let top = p00[c] as f32 * (1.0 - tx) + p10[c] as f32 * tx;
        let bot = p01[c] as f32 * (1.0 - tx) + p11[c] as f32 * tx;
        out[c] = top * (1.0 - ty) + bot * ty;
    }
    out
}
