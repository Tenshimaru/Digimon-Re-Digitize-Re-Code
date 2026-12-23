//! game controllers, any the system knows, read thru gilrs,
//! plus the Switch's Pro Controller on macOS read from its reports, see pro_controller

use gilrs::{Axis, Button, EventType, Gamepad, Gilrs};
use zakuro_core::services::hid::{InputState, PadState};

use crate::pro_controller::{is_pro_controller, Controllers, Report, NINTENDO};
use crate::settings::{InputGlyphFamily, PadButtons};

/// how far a stick has to lean b4 it counts, some rest a bit off center
const DEADZONE: f32 = 0.15;
pub const SONY_VID: u16 = 0x054C;
pub const MICROSOFT_VID: u16 = 0x045E;

/// classifies a connected controller into its button-prompt family from USB VID/PID and device name
pub fn classify_controller(vendor: Option<u16>, product: Option<u16>, name: &str) -> InputGlyphFamily {
    if is_pro_controller(vendor, product, name) || vendor == Some(NINTENDO) {
        return InputGlyphFamily::Nintendo;
    }
    let lower = name.to_ascii_lowercase();
    if lower.contains("nintendo") || lower.contains("switch pro") || lower.contains("joy-con") {
        return InputGlyphFamily::Nintendo;
    }
    if vendor == Some(SONY_VID)
        || lower.contains("dualsense")
        || lower.contains("dualshock")
        || lower.contains("playstation")
        || lower.contains("ps4")
        || lower.contains("ps5")
    {
        return InputGlyphFamily::PlayStation;
    }
    if vendor == Some(MICROSOFT_VID) {
        return InputGlyphFamily::Xbox;
    }
    InputGlyphFamily::Xbox
}

pub struct Gamepads {
    /// none when the system couldn't be asked for controllers
    gilrs: Option<Gilrs>,
    buttons: PadButtons,
    /// Pro Controllers read from their own reports, on macOS
    pro: Controllers,
    /// the buttons they held at the last poll, to tell which got pressed since
    pro_held: Vec<Button>,
    /// previous axis-reported D-pad directions [up, down, left, right] for edge detection
    axis_dpad_held: [bool; 4],
    /// most recently active or connected controller family
    last_family: Option<InputGlyphFamily>,
    /// controller family that produced input during the latest poll
    active_this_poll: Option<InputGlyphFamily>,
}

/// is gilrs's reading of a controller left out, a Pro Controller's while one is read from its reports
fn left_out(pad: &Gamepad, reports: &[Report]) -> bool {
    !reports.is_empty() && is_pro_controller(pad.vendor_id(), pad.product_id(), pad.name())
}

impl Gamepads {
    pub fn new(buttons: PadButtons) -> Gamepads {
        let gilrs = Gilrs::new()
            .inspect_err(|error| log::warn!("controllers are not available, {error}"))
            .ok();
        let initial_family = gilrs.as_ref().and_then(|g| {
            g.gamepads()
                .next()
                .map(|(_, pad)| classify_controller(pad.vendor_id(), pad.product_id(), pad.name()))
        });
        Gamepads {
            gilrs,
            buttons,
            pro: Controllers::new(),
            pro_held: Vec::new(),
            axis_dpad_held: [false; 4],
            last_family: initial_family,
            active_this_poll: None,
        }
    }

    pub fn set_buttons(&mut self, buttons: PadButtons) {
        self.buttons = buttons;
    }

    pub fn last_family(&self) -> Option<InputGlyphFamily> {
        self.last_family
    }

    pub fn take_recent_family(&mut self) -> Option<InputGlyphFamily> {
        self.active_this_poll.take()
    }

    /// takes in what the controllers did since the last call and returns the buttons pressed meanwhile
    pub fn poll(&mut self) -> Vec<Button> {
        let mut pressed = Vec::new();
        self.active_this_poll = None;
        let reports = self.pro.reports();
        if let Some(gilrs) = &mut self.gilrs {
            while let Some(event) = gilrs.next_event() {
                let pad = gilrs.gamepad(event.id);
                let fam = classify_controller(pad.vendor_id(), pad.product_id(), pad.name());
                match event.event {
                    EventType::ButtonPressed(button, _) if !left_out(&pad, &reports) => {
                        pressed.push(button);
                        self.last_family = Some(fam);
                        self.active_this_poll = Some(fam);
                    }
                    EventType::Connected => {
                        log::info!("controller connected, {}", pad.name());
                        self.last_family = Some(fam);
                        self.active_this_poll = Some(fam);
                    }
                    EventType::Disconnected => log::info!("controller disconnected"),
                    _ => {}
                }
            }
            let mut axis_now = [false; 4];
            for (_, pad) in gilrs.gamepads() {
                if left_out(&pad, &reports) {
                    continue;
                }
                let fam = classify_controller(pad.vendor_id(), pad.product_id(), pad.name());
                let dpad_moved = pad.value(Axis::DPadY).abs() > 0.5 || pad.value(Axis::DPadX).abs() > 0.5;
                let stick_moved = pad.value(Axis::LeftStickX).hypot(pad.value(Axis::LeftStickY)) > DEADZONE
                    || pad.value(Axis::RightStickX).hypot(pad.value(Axis::RightStickY)) > DEADZONE;
                if dpad_moved || stick_moved {
                    self.last_family = Some(fam);
                    self.active_this_poll = Some(fam);
                }
                axis_now[0] |= pad.value(Axis::DPadY) > 0.5;
                axis_now[1] |= pad.value(Axis::DPadY) < -0.5;
                axis_now[2] |= pad.value(Axis::DPadX) < -0.5;
                axis_now[3] |= pad.value(Axis::DPadX) > 0.5;
            }
            const AXIS_BTNS: [Button; 4] = [Button::DPadUp, Button::DPadDown, Button::DPadLeft, Button::DPadRight];
            for (i, &btn) in AXIS_BTNS.iter().enumerate() {
                if axis_now[i] && !self.axis_dpad_held[i] && !pressed.contains(&btn) {
                    pressed.push(btn);
                }
            }
            self.axis_dpad_held = axis_now;
        }
        let held: Vec<Button> = reports.iter().flat_map(|report| report.buttons.iter().copied()).collect();
        if !reports.is_empty() && (!held.is_empty() || reports.iter().any(|r| r.left[0].hypot(r.left[1]) > DEADZONE || r.right[0].hypot(r.right[1]) > DEADZONE)) {
            self.last_family = Some(InputGlyphFamily::Nintendo);
            self.active_this_poll = Some(InputGlyphFamily::Nintendo);
        }
        pressed.extend(held.iter().filter(|button| !self.pro_held.contains(button)));
        self.pro_held = held;
        pressed
    }

    /// does a controller hold button down
    pub fn holding(&self, button: Button) -> bool {
        let reports = self.pro.reports();
        reports.iter().any(|report| report.buttons.contains(&button))
            || self.gilrs.as_ref().is_some_and(|gilrs| {
                gilrs.gamepads().any(|(_, pad)| !left_out(&pad, &reports) && pad.is_pressed(button))
            })
    }

    /// returns true when any connected controller's right analog stick is tilted past the deadzone
    pub fn right_stick_tilted(&self) -> bool {
        let reports = self.pro.reports();
        if reports.iter().any(|r| r.right[0].hypot(r.right[1]) > 0.45) {
            return true;
        }
        let Some(gilrs) = &self.gilrs else { return false };
        gilrs.gamepads().any(|(_, pad)| {
            if left_out(&pad, &reports) {
                return false;
            }
            let [rx, ry] = read_right_stick(&pad);
            rx.hypot(ry) > 0.45
        })
    }

    /// what the controllers hold down, over what the keyboard does
    pub fn apply(&self, mut state: InputState) -> InputState {
        let reports = self.pro.reports();
        for report in &reports {
            for (button, bound) in self.buttons.map() {
                if report.buttons.contains(&bound) {
                    state.buttons.set(button, true);
                }
            }
            let mut right = report.right;
            apply_cstick_buttons(&mut state, &mut right, &self.buttons, |b| report.buttons.contains(&b));
            sticks(&mut state, report.left, right);
        }
        let Some(gilrs) = &self.gilrs else { return state };
        let is_default_faces = self.buttons.a == Button::East
            && self.buttons.b == Button::South
            && self.buttons.x == Button::North
            && self.buttons.y == Button::West;
        let vanilla = std::env::var("DECODE_VANILLA").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        for (_, pad) in gilrs.gamepads() {
            if left_out(&pad, &reports) {
                continue;
            }
            let fam = classify_controller(pad.vendor_id(), pad.product_id(), pad.name());
            let effective_buttons = if is_default_faces && !vanilla && matches!(fam, InputGlyphFamily::Xbox | InputGlyphFamily::PlayStation) {
                PadButtons { a: Button::South, b: Button::East, ..self.buttons.clone() }
            } else {
                self.buttons.clone()
            };
            for (button, bound) in effective_buttons.map() {
                if pad.is_pressed(bound) {
                    state.buttons.set(button, true);
                }
            }
            // the d pad of some controllers is a pair of axes
            let dpad = [
                (PadState::RIGHT, pad.value(Axis::DPadX) > 0.5),
                (PadState::LEFT, pad.value(Axis::DPadX) < -0.5),
                (PadState::UP, pad.value(Axis::DPadY) > 0.5),
                (PadState::DOWN, pad.value(Axis::DPadY) < -0.5),
            ];
            for (button, held) in dpad {
                if held {
                    state.buttons.set(button, true);
                }
            }
            let left = [pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY)];
            let mut right = read_right_stick(&pad);
            apply_cstick_buttons(&mut state, &mut right, &self.buttons, |b| pad.is_pressed(b));
            sticks(&mut state, left, right);
        }
        state
    }
}

/// reads the right analog stick from standard axes, falling back to Z/RZ only on unmapped
/// DirectInput controllers that expose no `RightStickX`/`RightStickY` axis data at all
fn read_right_stick(pad: &Gamepad) -> [f32; 2] {
    let rx = pad.value(Axis::RightStickX);
    let ry = pad.value(Axis::RightStickY);
    if rx != 0.0 || ry != 0.0 || pad.axis_data(Axis::RightStickX).is_some() || pad.axis_data(Axis::RightStickY).is_some() {
        return [rx, ry];
    }
    [pad.value(Axis::RightZ), pad.value(Axis::LeftZ)]
}

/// applies optional user-bound C-stick direction buttons over the right analog stick
fn apply_cstick_buttons(
    state: &mut InputState,
    right: &mut [f32; 2],
    buttons: &PadButtons,
    is_pressed: impl Fn(Button) -> bool,
) {
    let mut bx = 0.0f32;
    let mut by = 0.0f32;
    for (dir, bound) in buttons.cstick_map() {
        if bound.is_some_and(&is_pressed) {
            state.buttons.set(dir, true);
            match dir {
                PadState::C_STICK_RIGHT => bx += 1.0,
                PadState::C_STICK_LEFT => bx -= 1.0,
                PadState::C_STICK_UP => by += 1.0,
                PadState::C_STICK_DOWN => by -= 1.0,
                _ => {}
            }
        }
    }
    if bx != 0.0 || by != 0.0 {
        *right = [bx, by];
    }
}

/// the left stick is the circle pad and the right one the C stick, up positive like the console has it,
/// each once it leans past the deadzone
fn sticks(state: &mut InputState, [x, y]: [f32; 2], [cx, cy]: [f32; 2]) {
    if x.hypot(y) > DEADZONE {
        state.circle_x = x.clamp(-1.0, 1.0);
        state.circle_y = y.clamp(-1.0, 1.0);
    }
    if cx.hypot(cy) > DEADZONE {
        state.c_stick_x = cx.clamp(-1.0, 1.0);
        state.c_stick_y = cy.clamp(-1.0, 1.0);
    }
}

/// a controller button as a person would call it
pub fn button_name(button: Button) -> &'static str {
    match button {
        Button::South => "Bottom face",
        Button::East => "Right face",
        Button::North => "Top face",
        Button::West => "Left face",
        Button::LeftTrigger => "LB / L1",
        Button::RightTrigger => "RB / R1",
        Button::LeftTrigger2 => "LT / L2",
        Button::RightTrigger2 => "RT / R2",
        Button::Select => "Back / Select",
        Button::Start => "Start",
        Button::Mode => "Home",
        Button::LeftThumb => "Left stick click (L3)",
        Button::RightThumb => "Right stick click (R3)",
        Button::DPadUp => "D-pad up",
        Button::DPadDown => "D-pad down",
        Button::DPadLeft => "D-pad left",
        Button::DPadRight => "D-pad right",
        Button::C => "C",
        Button::Z => "Z",
        Button::Unknown => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// w/ no controller, or no way to ask for one, the keyboard's input goes thru as it was
    #[test]
    fn no_controller_leaves_the_keyboard_alone() {
        let gamepads = Gamepads::new(PadButtons::default());
        if gamepads.gilrs.as_ref().is_some_and(|gilrs| gilrs.gamepads().next().is_some()) {
            return;
        }
        let state = InputState { buttons: PadState::A, circle_x: 1.0, circle_y: 0.0, touch: Some((1, 2)), ..InputState::default() };
        let applied = gamepads.apply(state);
        assert_eq!(applied.buttons, PadState::A);
        assert_eq!((applied.circle_x, applied.circle_y, applied.touch), (1.0, 0.0, Some((1, 2))));
    }

    #[test]
    fn classifies_sony_microsoft_and_nintendo_controllers() {
        assert_eq!(classify_controller(Some(0x054C), Some(0x0CE6), "Wireless Controller"), InputGlyphFamily::PlayStation);
        assert_eq!(classify_controller(None, None, "Sony DualSense Edge"), InputGlyphFamily::PlayStation);
        assert_eq!(classify_controller(Some(0x045E), Some(0x02FD), "Xbox Wireless Controller"), InputGlyphFamily::Xbox);
        assert_eq!(classify_controller(None, None, "Controller (XBOX 360 For Windows)"), InputGlyphFamily::Xbox);
        assert_eq!(classify_controller(Some(0x057E), Some(0x2009), "Pro Controller"), InputGlyphFamily::Nintendo);
    }
}
