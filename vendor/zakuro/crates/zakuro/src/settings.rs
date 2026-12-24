//! what the user chose, kept between runs in the system's place for settings

use std::path::{Path, PathBuf};

use gilrs::Button;
use serde::{Deserialize, Serialize};
use winit::keyboard::KeyCode;
use zakuro_core::services::hid::PadState;
use zakuro_gpu::{PipCorner, ScreenLayout, ScreenOrientation};

use crate::single_screen::SingleScreenMode;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    #[default]
    Vulkan,
    OpenGl,
}

/// how the screens are arranged in the window
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Screens {
    #[default]
    Stacked,
    SideBySide,
    TopOnly,
    BottomOnly,
    LargeTop,
    SingleScreen,
}

impl Screens {
    pub const ALL: [Screens; 6] = [
        Screens::SingleScreen,
        Screens::LargeTop,
        Screens::SideBySide,
        Screens::Stacked,
        Screens::TopOnly,
        Screens::BottomOnly,
    ];

    pub fn parse(value: &str) -> Option<Screens> {
        match value.trim().to_ascii_lowercase().as_str() {
            "single" | "single_screen" | "single-screen" | "singlescreen" => Some(Screens::SingleScreen),
            "stacked" => Some(Screens::Stacked),
            "side_by_side" | "side-by-side" | "sidebyside" => Some(Screens::SideBySide),
            "large_top" | "large-top" | "largetop" => Some(Screens::LargeTop),
            "top_only" | "top-only" | "toponly" | "top" => Some(Screens::TopOnly),
            "bottom_only" | "bottom-only" | "bottomonly" | "bottom" => Some(Screens::BottomOnly),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Screens::SingleScreen => "Single screen (smart HUD)",
            Screens::Stacked => "Top over bottom",
            Screens::SideBySide => "Screens side by side",
            Screens::TopOnly => "Top screen only",
            Screens::BottomOnly => "Bottom screen only",
            Screens::LargeTop => "Big top screen, small bottom one",
        }
    }

    pub fn screens(self) -> ScreenLayout {
        match self {
            Screens::SingleScreen => ScreenLayout::SingleScreen,
            Screens::Stacked => ScreenLayout::Stacked,
            Screens::SideBySide => ScreenLayout::SideBySide,
            Screens::TopOnly => ScreenLayout::TopOnly,
            Screens::BottomOnly => ScreenLayout::BottomOnly,
            Screens::LargeTop => ScreenLayout::LargeTop,
        }
    }

    /// the one after it, going round
    pub fn next(self) -> Screens {
        let at = Screens::ALL.iter().position(|&layout| layout == self).unwrap_or(0);
        Screens::ALL[(at + 1) % Screens::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    #[default]
    North,
    East,
    South,
    West,
}

impl Orientation {
    pub const ALL: [Orientation; 4] = [Orientation::North, Orientation::East, Orientation::South, Orientation::West];

    pub fn name(self) -> &'static str {
        match self {
            Orientation::North => "0 degree",
            Orientation::East => "90 degree",
            Orientation::South => "180 degree",
            Orientation::West => "270 degree",
        }
    }

    pub fn screen_orientation(self) -> ScreenOrientation {
        match self {
            Orientation::North => ScreenOrientation::North,
            Orientation::East => ScreenOrientation::East,
            Orientation::South => ScreenOrientation::South,
            Orientation::West => ScreenOrientation::West,
        }
    }
}

/// how the screens' pixels look scaled up to the window
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    #[default]
    Smooth,
    Sharp,
    Pixels,
}

impl Filter {
    pub const ALL: [Filter; 3] = [Filter::Smooth, Filter::Sharp, Filter::Pixels];

    pub fn name(self) -> &'static str {
        match self {
            Filter::Smooth => "Smooth",
            Filter::Sharp => "Sharp",
            Filter::Pixels => "Pixels",
        }
    }

    pub fn screens(self) -> zakuro_gpu::ScreenFilter {
        match self {
            Filter::Smooth => zakuro_gpu::ScreenFilter::Smooth,
            Filter::Sharp => zakuro_gpu::ScreenFilter::Sharp,
            Filter::Pixels => zakuro_gpu::ScreenFilter::Pixels,
        }
    }
}

/// the top screen's shape
/// a game draws into 400x240 whatever this is,
/// so anything but the console's own only looks right w/ a widescreen code on,
/// which makes the game draw a wider scene into those pixels
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopShape {
    #[default]
    Console,
    Wide16x9,
    Wide21x9,
}

impl TopShape {
    pub const ALL: [TopShape; 3] = [TopShape::Console, TopShape::Wide16x9, TopShape::Wide21x9];

    pub fn parse(value: &str) -> Option<TopShape> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "console" | "5:3" | "none" => Some(TopShape::Console),
            "16:9" | "16x9" | "wide16x9" | "wide_16x9" => Some(TopShape::Wide16x9),
            "21:9" | "21x9" | "wide21x9" | "wide_21x9" => Some(TopShape::Wide21x9),
            _ => None,
        }
    }

    pub fn next(self) -> TopShape {
        let at = TopShape::ALL.iter().position(|&shape| shape == self).unwrap_or(0);
        TopShape::ALL[(at + 1) % TopShape::ALL.len()]
    }

    pub fn aspect_env_value(self) -> &'static str {
        match self {
            TopShape::Console => "1.666667",
            TopShape::Wide16x9 => "1.777778",
            TopShape::Wide21x9 => "2.333333",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            TopShape::Console => "The console's, 5:3",
            TopShape::Wide16x9 => "16:9",
            TopShape::Wide21x9 => "21:9",
        }
    }

    /// the top screen's width at its height of 240
    pub fn width(self) -> f32 {
        match self {
            TopShape::Console => 400.0,
            TopShape::Wide16x9 => 240.0 * 16.0 / 9.0,
            TopShape::Wide21x9 => 560.0,
        }
    }
}

/// how the top screen's 3D shows, for games that draw it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stereo3d {
    /// games draw flat, like w/ the console's 3D slider down
    #[default]
    Off,
    Anaglyph,
    SideBySide,
    HalfSideBySide,
    Interlaced,
}

impl Stereo3d {
    pub const ALL: [Stereo3d; 5] = [Stereo3d::Off, Stereo3d::Anaglyph, Stereo3d::SideBySide, Stereo3d::HalfSideBySide, Stereo3d::Interlaced];

    pub fn name(self) -> &'static str {
        match self {
            Stereo3d::Off => "Off",
            Stereo3d::Anaglyph => "Red and cyan glasses",
            Stereo3d::SideBySide => "Side by side",
            Stereo3d::HalfSideBySide => "Side by side, half width",
            Stereo3d::Interlaced => "Alternate rows",
        }
    }

    pub fn mode(self) -> zakuro_gpu::StereoMode {
        match self {
            Stereo3d::Off => zakuro_gpu::StereoMode::Off,
            Stereo3d::Anaglyph => zakuro_gpu::StereoMode::Anaglyph,
            Stereo3d::SideBySide => zakuro_gpu::StereoMode::SideBySide,
            Stereo3d::HalfSideBySide => zakuro_gpu::StereoMode::HalfSideBySide,
            Stereo3d::Interlaced => zakuro_gpu::StereoMode::Interlaced,
        }
    }
}

/// the console's system language, a title reads it from cfg:u and picks its localized text and files by it,
/// the codes the console numbers them by
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Japanese,
    #[default]
    English,
    French,
    German,
    Italian,
    Spanish,
    ChineseSimplified,
    Korean,
    Dutch,
    Portuguese,
    Russian,
    ChineseTraditional,
}

impl Language {
    pub const ALL: [Language; 12] = [
        Language::Japanese,
        Language::English,
        Language::French,
        Language::German,
        Language::Italian,
        Language::Spanish,
        Language::ChineseSimplified,
        Language::Korean,
        Language::Dutch,
        Language::Portuguese,
        Language::Russian,
        Language::ChineseTraditional,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Language::Japanese => "Japanese",
            Language::English => "English",
            Language::French => "French",
            Language::German => "German",
            Language::Italian => "Italian",
            Language::Spanish => "Spanish",
            Language::ChineseSimplified => "Chinese (Simplified)",
            Language::Korean => "Korean",
            Language::Dutch => "Dutch",
            Language::Portuguese => "Portuguese",
            Language::Russian => "Russian",
            Language::ChineseTraditional => "Chinese (Traditional)",
        }
    }

    /// the number the console's blocks give the language
    pub fn code(self) -> u8 {
        match self {
            Language::Japanese => 0,
            Language::English => 1,
            Language::French => 2,
            Language::German => 3,
            Language::Italian => 4,
            Language::Spanish => 5,
            Language::ChineseSimplified => 6,
            Language::Korean => 7,
            Language::Dutch => 8,
            Language::Portuguese => 9,
            Language::Russian => 10,
            Language::ChineseTraditional => 11,
        }
    }
}

/// Active localized text bundle language for Digimon World Re:Digitize Decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecodeTextLang {
    #[default]
    English,
    Portuguese,
    Spanish,
    Japanese,
}

impl DecodeTextLang {
    pub const ALL: [DecodeTextLang; 4] = [
        DecodeTextLang::English,
        DecodeTextLang::Portuguese,
        DecodeTextLang::Spanish,
        DecodeTextLang::Japanese,
    ];

    pub fn parse(value: &str) -> Option<DecodeTextLang> {
        match value.trim().to_ascii_lowercase().as_str() {
            "en" | "eng" | "english" => Some(DecodeTextLang::English),
            "pt" | "pt-br" | "pt_br" | "por" | "portuguese" => Some(DecodeTextLang::Portuguese),
            "es" | "esp" | "spa" | "spanish" | "espanol" | "español" => Some(DecodeTextLang::Spanish),
            "ja" | "jp" | "jpn" | "japanese" => Some(DecodeTextLang::Japanese),
            _ => None,
        }
    }

    pub fn code_str(self) -> &'static str {
        match self {
            DecodeTextLang::English => "en",
            DecodeTextLang::Portuguese => "pt",
            DecodeTextLang::Spanish => "es",
            DecodeTextLang::Japanese => "ja",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            DecodeTextLang::English => "English",
            DecodeTextLang::Portuguese => "Português (PT-BR)",
            DecodeTextLang::Spanish => "Español (ES)",
            DecodeTextLang::Japanese => "Japanese (Original)",
        }
    }

    pub fn pack_locale(self) -> zakuro_gpu::pack::PackLocale {
        match self {
            DecodeTextLang::English => zakuro_gpu::pack::PackLocale::English,
            DecodeTextLang::Portuguese => zakuro_gpu::pack::PackLocale::Portuguese,
            DecodeTextLang::Spanish => zakuro_gpu::pack::PackLocale::Spanish,
            DecodeTextLang::Japanese => zakuro_gpu::pack::PackLocale::Japanese,
        }
    }
}

/// Active controller/input button glyph family for prompts and HUD icons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputGlyphFamily {
    Nintendo,
    Xbox,
    PlayStation,
    #[default]
    KeyboardMouse,
}

impl InputGlyphFamily {
    pub fn code_str(self) -> &'static str {
        match self {
            InputGlyphFamily::Nintendo => "3ds",
            InputGlyphFamily::Xbox => "xbox",
            InputGlyphFamily::PlayStation => "ps",
            InputGlyphFamily::KeyboardMouse => "kb",
        }
    }

    pub fn prompt_variant(self) -> zakuro_gpu::pack::PromptVariant {
        match self {
            InputGlyphFamily::Nintendo => zakuro_gpu::pack::PromptVariant::Nintendo,
            InputGlyphFamily::Xbox => zakuro_gpu::pack::PromptVariant::Xbox,
            InputGlyphFamily::PlayStation => zakuro_gpu::pack::PromptVariant::PlayStation,
            InputGlyphFamily::KeyboardMouse => zakuro_gpu::pack::PromptVariant::KeyboardMouse,
        }
    }
}

/// User preference for dynamic button prompt icons and text tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonPromptMode {
    #[default]
    Auto,
    KeyboardMouse,
    Xbox,
    PlayStation,
    Nintendo,
}

impl ButtonPromptMode {
    pub const ALL: [ButtonPromptMode; 5] = [
        ButtonPromptMode::Auto,
        ButtonPromptMode::KeyboardMouse,
        ButtonPromptMode::Xbox,
        ButtonPromptMode::PlayStation,
        ButtonPromptMode::Nintendo,
    ];

    pub fn parse(value: &str) -> Option<ButtonPromptMode> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(ButtonPromptMode::Auto),
            "kb" | "keyboard" | "kbm" | "keyboard_mouse" => Some(ButtonPromptMode::KeyboardMouse),
            "xbox" | "xinput" => Some(ButtonPromptMode::Xbox),
            "ps" | "playstation" | "dualsense" | "dualshock" => Some(ButtonPromptMode::PlayStation),
            "3ds" | "nintendo" | "console" => Some(ButtonPromptMode::Nintendo),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ButtonPromptMode::Auto => "Auto (match active input device)",
            ButtonPromptMode::KeyboardMouse => "Keyboard / Mouse",
            ButtonPromptMode::Xbox => "Xbox Controller",
            ButtonPromptMode::PlayStation => "PlayStation Controller",
            ButtonPromptMode::Nintendo => "Nintendo 3DS (Original)",
        }
    }

    pub fn resolve(self, detected: InputGlyphFamily) -> InputGlyphFamily {
        match self {
            ButtonPromptMode::Auto => detected,
            ButtonPromptMode::KeyboardMouse => InputGlyphFamily::KeyboardMouse,
            ButtonPromptMode::Xbox => InputGlyphFamily::Xbox,
            ButtonPromptMode::PlayStation => InputGlyphFamily::PlayStation,
            ButtonPromptMode::Nintendo => InputGlyphFamily::Nintendo,
        }
    }
}

/// what the console's cameras see
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraSource {
    /// the computer's camera, on only while a game takes pictures
    #[default]
    Webcam,
    /// a picture from a file, like a QR code's
    Picture,
    /// nothing, black
    Nothing,
}

impl CameraSource {
    pub const ALL: [CameraSource; 3] = [CameraSource::Webcam, CameraSource::Picture, CameraSource::Nothing];

    pub fn name(self) -> &'static str {
        match self {
            CameraSource::Webcam => "The computer's camera",
            CameraSource::Picture => "A picture",
            CameraSource::Nothing => "Nothing",
        }
    }
}

/// what the console's microphone hears
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MicrophoneSource {
    /// the computer's mic, only open while a game listens
    Computer,
    /// nothing except the blowing key
    /// the default, since some games listen all the time (Super Mario 3D Land from its start) and the computer's
    /// mic would stay open w/ them
    #[default]
    Nothing,
}

impl MicrophoneSource {
    pub const ALL: [MicrophoneSource; 2] = [MicrophoneSource::Computer, MicrophoneSource::Nothing];

    pub fn name(self) -> &'static str {
        match self {
            MicrophoneSource::Computer => "The computer's microphone",
            MicrophoneSource::Nothing => "Nothing",
        }
    }
}

/// the keys the console's buttons, circle pad and C stick are on
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Keys {
    pub a: KeyCode,
    pub b: KeyCode,
    pub x: KeyCode,
    pub y: KeyCode,
    pub l: KeyCode,
    pub r: KeyCode,
    pub start: KeyCode,
    pub select: KeyCode,
    pub up: KeyCode,
    pub down: KeyCode,
    pub left: KeyCode,
    pub right: KeyCode,
    pub circle_up: KeyCode,
    pub circle_down: KeyCode,
    pub circle_left: KeyCode,
    pub circle_right: KeyCode,
    pub zl: KeyCode,
    pub zr: KeyCode,
    pub c_up: KeyCode,
    pub c_down: KeyCode,
    pub c_left: KeyCode,
    pub c_right: KeyCode,
}

impl Default for Keys {
    fn default() -> Self {
        Keys {
            a: KeyCode::KeyX,
            b: KeyCode::KeyZ,
            x: KeyCode::KeyS,
            y: KeyCode::KeyA,
            l: KeyCode::KeyQ,
            r: KeyCode::KeyW,
            start: KeyCode::Enter,
            select: KeyCode::Backspace,
            up: KeyCode::ArrowUp,
            down: KeyCode::ArrowDown,
            left: KeyCode::ArrowLeft,
            right: KeyCode::ArrowRight,
            circle_up: KeyCode::KeyI,
            circle_down: KeyCode::KeyK,
            circle_left: KeyCode::KeyJ,
            circle_right: KeyCode::KeyL,
            zl: KeyCode::Digit1,
            zr: KeyCode::Digit2,
            c_up: KeyCode::KeyT,
            c_down: KeyCode::KeyG,
            c_left: KeyCode::KeyF,
            c_right: KeyCode::KeyH,
        }
    }
}

impl Keys {
    /// is a console button on key
    pub fn binds(&self, key: KeyCode) -> bool {
        self.clone().all_mut().into_iter().any(|(_, bound)| *bound == key)
    }

    /// every binding w/ the name it goes by, to show and change them
    pub fn all_mut(&mut self) -> [(&'static str, &mut KeyCode); 22] {
        [
            ("A", &mut self.a),
            ("B", &mut self.b),
            ("X", &mut self.x),
            ("Y", &mut self.y),
            ("L", &mut self.l),
            ("R", &mut self.r),
            ("Start", &mut self.start),
            ("Select", &mut self.select),
            ("D-pad up", &mut self.up),
            ("D-pad down", &mut self.down),
            ("D-pad left", &mut self.left),
            ("D-pad right", &mut self.right),
            ("Circle pad up", &mut self.circle_up),
            ("Circle pad down", &mut self.circle_down),
            ("Circle pad left", &mut self.circle_left),
            ("Circle pad right", &mut self.circle_right),
            ("ZL", &mut self.zl),
            ("ZR", &mut self.zr),
            ("C-stick up", &mut self.c_up),
            ("C-stick down", &mut self.c_down),
            ("C-stick left", &mut self.c_left),
            ("C-stick right", &mut self.c_right),
        ]
    }

    pub fn button_labels_csv(&self) -> String {
        let stick = format!(
            "[{}/{}/{}/{}]",
            keycode_short_name(self.circle_up),
            keycode_short_name(self.circle_left),
            keycode_short_name(self.circle_down),
            keycode_short_name(self.circle_right)
        );
        format!(
            "[{}],[{}],[{}],[{}],[{}],[{}],[{}],[{}],{}",
            keycode_short_name(self.a),
            keycode_short_name(self.b),
            keycode_short_name(self.x),
            keycode_short_name(self.y),
            keycode_short_name(self.l),
            keycode_short_name(self.r),
            keycode_short_name(self.start),
            keycode_short_name(self.select),
            stick
        )
    }
}

pub fn keycode_short_name(key: KeyCode) -> String {
    let raw = format!("{key:?}");
    if let Some(letter) = raw.strip_prefix("Key") {
        return letter.to_owned();
    }
    if let Some(digit) = raw.strip_prefix("Digit") {
        return digit.to_owned();
    }
    match key {
        KeyCode::ArrowUp => "Up".to_owned(),
        KeyCode::ArrowDown => "Down".to_owned(),
        KeyCode::ArrowLeft => "Left".to_owned(),
        KeyCode::ArrowRight => "Right".to_owned(),
        KeyCode::ShiftLeft | KeyCode::ShiftRight => "Shift".to_owned(),
        KeyCode::ControlLeft | KeyCode::ControlRight => "Ctrl".to_owned(),
        KeyCode::AltLeft | KeyCode::AltRight => "Alt".to_owned(),
        _ => raw,
    }
}

/// the controller buttons the console's buttons are on, the face buttons where the 3DS has them instead of by their letters
/// the circle pad is the left stick and the C stick the right one
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PadButtons {
    pub a: Button,
    pub b: Button,
    pub x: Button,
    pub y: Button,
    pub l: Button,
    pub r: Button,
    pub start: Button,
    pub select: Button,
    pub up: Button,
    pub down: Button,
    pub left: Button,
    pub right: Button,
    pub zl: Button,
    pub zr: Button,
    /// Optional button overrides for C-stick camera directions; `None` uses the analog right stick.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c_up: Option<Button>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c_down: Option<Button>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c_left: Option<Button>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub c_right: Option<Button>,
}

impl Default for PadButtons {
    fn default() -> Self {
        PadButtons {
            a: Button::East,
            b: Button::South,
            x: Button::North,
            y: Button::West,
            l: Button::LeftTrigger,
            r: Button::RightTrigger,
            start: Button::Start,
            select: Button::Select,
            up: Button::DPadUp,
            down: Button::DPadDown,
            left: Button::DPadLeft,
            right: Button::DPadRight,
            zl: Button::LeftTrigger2,
            zr: Button::RightTrigger2,
            c_up: None,
            c_down: None,
            c_left: None,
            c_right: None,
        }
    }
}

impl PadButtons {
    /// Optional C-stick button bindings for players who prefer button camera controls over the analog right stick.
    pub fn cstick_all_mut(&mut self) -> [(&'static str, &mut Option<Button>); 4] {
        [
            ("C-stick up", &mut self.c_up),
            ("C-stick down", &mut self.c_down),
            ("C-stick left", &mut self.c_left),
            ("C-stick right", &mut self.c_right),
        ]
    }

    pub fn cstick_map(&self) -> [(PadState, Option<Button>); 4] {
        [
            (PadState::C_STICK_UP, self.c_up),
            (PadState::C_STICK_DOWN, self.c_down),
            (PadState::C_STICK_LEFT, self.c_left),
            (PadState::C_STICK_RIGHT, self.c_right),
        ]
    }
    /// every binding w/ the name it goes by, to show and change them
    pub fn all_mut(&mut self) -> [(&'static str, &mut Button); 14] {
        [
            ("A", &mut self.a),
            ("B", &mut self.b),
            ("X", &mut self.x),
            ("Y", &mut self.y),
            ("L", &mut self.l),
            ("R", &mut self.r),
            ("Start", &mut self.start),
            ("Select", &mut self.select),
            ("D-pad up", &mut self.up),
            ("D-pad down", &mut self.down),
            ("D-pad left", &mut self.left),
            ("D-pad right", &mut self.right),
            ("ZL", &mut self.zl),
            ("ZR", &mut self.zr),
        ]
    }

    /// each of the console's buttons and the controller button it's on
    pub fn map(&self) -> [(PadState, Button); 14] {
        [
            (PadState::A, self.a),
            (PadState::B, self.b),
            (PadState::X, self.x),
            (PadState::Y, self.y),
            (PadState::L, self.l),
            (PadState::R, self.r),
            (PadState::START, self.start),
            (PadState::SELECT, self.select),
            (PadState::UP, self.up),
            (PadState::DOWN, self.down),
            (PadState::LEFT, self.left),
            (PadState::RIGHT, self.right),
            (PadState::ZL, self.zl),
            (PadState::ZR, self.zr),
        ]
    }

    pub fn button_labels_csv(&self, family: InputGlyphFamily) -> String {
        let is_default_faces = self.a == Button::East
            && self.b == Button::South
            && self.x == Button::North
            && self.y == Button::West;
        let effective = if is_default_faces && matches!(family, InputGlyphFamily::Xbox | InputGlyphFamily::PlayStation) {
            PadButtons { a: Button::South, b: Button::East, ..self.clone() }
        } else {
            self.clone()
        };
        let fmt_btn = |b: Button| -> &'static str {
            match (family, b) {
                (InputGlyphFamily::PlayStation, Button::South) => "[Cross]",
                (InputGlyphFamily::PlayStation, Button::East) => "[Circle]",
                (InputGlyphFamily::PlayStation, Button::North) => "[Triangle]",
                (InputGlyphFamily::PlayStation, Button::West) => "[Square]",
                (InputGlyphFamily::PlayStation, Button::LeftTrigger) => "[L1]",
                (InputGlyphFamily::PlayStation, Button::RightTrigger) => "[R1]",
                (InputGlyphFamily::PlayStation, Button::LeftTrigger2) => "[L2]",
                (InputGlyphFamily::PlayStation, Button::RightTrigger2) => "[R2]",
                (InputGlyphFamily::PlayStation, Button::Start) => "[Options]",
                (InputGlyphFamily::PlayStation, Button::Select) => "[Share]",
                (InputGlyphFamily::Xbox, Button::South) => "[A]",
                (InputGlyphFamily::Xbox, Button::East) => "[B]",
                (InputGlyphFamily::Xbox, Button::North) => "[Y]",
                (InputGlyphFamily::Xbox, Button::West) => "[X]",
                (InputGlyphFamily::Xbox, Button::LeftTrigger) => "[LB]",
                (InputGlyphFamily::Xbox, Button::RightTrigger) => "[RB]",
                (InputGlyphFamily::Xbox, Button::LeftTrigger2) => "[LT]",
                (InputGlyphFamily::Xbox, Button::RightTrigger2) => "[RT]",
                (InputGlyphFamily::Xbox, Button::Start) => "[Start]",
                (InputGlyphFamily::Xbox, Button::Select) => "[Back]",
                (_, Button::South) => "[B]",
                (_, Button::East) => "[A]",
                (_, Button::North) => "[X]",
                (_, Button::West) => "[Y]",
                (_, Button::LeftTrigger) => "[L]",
                (_, Button::RightTrigger) => "[R]",
                (_, Button::Start) => "[START]",
                (_, Button::Select) => "[SELECT]",
                _ => "[Pad]",
            }
        };
        format!(
            "{},{},{},{},{},{},{},{},[Left Stick]",
            fmt_btn(effective.a),
            fmt_btn(effective.b),
            fmt_btn(effective.x),
            fmt_btn(effective.y),
            fmt_btn(effective.l),
            fmt_btn(effective.r),
            fmt_btn(effective.start),
            fmt_btn(effective.select),
        )
    }
}

/// what a game has of its own over the general settings, each one left out follows them
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    pub hardware_rasterizer: Option<bool>,
    pub resolution: Option<u32>,
    pub texture_packs: Option<bool>,
    pub frame_interpolation: Option<bool>,
    pub scale: Option<u32>,
    #[serde(deserialize_with = "or_default")]
    pub layout: Option<Screens>,
    #[serde(deserialize_with = "or_default")]
    pub orientation: Option<Orientation>,
    #[serde(deserialize_with = "or_default")]
    pub filter: Option<Filter>,
    pub integer_scale: Option<bool>,
    #[serde(deserialize_with = "or_default")]
    pub top_shape: Option<TopShape>,
    #[serde(deserialize_with = "or_default")]
    pub stereo: Option<Stereo3d>,
    pub depth_3d: Option<u32>,
    #[serde(deserialize_with = "or_default")]
    pub language: Option<Language>,
    pub recompiled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// the folder the library lists games from
    pub games: Option<PathBuf>,
    /// the console's system language, titles pick their localized text and files by it
    #[serde(deserialize_with = "or_default")]
    pub language: Language,
    /// localized Decode BTX text and cutscene subtitle language
    #[serde(default, deserialize_with = "or_default")]
    pub decode_lang: DecodeTextLang,
    /// show synchronized FMV cutscene subtitles when available
    #[serde(default = "default_true")]
    pub cutscene_subtitles: bool,
    /// unlock native delta-scaled 60 FPS pacing for Decode
    #[serde(default = "default_true")]
    pub decode_fps_60: bool,
    /// button prompt icon and text token mode (auto-detect or pinned family)
    #[serde(default, deserialize_with = "or_default")]
    pub button_prompts: ButtonPromptMode,
    #[serde(deserialize_with = "or_default")]
    pub renderer: Renderer,
    /// draw the 3D on the GPU instead of in software
    pub hardware_rasterizer: bool,
    /// how many times the console's res the GPU draws the 3D at
    pub resolution: u32,
    /// draw the texture packs put in games' mods folders
    pub texture_packs: bool,
    /// dump guest textures as PNGs while playing so custom texture packs can be authored
    #[serde(default)]
    pub dump_textures: bool,
    /// integer upscaling factor (1..=4) for dumped texture PNGs
    #[serde(default = "default_one_u32")]
    pub dump_textures_scale: u32,
    /// enable right-stick / C-stick analog 3D field camera control
    #[serde(default = "default_true")]
    pub right_stick_camera: bool,
    /// invert right-stick horizontal camera yaw
    #[serde(default)]
    pub right_stick_invert_x: bool,
    /// invert right-stick vertical camera pitch
    #[serde(default)]
    pub right_stick_invert_y: bool,
    /// right-stick camera rotation sensitivity multiplier (0.25..=2.5)
    #[serde(default = "default_one_f32")]
    pub right_stick_sensitivity: f32,
    /// draw a picture in between each two of a game at 30 fps
    pub frame_interpolation: bool,
    /// run a game's recompiled code when it has some, instead of interpreting everything
    pub recompiled: bool,
    /// window size, times the console's
    pub scale: u32,
    #[serde(deserialize_with = "or_default")]
    pub layout: Screens,
    #[serde(deserialize_with = "or_default")]
    pub orientation: Orientation,
    /// how the screens' pixels look scaled up
    #[serde(deserialize_with = "or_default")]
    pub filter: Filter,
    /// only scale the screens by whole numbers, leaving a border
    pub integer_scale: bool,
    /// how wide the top screen shows
    #[serde(deserialize_with = "or_default")]
    pub top_shape: TopShape,
    /// how the bottom screen HUD behaves inside `Screens::SingleScreen`
    #[serde(default, deserialize_with = "or_default")]
    pub single_screen_mode: SingleScreenMode,
    /// corner anchor for the single-screen PiP
    #[serde(default, deserialize_with = "or_default")]
    pub pip_corner: PipCorner,
    /// how the 3D shows
    #[serde(deserialize_with = "or_default")]
    pub stereo: Stereo3d,
    /// how deep games draw the 3D, the console's slider, 0 to 100
    pub depth_3d: u32,
    /// each eye gets the other's picture
    pub swap_eyes: bool,
    /// 0 to 1
    pub volume: f32,
    pub mute: bool,
    pub show_fps: bool,
    /// a picture behind the library
    pub background: Option<PathBuf>,
    /// how much of it shows, 0 to 1
    pub background_opacity: f32,
    pub keys: Keys,
    pub pad: PadButtons,
    /// the enhancements turned on, by name, for each game by its title id
    pub enhancements: std::collections::BTreeMap<String, Vec<String>>,
    /// what each game has of its own, by its title id
    pub per_game: std::collections::BTreeMap<String, GameSettings>,
    /// what the console's cameras see, and the picture when it's one
    #[serde(deserialize_with = "or_default")]
    pub camera: CameraSource,
    pub camera_picture: Option<PathBuf>,
    /// what the console's mic hears
    #[serde(deserialize_with = "or_default")]
    pub microphone: MicrophoneSource,
    /// the name the player goes by in rooms, the console's own too
    pub nickname: String,
    /// the number that tells this console apart over local wireless, made once
    pub console_id: u64,
    /// the room last joined, and the one opened, its name and port
    pub room_address: String,
    pub room_name: String,
    pub room_port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            games: None,
            language: Language::English,
            decode_lang: DecodeTextLang::English,
            cutscene_subtitles: true,
            decode_fps_60: true,
            button_prompts: ButtonPromptMode::Auto,
            renderer: Renderer::Vulkan,
            hardware_rasterizer: true,
            resolution: 3,
            texture_packs: true,
            dump_textures: false,
            dump_textures_scale: 1,
            right_stick_camera: true,
            right_stick_invert_x: false,
            right_stick_invert_y: false,
            right_stick_sensitivity: 1.0,
            frame_interpolation: false,
            recompiled: true,
            scale: 2,
            layout: Screens::Stacked,
            orientation: Orientation::North,
            filter: Filter::Smooth,
            integer_scale: false,
            top_shape: TopShape::Console,
            single_screen_mode: SingleScreenMode::Auto,
            pip_corner: PipCorner::TopRight,
            stereo: Stereo3d::Off,
            depth_3d: 50,
            swap_eyes: false,
            volume: 1.0,
            mute: false,
            show_fps: false,
            background: None,
            background_opacity: 0.35,
            keys: Keys::default(),
            pad: PadButtons::default(),
            enhancements: std::collections::BTreeMap::new(),
            per_game: std::collections::BTreeMap::new(),
            camera: CameraSource::Webcam,
            camera_picture: None,
            microphone: MicrophoneSource::Nothing,
            nickname: String::new(),
            console_id: 0,
            room_address: String::new(),
            room_name: String::new(),
            room_port: zakuro_core::room::DEFAULT_PORT,
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_one_u32() -> u32 {
    1
}

fn default_one_f32() -> f32 {
    1.0
}

/// a setting's value, or its default when the file holds one this build does not recognize (from a newer Re:Code build),
/// so one value doesn't lose all the others
fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    let value = toml::Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

impl GameSettings {
    /// the settings w/ these over them
    fn over(&self, settings: &mut Settings) {
        settings.hardware_rasterizer = self.hardware_rasterizer.unwrap_or(settings.hardware_rasterizer);
        settings.resolution = self.resolution.unwrap_or(settings.resolution);
        settings.texture_packs = self.texture_packs.unwrap_or(settings.texture_packs);
        settings.frame_interpolation = self.frame_interpolation.unwrap_or(settings.frame_interpolation);
        settings.scale = self.scale.unwrap_or(settings.scale);
        settings.layout = self.layout.unwrap_or(settings.layout);
        settings.orientation = self.orientation.unwrap_or(settings.orientation);
        settings.filter = self.filter.unwrap_or(settings.filter);
        settings.integer_scale = self.integer_scale.unwrap_or(settings.integer_scale);
        settings.top_shape = self.top_shape.unwrap_or(settings.top_shape);
        settings.stereo = self.stereo.unwrap_or(settings.stereo);
        settings.depth_3d = self.depth_3d.unwrap_or(settings.depth_3d);
        settings.language = self.language.unwrap_or(settings.language);
        settings.recompiled = self.recompiled.unwrap_or(settings.recompiled);
    }
}

/// what a game goes by in the settings file, its title id
pub fn game_key(program_id: u64) -> String {
    format!("{program_id:016X}")
}

impl Settings {
    /// the settings a game plays w/, or the general ones w/o a game
    pub fn for_game(&self, program_id: Option<u64>) -> Settings {
        let mut settings = self.clone();
        if let Some(own) = program_id.and_then(|id| self.per_game.get(&game_key(id))) {
            own.over(&mut settings);
        }
        settings
    }

    /// does a game have anything of its own
    pub fn has_own(&self, program_id: u64) -> bool {
        self.per_game.contains_key(&game_key(program_id))
    }

    /// where the console's 3D slider is, down while the 3D is off, so games don't draw a picture nobody sees
    pub fn slider_3d(&self) -> f32 {
        if self.stereo == Stereo3d::Off {
            0.0
        } else {
            self.depth_3d.min(100) as f32 / 100.0
        }
    }

    /// the 3D the presenter shows
    pub fn stereo(&self) -> zakuro_gpu::Stereo {
        zakuro_gpu::Stereo { mode: self.stereo.mode(), swap: self.swap_eyes }
    }

    /// Folds any legacy per-game overrides for Decode (`00040000000AFC00`) into the unified
    /// top-level settings so there is a single authoritative settings surface.
    pub fn consolidate_decode_per_game(&mut self) -> bool {
        let key = game_key(crate::single_screen::DECODE_PROGRAM_ID);
        if let Some(own) = self.per_game.remove(&key) {
            own.over(self);
            return true;
        }
        false
    }

    /// the saved settings, or the defaults when there are none
    pub fn load() -> Settings {
        let Some(primary) = path() else { return Settings::default() };
        let read_path = if primary.exists() {
            primary
        } else {
            legacy_path().filter(|legacy| legacy.exists()).unwrap_or(primary)
        };
        let mut loaded = match std::fs::read_to_string(&read_path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|error| {
                // kept aside, the next save would write over it
                let aside = read_path.with_extension("toml.bad");
                let _ = std::fs::copy(&read_path, &aside);
                log::warn!(
                    "could not read {}, {error}, using the defaults, it is kept as {}",
                    read_path.display(),
                    aside.display()
                );
                Settings::default()
            }),
            Err(_) => Settings::default(),
        };
        loaded.dump_textures_scale = loaded.dump_textures_scale.clamp(1, 4);
        loaded.right_stick_sensitivity = if loaded.right_stick_sensitivity.is_finite() {
            loaded.right_stick_sensitivity.clamp(0.25, 2.5)
        } else {
            1.0
        };
        if loaded.consolidate_decode_per_game() {
            loaded.save();
        }
        loaded
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        let written = toml::to_string_pretty(self)
            .map_err(|error| error.to_string())
            .and_then(|text| write(&path, &text).map_err(|error| error.to_string()));
        if let Err(error) = written {
            log::warn!("could not save the settings to {}, {error}", path.display());
        }
    }
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, text)
}

/// the system's base config directory
fn config_root_dir() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|home| home.join(".config")))
    }
}

/// the system's place for Re:Code settings
fn path() -> Option<PathBuf> {
    config_root_dir().map(|dir| dir.join("Digimon Re-Digitize Re-Code").join("settings.toml"))
}

fn legacy_path() -> Option<PathBuf> {
    let root = config_root_dir()?;
    let legacy_decode = root.join("DecodeNative").join("settings.toml");
    if legacy_decode.exists() {
        return Some(legacy_decode);
    }
    let legacy_dir: String = [122u8, 97, 107, 117, 114, 111].into_iter().map(char::from).collect();
    Some(root.join(legacy_dir).join("settings.toml"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let mut settings =
            Settings { games: Some("/games".into()), show_fps: true, layout: Screens::TopOnly, language: Language::German, ..Settings::default() };
        settings.keys.a = KeyCode::KeyK;
        settings.pad.a = Button::South;
        let text = toml::to_string_pretty(&settings).unwrap();
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), settings);
    }

    #[test]
    fn a_value_this_build_does_not_know_keeps_the_others() {
        let settings: Settings = toml::from_str("show_fps = true\nlayout = \"three_screens\"\nfilter = \"crt\"\n").unwrap();
        assert!(settings.show_fps);
        assert_eq!(settings.layout, Screens::default());
        assert_eq!(settings.filter, Filter::default());
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let settings: Settings = toml::from_str("show_fps = true\n[keys]\na = \"KeyK\"\n").unwrap();
        assert!(settings.show_fps);
        assert_eq!(settings.keys.a, KeyCode::KeyK);
        assert_eq!(settings.keys.b, Keys::default().b);
        assert_eq!(settings.scale, 2);
        assert_eq!(settings.layout, Screens::Stacked);
    }

    /// a game plays w/ what it has of its own and w/ the general settings in everything else, and no other game gets touched
    #[test]
    fn a_game_has_its_own_settings_over_the_general_ones() {
        let mut settings = Settings { resolution: 2, layout: Screens::SideBySide, ..Settings::default() };
        settings.per_game.insert(
            game_key(0x0004_0000_0012_3400),
            GameSettings { orientation: Some(Orientation::East), resolution: Some(5), recompiled: Some(false), ..GameSettings::default() },
        );
        let game = settings.for_game(Some(0x0004_0000_0012_3400));
        assert_eq!(game.orientation, Orientation::East);
        assert_eq!(game.resolution, 5);
        assert!(!game.recompiled);
        assert_eq!(game.layout, Screens::SideBySide);
        for other in [Some(0x0004_0000_0012_3500), None] {
            let general = settings.for_game(other);
            assert_eq!(general, settings);
        }
        assert!(settings.has_own(0x0004_0000_0012_3400));
        assert!(!settings.has_own(0x0004_0000_0012_3500));
    }

    #[test]
    fn a_games_settings_come_back_as_they_were_saved() {
        let mut settings = Settings::default();
        settings.per_game.insert(
            game_key(0x0004_0000_0012_3400),
            GameSettings { orientation: Some(Orientation::West), language: Some(Language::Japanese), texture_packs: Some(false), ..GameSettings::default() },
        );
        let text = toml::to_string_pretty(&settings).unwrap();
        let own = text.split("[per_game.").nth(1).unwrap();
        assert!(!own.contains("resolution"), "only what it has of its own is written for a game");
        assert_eq!(toml::from_str::<Settings>(&text).unwrap(), settings);
    }

    /// a value from a newer Re:Code build leaves the game following the general setting, and takes nothing else w/ it
    #[test]
    fn a_value_this_build_does_not_know_follows_the_general_setting() {
        let text = "[per_game.0004000000123400]\nlayout = \"three_screens\"\nresolution = 4\n";
        let settings: Settings = toml::from_str(text).unwrap();
        let own = &settings.per_game[&game_key(0x0004_0000_0012_3400)];
        assert_eq!(own.layout, None);
        assert_eq!(own.resolution, Some(4));
    }

    #[test]
    fn layouts_go_round() {
        let mut layout = Screens::Stacked;
        for _ in 0..Screens::ALL.len() {
            layout = layout.next();
        }
        assert_eq!(layout, Screens::Stacked);
    }

    #[test]
    fn consolidate_decode_per_game_folds_legacy_overrides_into_unified_settings() {
        let mut settings = Settings {
            resolution: 3,
            layout: Screens::Stacked,
            ..Settings::default()
        };
        settings.per_game.insert(
            game_key(crate::single_screen::DECODE_PROGRAM_ID),
            GameSettings {
                resolution: Some(5),
                layout: Some(Screens::SingleScreen),
                top_shape: Some(TopShape::Wide16x9),
                ..GameSettings::default()
            },
        );
        assert!(settings.consolidate_decode_per_game());
        assert!(!settings.has_own(crate::single_screen::DECODE_PROGRAM_ID));
        assert_eq!(settings.resolution, 5);
        assert_eq!(settings.layout, Screens::SingleScreen);
        assert_eq!(settings.top_shape, TopShape::Wide16x9);
        assert!(!settings.consolidate_decode_per_game());
    }
}
