//! Adaptive single-screen HUD state detector, quick-touch pulse injector, and egui chrome
//! for Digimon World Re:Digitize Decode (`00040000000AFC00`) and single-monitor play.

use std::time::{Duration, Instant};

use gilrs::Button;
use serde::{Deserialize, Serialize};
use winit::keyboard::KeyCode;
use zakuro_core::memory::Memory;
use zakuro_core::services::hid::{InputState, PadState};
use zakuro_gpu::{single_screen_layout, PipCorner, ScreenOrientation, SingleScreenSpec, Viewport};

pub const DECODE_PROGRAM_ID: u64 = 0x0004_0000_000A_FC00;

/// Verified `P10_EXE` `.bss` addresses (`extracted/code.bin`, base `0x00100000`).
/// `CampRoot + 0x0D8` master UI mode (`1` = Title/Intro, `3` = Field, `4` = Camp/Menu, `0x1F` = Battle).
pub const CAMP_ROOT_MODE_VA: u32 = 0x0055_82F8;
/// Active `BattleManager*` singleton (`0` outside combat, heap pointer during real-time battle).
pub const BATTLE_MGR_PTR_VA: u32 = 0x004E_5250;
/// Active `Camp_CF*` root menu pointer (`0` when closed, heap pointer when Digivice/Bag/Save is open).
pub const CAMP_ACTIVE_MENU_VA: u32 = 0x004F_9FBC;
/// Active `Camp` sub-menu pointer (`0` when closed, heap pointer inside nested menus).
pub const CAMP_SUB_MENU_VA: u32 = 0x004F_9F5C;
/// `CampRoot + 0x1D8` active `Camp_Talk` state (`0` when idle, non-zero while story dialogue is open).
pub const CAMP_TALK_STATE_VA: u32 = 0x0055_83F8;
/// Active UI object count in the title/front-end intrusive list (`0x0052672C + 0x44`, maintained by `0x0032CA40`).
/// `0` during logos, FMVs, and the Title "Press Start" prompt; non-zero (`>= 1`) once the bottom-screen
/// Title Menu ("New Game / Load Game / Local Play") or save-slot picker is open.
pub const TITLE_UI_LIST_COUNT_VA: u32 = 0x0052_6770;

/// Pixel-exact normalized crop `[u0, v0, du, dv]` of the Area Minimap (`[50, 42, 302, 222]` in `320x240`),
/// excluding the left 5-button touch rail (`[2, 24, 44, 236]`) and outer scrollbars.
pub const MINIMAP_UV_CROP: [f32; 4] = [
    50.0 / 320.0,
    42.0 / 240.0,
    252.0 / 320.0,
    180.0 / 240.0,
];

pub const FULL_UV_CROP: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

const TOUCH_PULSE_FRAMES: u8 = 6;
const PHASE_DEBOUNCE_FRAMES: u8 = 3;
const L3_TAP_MAX_DURATION: Duration = Duration::from_millis(260);

/// User-selectable single-screen HUD policy (`F6` cycles, `--hud` sets on startup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SingleScreenMode {
    /// Automatically switches between CinematicFull, FieldMinimap, BattleHud, and InteractiveDeck.
    #[default]
    Auto,
    /// Keeps the cropped Area Minimap PiP pinned in the chosen corner.
    Minimap,
    /// Keeps the full 4:3 bottom screen pinned as a corner PiP.
    Pip,
    /// Keeps both screens side by side inside the single-screen canvas.
    Deck,
    /// Hides the bottom screen completely unless manually toggled via F8 / L3.
    Hidden,
}

impl SingleScreenMode {
    pub const ALL: [SingleScreenMode; 5] = [
        SingleScreenMode::Auto,
        SingleScreenMode::Minimap,
        SingleScreenMode::Pip,
        SingleScreenMode::Deck,
        SingleScreenMode::Hidden,
    ];

    pub fn parse(value: &str) -> Option<SingleScreenMode> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" | "smart" => Some(SingleScreenMode::Auto),
            "minimap" | "map" => Some(SingleScreenMode::Minimap),
            "pip" | "corner" | "full_pip" => Some(SingleScreenMode::Pip),
            "deck" | "dual" | "split" => Some(SingleScreenMode::Deck),
            "hidden" | "off" | "none" => Some(SingleScreenMode::Hidden),
            _ => None,
        }
    }

    pub fn next(self) -> SingleScreenMode {
        let idx = Self::ALL.iter().position(|&m| m == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            SingleScreenMode::Auto => "Auto (context-aware)",
            SingleScreenMode::Minimap => "Corner minimap",
            SingleScreenMode::Pip => "Corner Digivice (4:3)",
            SingleScreenMode::Deck => "Dual deck",
            SingleScreenMode::Hidden => "Hidden (100% top screen)",
        }
    }
}

/// Game UI context detected from `P10_EXE` guest RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DecodeUiPhase {
    /// Boot, FMVs, Title screen, or active `Camp_Talk` dialogue/cutscenes.
    #[default]
    CinematicFull,
    /// Free-roam 3D field exploration with unlocked Area Minimap.
    FieldMinimap,
    /// Real-time 3D combat with active bottom-screen tactical/item strip.
    BattleHud,
    /// Paused or modal dual-screen menu (`Camp_CF*`, Save, Item Bag, Shop/Sub-UI).
    InteractiveDeck,
}

/// Touch-only or bottom-screen actions in `P10_EXE` mapped to keyboard `3..9`, hover pills, and `L3` gamepad chords.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickTouchAction {
    Digivice,
    Items,
    Praise,
    Scold,
    Sleep,
    AreaMap,
    Back,
}

impl QuickTouchAction {
    pub const FIELD_ACTIONS: [QuickTouchAction; 6] = [
        QuickTouchAction::Digivice,
        QuickTouchAction::Items,
        QuickTouchAction::Praise,
        QuickTouchAction::Scold,
        QuickTouchAction::Sleep,
        QuickTouchAction::AreaMap,
    ];

    /// Native `320x240` bottom-screen pixel coordinate verified in `P10_EXE`.
    pub const fn coords(self) -> (u16, u16) {
        match self {
            QuickTouchAction::Digivice => (23, 38),
            QuickTouchAction::Items => (23, 83),
            QuickTouchAction::Praise => (23, 128),
            QuickTouchAction::Scold => (23, 172),
            QuickTouchAction::Sleep => (23, 217),
            QuickTouchAction::AreaMap => (229, 28),
            QuickTouchAction::Back => (290, 20),
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            QuickTouchAction::Digivice => "3 Digivice",
            QuickTouchAction::Items => "4 Items",
            QuickTouchAction::Praise => "5 Praise",
            QuickTouchAction::Scold => "6 Scold",
            QuickTouchAction::Sleep => "7 Sleep",
            QuickTouchAction::AreaMap => "8 Map",
            QuickTouchAction::Back => "9 Back",
        }
    }

    pub const fn toast_name(self) -> &'static str {
        match self {
            QuickTouchAction::Digivice => "Digivice menu",
            QuickTouchAction::Items => "Item bag",
            QuickTouchAction::Praise => "Praise partner",
            QuickTouchAction::Scold => "Scold partner",
            QuickTouchAction::Sleep => "Partner rest",
            QuickTouchAction::AreaMap => "Area map toggle",
            QuickTouchAction::Back => "Menu back",
        }
    }

    pub const fn from_keycode(code: KeyCode) -> Option<QuickTouchAction> {
        match code {
            KeyCode::Digit3 => Some(QuickTouchAction::Digivice),
            KeyCode::Digit4 => Some(QuickTouchAction::Items),
            KeyCode::Digit5 => Some(QuickTouchAction::Praise),
            KeyCode::Digit6 => Some(QuickTouchAction::Scold),
            KeyCode::Digit7 => Some(QuickTouchAction::Sleep),
            KeyCode::Digit8 => Some(QuickTouchAction::AreaMap),
            KeyCode::Digit9 => Some(QuickTouchAction::Back),
            _ => None,
        }
    }

    pub const fn from_l3_chord(button: Button) -> Option<QuickTouchAction> {
        match button {
            Button::DPadUp => Some(QuickTouchAction::Digivice),
            Button::DPadLeft => Some(QuickTouchAction::Items),
            Button::DPadRight => Some(QuickTouchAction::Praise),
            Button::DPadDown => Some(QuickTouchAction::Scold),
            Button::North => Some(QuickTouchAction::Sleep),
            Button::West => Some(QuickTouchAction::AreaMap),
            Button::East => Some(QuickTouchAction::Back),
            _ => None,
        }
    }
}

/// Safe non-faulting guest u32 read.
fn read_guest_u32(memory: &mut Memory, vaddr: u32) -> Option<u32> {
    if !memory.is_readable(vaddr, 4) {
        return None;
    }
    let mut bytes = [0u8; 4];
    memory.read_bytes(vaddr, &mut bytes);
    Some(u32::from_le_bytes(bytes))
}

/// Classifies the current `P10_EXE` UI phase from verified `.bss` state words.
pub fn inspect_decode_phase(memory: &mut Memory) -> DecodeUiPhase {
    let Some(camp_mode) = read_guest_u32(memory, CAMP_ROOT_MODE_VA) else {
        return DecodeUiPhase::CinematicFull;
    };
    let battle_mgr = read_guest_u32(memory, BATTLE_MGR_PTR_VA).unwrap_or(0);
    let camp_menu_a = read_guest_u32(memory, CAMP_ACTIVE_MENU_VA).unwrap_or(0);
    let camp_menu_b = read_guest_u32(memory, CAMP_SUB_MENU_VA).unwrap_or(0);
    let talk_state = read_guest_u32(memory, CAMP_TALK_STATE_VA).unwrap_or(0);
    let title_ui_count = read_guest_u32(memory, TITLE_UI_LIST_COUNT_VA).unwrap_or(0);

    classify_decode_state_with_title(
        camp_mode,
        battle_mgr,
        camp_menu_a,
        camp_menu_b,
        talk_state,
        title_ui_count,
    )
}

/// Pure classifier separated for unit testing across all `P10_EXE` campaign and menu states.
pub fn classify_decode_state(
    camp_mode: u32,
    battle_mgr: u32,
    camp_menu_a: u32,
    camp_menu_b: u32,
    talk_state: u32,
) -> DecodeUiPhase {
    classify_decode_state_with_title(camp_mode, battle_mgr, camp_menu_a, camp_menu_b, talk_state, 0)
}

/// Pure classifier including the title-menu bottom-screen UI object count (`TITLE_UI_LIST_COUNT_VA`).
pub fn classify_decode_state_with_title(
    camp_mode: u32,
    battle_mgr: u32,
    camp_menu_a: u32,
    camp_menu_b: u32,
    talk_state: u32,
    title_ui_count: u32,
) -> DecodeUiPhase {
    if camp_mode == 4 || camp_menu_a != 0 || camp_menu_b != 0 {
        return DecodeUiPhase::InteractiveDeck;
    }
    if talk_state != 0 {
        return DecodeUiPhase::CinematicFull;
    }
    if battle_mgr != 0 || camp_mode == 0x1F {
        return DecodeUiPhase::BattleHud;
    }
    if camp_mode <= 1 {
        if title_ui_count != 0 {
            return DecodeUiPhase::InteractiveDeck;
        }
        return DecodeUiPhase::CinematicFull;
    }
    if camp_mode == 3 {
        return DecodeUiPhase::FieldMinimap;
    }
    // Facility modes (shop, storage, colosseum reception, training gym roulette) use bottom-screen UI.
    DecodeUiPhase::InteractiveDeck
}

/// Resolves the concrete GPU `SingleScreenSpec` from user mode, detected phase, corner, and manual focus toggle.
pub fn resolve_single_screen_spec(
    mode: SingleScreenMode,
    corner: PipCorner,
    phase: DecodeUiPhase,
    is_decode_title: bool,
    manual_deck_focus: bool,
) -> SingleScreenSpec {
    if manual_deck_focus {
        return SingleScreenSpec::InteractiveDeck;
    }
    match mode {
        SingleScreenMode::Deck => SingleScreenSpec::InteractiveDeck,
        SingleScreenMode::Hidden => SingleScreenSpec::CinematicFull,
        SingleScreenMode::Minimap => SingleScreenSpec::CornerPip {
            corner,
            uv_crop: MINIMAP_UV_CROP,
            height_ratio: 0.28,
            margin_ratio: 0.03,
        },
        SingleScreenMode::Pip => SingleScreenSpec::CornerPip {
            corner,
            uv_crop: FULL_UV_CROP,
            height_ratio: 0.30,
            margin_ratio: 0.03,
        },
        SingleScreenMode::Auto => {
            if !is_decode_title {
                return SingleScreenSpec::CornerPip {
                    corner,
                    uv_crop: FULL_UV_CROP,
                    height_ratio: 0.28,
                    margin_ratio: 0.03,
                };
            }
            match phase {
                DecodeUiPhase::CinematicFull => SingleScreenSpec::CinematicFull,
                DecodeUiPhase::FieldMinimap => SingleScreenSpec::CornerPip {
                    corner,
                    uv_crop: MINIMAP_UV_CROP,
                    height_ratio: 0.28,
                    margin_ratio: 0.03,
                },
                DecodeUiPhase::BattleHud => SingleScreenSpec::CornerPip {
                    corner,
                    uv_crop: FULL_UV_CROP,
                    height_ratio: 0.30,
                    margin_ratio: 0.03,
                },
                DecodeUiPhase::InteractiveDeck => SingleScreenSpec::InteractiveDeck,
            }
        }
    }
}

/// Runtime controller for single-screen state transitions, synthetic touch pulses, and `L3` gamepad chords.
#[derive(Debug)]
pub struct SingleScreenController {
    pub phase: DecodeUiPhase,
    pending_phase: DecodeUiPhase,
    pending_frames: u8,
    pub deck_focus_override: bool,
    pulse: Option<((u16, u16), u8)>,
    l3_held_since: Option<Instant>,
    l3_chord_used: bool,
    suppress_pad_frames: u8,
}

impl Default for SingleScreenController {
    fn default() -> Self {
        Self {
            phase: DecodeUiPhase::CinematicFull,
            pending_phase: DecodeUiPhase::CinematicFull,
            pending_frames: 0,
            deck_focus_override: false,
            pulse: None,
            l3_held_since: None,
            l3_chord_used: false,
            suppress_pad_frames: 0,
        }
    }
}

/// Events emitted by gamepad `L3` handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadHudEvent {
    ToggleDeckFocus,
    Triggered(QuickTouchAction),
}

impl SingleScreenController {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Updates `DecodeUiPhase` from guest RAM with a 3-frame debounce to prevent 1-frame scene transition flicker.
    pub fn update_from_memory(&mut self, program_id: Option<u64>, memory: &mut Memory) {
        if program_id != Some(DECODE_PROGRAM_ID) {
            self.phase = DecodeUiPhase::FieldMinimap;
            return;
        }
        let next = inspect_decode_phase(memory);
        // Opening or closing a modal Camp_CF menu responds immediately; ambient transitions debounce over 3 frames.
        if next == DecodeUiPhase::InteractiveDeck || self.phase == DecodeUiPhase::InteractiveDeck {
            if self.phase == DecodeUiPhase::InteractiveDeck && next != DecodeUiPhase::InteractiveDeck {
                self.deck_focus_override = false;
            }
            self.phase = next;
            self.pending_phase = next;
            self.pending_frames = 0;
            return;
        }
        if next == self.phase {
            self.pending_phase = next;
            self.pending_frames = 0;
        } else if next == self.pending_phase {
            self.pending_frames = self.pending_frames.saturating_add(1);
            if self.pending_frames >= PHASE_DEBOUNCE_FRAMES {
                self.phase = next;
                self.pending_frames = 0;
            }
        } else {
            self.pending_phase = next;
            self.pending_frames = 1;
        }
    }

    pub fn spec(&self, mode: SingleScreenMode, corner: PipCorner, program_id: Option<u64>) -> SingleScreenSpec {
        resolve_single_screen_spec(
            mode,
            corner,
            self.phase,
            program_id == Some(DECODE_PROGRAM_ID),
            self.deck_focus_override,
        )
    }

    pub fn toggle_deck_focus(&mut self) -> bool {
        self.deck_focus_override = !self.deck_focus_override;
        self.deck_focus_override
    }

    pub fn trigger_action(&mut self, action: QuickTouchAction) {
        self.pulse = Some((action.coords(), TOUCH_PULSE_FRAMES));
    }

    pub fn l3_chord_active(&self) -> bool {
        self.l3_held_since.is_some()
    }

    /// Processes `L3` (`Button::LeftThumb`) press/hold/release and chord presses (`L3 + D-Pad / Face`).
    pub fn update_gamepad_chords(
        &mut self,
        l3_holding: bool,
        newly_pressed: &[Button],
        now: Instant,
    ) -> Option<PadHudEvent> {
        let mut event = None;
        if l3_holding {
            if self.l3_held_since.is_none() {
                self.l3_held_since = Some(now);
                self.l3_chord_used = false;
            }
            for &btn in newly_pressed {
                if let Some(action) = QuickTouchAction::from_l3_chord(btn) {
                    self.l3_chord_used = true;
                    self.suppress_pad_frames = TOUCH_PULSE_FRAMES + 2;
                    self.trigger_action(action);
                    event = Some(PadHudEvent::Triggered(action));
                    break;
                }
            }
        } else if let Some(since) = self.l3_held_since.take() {
            if !self.l3_chord_used && now.saturating_duration_since(since) <= L3_TAP_MAX_DURATION {
                self.deck_focus_override = !self.deck_focus_override;
                event = Some(PadHudEvent::ToggleDeckFocus);
            }
            self.l3_chord_used = false;
        }
        event
    }

    /// Applies any active synthetic touch pulse and masks out chorded controller buttons during `L3` chords.
    pub fn apply_to_input(&mut self, state: &mut InputState) {
        if self.l3_held_since.is_some() || self.suppress_pad_frames > 0 {
            if self.suppress_pad_frames > 0 {
                self.suppress_pad_frames -= 1;
            }
            // Prevent L3 + D-Pad / Face chords from moving the menu cursor or camera pitch.
            state.buttons.remove(
                PadState::UP
                    | PadState::DOWN
                    | PadState::LEFT
                    | PadState::RIGHT
                    | PadState::X
                    | PadState::Y
                    | PadState::B,
            );
        }
        if let Some((coords, rem)) = &mut self.pulse {
            if state.touch.is_none() {
                state.touch = Some(*coords);
            }
            if *rem <= 1 {
                self.pulse = None;
            } else {
                *rem -= 1;
            }
        }
    }
}

/// UI actions returned from the single-screen egui HUD layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudOverlayAction {
    QuickTouch(QuickTouchAction),
    ToggleDeckFocus,
}

/// Draws subtle Digivice-cyan framing around the active PiP / Dual-Deck viewports,
/// hover-activated quick-action pills below the Field Minimap, and the `L3` gamepad chord guide.
#[allow(clippy::too_many_arguments)]
pub fn draw_single_screen_hud(
    ctx: &egui::Context,
    window_size: (u32, u32),
    top_width: f32,
    integer_scale: bool,
    spec: SingleScreenSpec,
    cursor_px: (f32, f32),
    mouse_locked: bool,
    l3_held: bool,
) -> Option<HudOverlayAction> {
    let mut action = None;
    let ppp = ctx.pixels_per_point().max(0.5);
    let to_rect = |vp: Viewport| {
        egui::Rect::from_min_size(
            egui::pos2(vp.x / ppp, vp.y / ppp),
            egui::vec2(vp.width / ppp, vp.height / ppp),
        )
    };

    let (top_place, btm_place) = single_screen_layout(
        window_size.0,
        window_size.1,
        ScreenOrientation::North,
        top_width,
        integer_scale,
        spec,
    );

    let bg_painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Background,
        egui::Id::new("decode_single_screen_frame"),
    ));

    let border_cyan = egui::Color32::from_rgba_unmultiplied(88, 206, 255, 180);
    let border_muted = egui::Color32::from_rgba_unmultiplied(64, 138, 196, 150);
    let shadow_dark = egui::Color32::from_rgba_unmultiplied(4, 8, 16, 120);

    match spec {
        SingleScreenSpec::CinematicFull => {}
        SingleScreenSpec::InteractiveDeck => {
            if let Some((top_vp, _)) = top_place {
                let r = to_rect(top_vp).expand(1.5);
                bg_painter.rect_stroke(r, 2.0, egui::Stroke::new(1.5, border_muted), egui::StrokeKind::Outside);
            }
            if let Some((btm_vp, _)) = btm_place {
                let r = to_rect(btm_vp).expand(1.5);
                bg_painter.rect_stroke(r, 2.0, egui::Stroke::new(2.0, border_cyan), egui::StrokeKind::Outside);
            }
        }
        SingleScreenSpec::CornerPip { uv_crop, .. } => {
            if let Some((pip_vp, _)) = btm_place {
                let r = to_rect(pip_vp);
                // Outer halo stroke + crisp 1.5pt cyan perimeter (drawn strictly outside the video rect).
                bg_painter.rect_stroke(
                    r.expand(2.5),
                    2.0,
                    egui::Stroke::new(3.0, shadow_dark),
                    egui::StrokeKind::Outside,
                );
                bg_painter.rect_stroke(
                    r.expand(0.75),
                    1.5,
                    egui::Stroke::new(1.5, border_cyan),
                    egui::StrokeKind::Outside,
                );

                // Hover-reveal quick-action bar when cursor approaches the cropped Field Minimap.
                let is_minimap = uv_crop == MINIMAP_UV_CROP;
                let cursor_pt = egui::pos2(cursor_px.0 / ppp, cursor_px.1 / ppp);
                let hover_zone = r.expand2(egui::vec2(12.0, 38.0));
                if is_minimap && !mouse_locked && hover_zone.contains(cursor_pt) {
                    let bar_pos = if r.bottom() + 34.0 < (window_size.1 as f32 / ppp) {
                        egui::pos2(r.right(), r.bottom() + 6.0)
                    } else {
                        egui::pos2(r.right(), (r.top() - 32.0).max(4.0))
                    };
                    egui::Area::new(egui::Id::new("decode_minimap_quick_bar"))
                        .pivot(egui::Align2::RIGHT_TOP)
                        .fixed_pos(bar_pos)
                        .order(egui::Order::Foreground)
                        .show(ctx, |ui| {
                            let frame = egui::Frame::NONE
                                .fill(egui::Color32::from_rgba_unmultiplied(12, 18, 28, 232))
                                .stroke(egui::Stroke::new(1.0, border_cyan))
                                .corner_radius(4.0)
                                .inner_margin(egui::Margin::symmetric(6, 4));
                            frame.show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.horizontal(|ui| {
                                    for qa in QuickTouchAction::FIELD_ACTIONS {
                                        let label = egui::RichText::new(qa.short_label())
                                            .size(11.5)
                                            .color(egui::Color32::from_rgb(234, 246, 255));
                                        if ui.small_button(label).clicked() {
                                            action = Some(HudOverlayAction::QuickTouch(qa));
                                        }
                                    }
                                    let deck_lbl = egui::RichText::new("F8 Deck")
                                        .size(11.5)
                                        .color(egui::Color32::from_rgb(154, 224, 255));
                                    if ui.small_button(deck_lbl).clicked() {
                                        action = Some(HudOverlayAction::ToggleDeckFocus);
                                    }
                                });
                            });
                        });
                }
            }
        }
    }

    if l3_held {
        egui::Area::new(egui::Id::new("decode_l3_chord_guide"))
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -14.0))
            .interactable(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let frame = egui::Frame::NONE
                    .fill(egui::Color32::from_rgba_unmultiplied(12, 18, 28, 236))
                    .stroke(egui::Stroke::new(1.0, border_cyan))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(10, 6));
                frame.show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(
                            "L3 Chords  |  Up: Digivice   Left: Items   Right: Praise   Down: Scold   Y: Sleep   X: Map   Tap L3: Dual Deck",
                        )
                        .size(12.0)
                        .color(egui::Color32::from_rgb(234, 246, 255)),
                    );
                });
            });
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_all_decode_ui_phases_accurately() {
        // Cold boot (0) and Title / FMV / Railroad intro before Digivice unlock (camp_mode == 1)
        assert_eq!(
            classify_decode_state(0, 0, 0, 0, 0),
            DecodeUiPhase::CinematicFull
        );
        assert_eq!(
            classify_decode_state(1, 0, 0, 0, 0),
            DecodeUiPhase::CinematicFull
        );
        // Story dialogue (talk_state == 0x0F) hides minimap even while field or battle is loaded
        assert_eq!(
            classify_decode_state(1, 0, 0, 0, 0x0F),
            DecodeUiPhase::CinematicFull
        );
        assert_eq!(
            classify_decode_state(3, 0, 0, 0, 0x0F),
            DecodeUiPhase::CinematicFull
        );
        assert_eq!(
            classify_decode_state(0x1F, 0x080A_1B00, 0, 0, 0x0F),
            DecodeUiPhase::CinematicFull
        );
        // File City free-roam exploration (camp_mode == 3) before and after closing menus
        assert_eq!(
            classify_decode_state(3, 0, 0, 0, 0),
            DecodeUiPhase::FieldMinimap
        );
        // Real-time battle (both Railroad Plains tutorial camp_mode == 1 and campaign camp_mode == 0x1F)
        assert_eq!(
            classify_decode_state(1, 0x080A_1B00, 0, 0, 0),
            DecodeUiPhase::BattleHud
        );
        assert_eq!(
            classify_decode_state(0x1F, 0x080A_1B00, 0, 0, 0),
            DecodeUiPhase::BattleHud
        );
        // Digivice / Item Bag / Save Menu open (camp_mode == 4 or active Camp_CF* pointers)
        assert_eq!(
            classify_decode_state(4, 0, 0x0811_CE40, 0x0811_E5A0, 0),
            DecodeUiPhase::InteractiveDeck
        );
        // Facility sub-modes (shop, storage, colosseum, training gym roulette)
        assert_eq!(
            classify_decode_state(6, 0, 0, 0, 0),
            DecodeUiPhase::InteractiveDeck
        );
        // Title Screen bottom-screen menu after pressing Start switches to InteractiveDeck
        assert_eq!(
            classify_decode_state_with_title(1, 0, 0, 0, 0, 0),
            DecodeUiPhase::CinematicFull
        );
        assert_eq!(
            classify_decode_state_with_title(1, 0, 0, 0, 0, 1),
            DecodeUiPhase::InteractiveDeck
        );
        // Active story dialogue still takes priority over title_ui_count
        assert_eq!(
            classify_decode_state_with_title(1, 0, 0, 0, 0x0F, 1),
            DecodeUiPhase::CinematicFull
        );
    }

    #[test]
    fn touch_pulse_holds_six_frames_and_l3_chords_suppress_dpad_leak() {
        let mut ctrl = SingleScreenController::default();
        let now = Instant::now();

        // Hold L3 + press DPadRight -> Praise (@23x128)
        let ev = ctrl.update_gamepad_chords(true, &[Button::DPadRight], now);
        assert_eq!(ev, Some(PadHudEvent::Triggered(QuickTouchAction::Praise)));

        for i in 0..TOUCH_PULSE_FRAMES {
            let mut input = InputState {
                buttons: PadState::RIGHT | PadState::A,
                ..InputState::default()
            };
            ctrl.apply_to_input(&mut input);
            assert_eq!(input.touch, Some((23, 128)), "pulse frame {i}");
            assert!(!input.buttons.contains(PadState::RIGHT), "chorded D-Pad suppressed");
            assert!(input.buttons.contains(PadState::A), "unrelated A preserved");
        }

        // Release L3 after chord -> does NOT toggle deck focus
        let release_ev = ctrl.update_gamepad_chords(false, &[], now + Duration::from_millis(80));
        assert_eq!(release_ev, None);
        assert!(!ctrl.deck_focus_override);

        // Quick tap L3 (< 260ms, no chord) -> toggles deck focus
        assert_eq!(ctrl.update_gamepad_chords(true, &[], now), None);
        assert_eq!(
            ctrl.update_gamepad_chords(false, &[], now + Duration::from_millis(90)),
            Some(PadHudEvent::ToggleDeckFocus)
        );
        assert!(ctrl.deck_focus_override);
    }
}
