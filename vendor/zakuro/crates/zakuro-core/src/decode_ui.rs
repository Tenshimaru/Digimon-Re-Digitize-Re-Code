//! Shared Re:Code HUD detection for interactive play and offscreen captures.

use crate::memory::Memory;
use zakuro_gpu::{PipCorner, SingleScreenSpec};

/// Verified `P10_EXE` UI addresses (`extracted/code.bin`, base `0x00100000`).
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

/// The field selector owns the Digivice Active banner before any Camp menu exists.
pub const FIELD_DIGIVICE_EFFECT_VA: u32 = 0x004E_89DC;

/// Pixel-exact normalized crop `[u0, v0, du, dv]` of the Area Minimap (`[50, 42, 302, 222]` in `320x240`),
/// excluding the left 5-button touch rail (`[2, 24, 44, 236]`) and outer scrollbars.
pub const MINIMAP_UV_CROP: [f32; 4] = [50.0 / 320.0, 42.0 / 240.0, 252.0 / 320.0, 180.0 / 240.0];

pub const FULL_UV_CROP: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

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

/// Safe non-faulting guest u32 read.
fn read_guest_u32(memory: &mut Memory, vaddr: u32) -> Option<u32> {
    if !memory.is_readable(vaddr, 4) {
        return None;
    }
    let mut bytes = [0u8; 4];
    memory.read_bytes(vaddr, &mut bytes);
    Some(u32::from_le_bytes(bytes))
}

#[derive(Clone, Copy, Default, Debug)]
pub struct DecodeUiState {
    pub camp_mode: u32,
    pub battle_mgr: u32,
    pub camp_menu_a: u32,
    pub camp_menu_b: u32,
    pub talk_state: u32,
    pub title_ui_count: u32,
    pub field_digivice_effect: u32,
}

impl DecodeUiState {
    pub fn read(memory: &mut Memory) -> Self {
        let Some(camp_mode) = read_guest_u32(memory, CAMP_ROOT_MODE_VA) else {
            return Self::default();
        };
        Self {
            camp_mode,
            battle_mgr: read_guest_u32(memory, BATTLE_MGR_PTR_VA).unwrap_or(0),
            camp_menu_a: read_guest_u32(memory, CAMP_ACTIVE_MENU_VA).unwrap_or(0),
            camp_menu_b: read_guest_u32(memory, CAMP_SUB_MENU_VA).unwrap_or(0),
            talk_state: read_guest_u32(memory, CAMP_TALK_STATE_VA).unwrap_or(0),
            title_ui_count: read_guest_u32(memory, TITLE_UI_LIST_COUNT_VA).unwrap_or(0),
            field_digivice_effect: read_guest_u32(memory, FIELD_DIGIVICE_EFFECT_VA).unwrap_or(0),
        }
    }

    pub fn phase(self) -> DecodeUiPhase {
        if self.camp_mode == 4 || self.camp_menu_a != 0 || self.camp_menu_b != 0 {
            return DecodeUiPhase::InteractiveDeck;
        }
        if self.talk_state != 0 {
            return DecodeUiPhase::CinematicFull;
        }
        if self.battle_mgr != 0 || self.camp_mode == 0x1F {
            return DecodeUiPhase::BattleHud;
        }
        match self.camp_mode {
            0..=1 if self.title_ui_count == 0 => DecodeUiPhase::CinematicFull,
            // X opens the field selector while mode stays at 3. Cropping to the map
            // here hides every command on the left, including the selected one.
            3 if self.field_digivice_effect == 0 => DecodeUiPhase::FieldMinimap,
            _ => DecodeUiPhase::InteractiveDeck,
        }
    }
}

impl DecodeUiPhase {
    pub fn spec(self, corner: PipCorner) -> SingleScreenSpec {
        match self {
            Self::CinematicFull => SingleScreenSpec::CinematicFull,
            Self::FieldMinimap => SingleScreenSpec::CornerPip {
                corner,
                uv_crop: MINIMAP_UV_CROP,
                height_ratio: 0.28,
                margin_ratio: 0.03,
            },
            Self::BattleHud => SingleScreenSpec::CornerPip {
                corner,
                uv_crop: FULL_UV_CROP,
                height_ratio: 0.30,
                margin_ratio: 0.03,
            },
            Self::InteractiveDeck => SingleScreenSpec::InteractiveDeck,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn railroad_plains_field_selector_keeps_all_commands_visible_until_cancelled() {
        let mut state = DecodeUiState {
            camp_mode: 3,
            ..DecodeUiState::default()
        };
        // X, A, B, B at Railroad Plains. The field effect is recreated on return.
        for (mode, effect, expected) in [
            (3, 0, DecodeUiPhase::FieldMinimap),
            (3, 0x0811_2340, DecodeUiPhase::InteractiveDeck),
            (4, 0, DecodeUiPhase::InteractiveDeck),
            (3, 0x0811_A140, DecodeUiPhase::InteractiveDeck),
            (3, 0, DecodeUiPhase::FieldMinimap),
        ] {
            state.camp_mode = mode;
            state.field_digivice_effect = effect;
            assert_eq!(state.phase(), expected);
        }
    }

    #[test]
    fn field_effect_does_not_override_cinematics_or_combat() {
        let mut state = DecodeUiState {
            field_digivice_effect: 0x0811_2340,
            ..DecodeUiState::default()
        };
        assert_eq!(state.phase(), DecodeUiPhase::CinematicFull);
        state.camp_mode = 3;
        state.talk_state = 0x426;
        assert_eq!(state.phase(), DecodeUiPhase::CinematicFull);
        state.talk_state = 0;
        state.battle_mgr = 0x080A_1BA0;
        assert_eq!(state.phase(), DecodeUiPhase::BattleHud);
    }
}
