//! presentation backends

#[cfg(feature = "opengl")]
pub mod gl;
#[cfg(feature = "vulkan")]
pub mod vulkan;
#[cfg(feature = "vulkan")]
mod vulkan_overlay;

/// one screen's pixels, already converted to straight RGBA8, or where they are on the GPU, for a presenter sharing the renderer's device
pub struct ScreenImage<'a> {
    pub width: u32,
    pub height: u32,
    pub pixels: &'a [u8],
    pub gpu: Option<GpuScreen>,
}

impl ScreenImage<'_> {
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || (self.pixels.is_empty() && self.gpu.is_none())
    }
}

/// a screen's picture upright in one of the renderer's images, in the general layout,
/// the Vulkan presenter draws straight from it when both share a device
#[derive(Debug, Clone, Copy)]
pub struct GpuScreen {
    #[cfg(feature = "vulkan")]
    pub(crate) view: ash::vk::ImageView,
    /// where the screen's pixels lie in the image as texture coords, the corner and the size,
    /// then the corners inset by half a texel, filtering stays inside those
    pub(crate) area: [f32; 4],
    pub(crate) bounds: [f32; 4],
}

/// what's drawn over the screens, a UI, as textured triangles in window pixels
#[derive(Default)]
pub struct Overlay {
    /// textures to make or change before drawing
    pub textures: Vec<OverlayTexture>,
    pub meshes: Vec<OverlayMesh>,
    /// textures that go away once this frame is drawn
    pub free: Vec<u64>,
}

/// pixels for a texture of the overlay
pub struct OverlayTexture {
    pub id: u64,
    /// where the pixels go in a texture that exists, none to make it fresh at this size
    pub offset: Option<[u32; 2]>,
    pub size: [u32; 2],
    /// RGBA, premultiplied by alpha, in sRGB
    pub pixels: Vec<u8>,
    /// filtered when scaled, instead of nearest
    pub linear: bool,
}

/// one corner of an overlay triangle
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct OverlayVertex {
    /// window pixels from the top left
    pub position: [f32; 2],
    pub uv: [f32; 2],
    /// premultiplied sRGB
    pub color: [u8; 4],
}

/// triangles of the overlay sharing a texture and a clip
pub struct OverlayMesh {
    pub texture: u64,
    /// the part of the window they may draw in, left, top, right, bottom
    pub clip: [u32; 4],
    pub vertices: Vec<OverlayVertex>,
    pub indices: Vec<u32>,
}

/// where a screen goes in the window, in pixels from the top left
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// corner anchor for the floating Picture-in-Picture HUD in `ScreenLayout::SingleScreen`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipCorner {
    #[default]
    TopRight,
    BottomRight,
    BottomLeft,
    TopLeft,
}

impl PipCorner {
    pub const ALL: [PipCorner; 4] = [
        PipCorner::TopRight,
        PipCorner::BottomRight,
        PipCorner::BottomLeft,
        PipCorner::TopLeft,
    ];

    pub fn next(self) -> PipCorner {
        let idx = Self::ALL.iter().position(|&c| c == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            PipCorner::TopRight => "Top-Right",
            PipCorner::BottomRight => "Bottom-Right",
            PipCorner::BottomLeft => "Bottom-Left",
            PipCorner::TopLeft => "Top-Left",
        }
    }
}

/// active single-screen sub-mode inside a fixed single-monitor canvas
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SingleScreenSpec {
    /// 100% full-canvas top screen (cutscenes, dialogue, title, FMV, or hidden HUD)
    CinematicFull,
    /// 100% full-canvas top screen with a floating corner PiP (cropped minimap or full 4:3 bottom HUD)
    CornerPip {
        corner: PipCorner,
        /// normalized `[u0, v0, du, dv]` sub-rectangle within the `320x240` bottom screen
        uv_crop: [f32; 4],
        /// PiP height relative to the top screen's height
        height_ratio: f32,
        /// inset margin from the top screen edges relative to the top screen's height
        margin_ratio: f32,
    },
    /// side-by-side dual-deck view inside the single-screen canvas (top status on left, interactive 4:3 menu on right)
    InteractiveDeck,
}

impl Default for SingleScreenSpec {
    fn default() -> Self {
        SingleScreenSpec::CornerPip {
            corner: PipCorner::TopRight,
            uv_crop: [0.0, 0.0, 1.0, 1.0],
            height_ratio: 0.28,
            margin_ratio: 0.03,
        }
    }
}

/// one placed screen draw, carrying its window viewport, image source, and normalized UV crop
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub viewport: Viewport,
    pub shown: Shown,
    pub uv_crop: [f32; 4],
}

/// composes a `[u0, v0, du, dv]` sub-crop onto an `[ax, ay, aw, ah, bmin_x, bmin_y, bmax_x, bmax_y]` push-constant block
pub fn compose_sub_crop(base: [f32; 8], sub: [f32; 4]) -> [f32; 8] {
    if sub == [0.0, 0.0, 1.0, 1.0] {
        return base;
    }
    let [bx, by, bw, bh, min_x, min_y, max_x, max_y] = base;
    let [su, sv, sw, sh] = sub;
    let ax = bx + su * bw;
    let ay = by + sv * bh;
    let aw = sw * bw;
    let ah = sh * bh;
    [
        ax,
        ay,
        aw,
        ah,
        ax.max(min_x),
        ay.max(min_y),
        (ax + aw).min(max_x),
        (ay + ah).min(max_y),
    ]
}

/// how the screens are arranged in the window
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenLayout {
    /// the top screen over the bottom one, like on the console
    #[default]
    Stacked,
    /// next to each other, the top screen on the left
    SideBySide,
    /// the top screen alone
    TopOnly,
    /// the bottom screen alone
    BottomOnly,
    /// the top screen big, the bottom one small at its lower right
    LargeTop,
    /// unified single-screen canvas with adaptive PiP / dual-deck sub-views
    SingleScreen,
}

/// the orientation of both screens, north is up
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenOrientation {
    #[default]
    North,
    East,
    South,
    West,
}

impl ScreenOrientation {
    pub fn is_portrait(&self) -> bool {
        *self == Self::East || *self == Self::West
    }

    /// clockwise rotation in degrees
    pub(crate) fn clockwise_angle(&self) -> i32 {
        match self {
            ScreenOrientation::North => 0,
            ScreenOrientation::East => 90,
            ScreenOrientation::South => 180,
            ScreenOrientation::West => 270,
        }
    }
}

/// how the screens' pixels are drawn when scaled to the window
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScreenFilter {
    /// blended between pixels
    #[default]
    Smooth,
    /// whole pixels kept sharp and blended only where two meet, so a screen scaled by an odd amount stays crisp w/o stairs
    Sharp,
    /// every pixel a square of the nearest one
    Pixels,
}

impl ScreenFilter {
    /// the number the present shaders know it by
    pub(crate) fn mode(self) -> i32 {
        match self {
            ScreenFilter::Smooth => 0,
            ScreenFilter::Pixels => 1,
            ScreenFilter::Sharp => 2,
        }
    }
}

impl ScreenLayout {
    /// the size the screens take up together at the console's res, w/ the top screen top_width wide
    pub fn size(self, top_width: f32) -> (u32, u32) {
        let (width, height) = self.size_f(top_width);
        (width.ceil() as u32, height as u32)
    }

    fn size_f(self, top_width: f32) -> (f32, f32) {
        match self {
            ScreenLayout::Stacked => (top_width.max(320.0), 480.0),
            ScreenLayout::SideBySide => (top_width + 320.0, 240.0),
            ScreenLayout::TopOnly | ScreenLayout::SingleScreen => (top_width, 240.0),
            ScreenLayout::BottomOnly => (320.0, 240.0),
            ScreenLayout::LargeTop => (top_width + LARGE_TOP_BOTTOM.0 as f32, 240.0),
        }
    }
}

/// the top screen's width at the console's res, its own shape
/// a wider one shows a game that a widescreen code makes draw a wider scene into the same 400x240
pub const TOP_WIDTH: f32 = 400.0;

/// the bottom screen's size next to the big top one, half the console's
const LARGE_TOP_BOTTOM: (u32, u32) = (160, 120);

/// figures out where the screens go in a window, keeping the 3DS's aspect ratio (or the top screen top_w wide),
/// rotating and centering them, scaled by a whole number when integer asks and the window has room
/// a screen that doesn't show has no place
pub fn layout(window_width: u32, window_height: u32, arrangement: ScreenLayout, orientation: ScreenOrientation, top_w: f32, integer: bool) -> (Option<Viewport>, Option<Viewport>) {
    let (layout_width, layout_height) = arrangement.size_f(top_w);
    let (total_width, total_height) = if matches!(orientation, ScreenOrientation::East | ScreenOrientation::West) {
        (layout_height, layout_width)
    } else {
        (layout_width, layout_height)
    };

    let mut scale = (window_width as f32 / total_width).min(window_height as f32 / total_height);
    if integer && scale >= 1.0 {
        scale = scale.floor();
    }

    let top = (arrangement != ScreenLayout::BottomOnly).then_some(Viewport {
        x: 0.0,
        y: 0.0,
        width: top_w * scale,
        height: 240.0 * scale,
    });
    let bottom = match arrangement {
        // the bottom screen is narrower, so it's centered under the top one
        ScreenLayout::Stacked => Some(Viewport {
            x: (layout_width - 320.0) / 2.0 * scale,
            y: 240.0 * scale,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
        ScreenLayout::SideBySide => Some(Viewport {
            x: top_w * scale,
            y: 0.0,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
        ScreenLayout::LargeTop => {
            // half the top screen's scale, a whole number of it when the
            // screens are scaled by whole numbers
            let half = (LARGE_TOP_BOTTOM.0 as f32 / 320.0) * scale;
            let small = if integer && half >= 1.0 { half.floor() } else { half };
            Some(Viewport {
                x: top_w * scale,
                y: 240.0 * scale - 240.0 * small,
                width: 320.0 * small,
                height: 240.0 * small,
            })
        }
        ScreenLayout::TopOnly | ScreenLayout::SingleScreen => None,
        ScreenLayout::BottomOnly => Some(Viewport {
            x: 0.0,
            y: 0.0,
            width: 320.0 * scale,
            height: 240.0 * scale,
        }),
    };

    let canvas_width = layout_width * scale;
    let canvas_height = layout_height * scale;
    let rotate = |viewport: Viewport| {
        let Viewport { x, y, width, height } = viewport;
        let (x, y, width, height) = match orientation {
            ScreenOrientation::North => (x, y, width, height),
            ScreenOrientation::East => (canvas_height - y - height, x, height, width),
            ScreenOrientation::South => (canvas_width - x - width, canvas_height - y - height, width, height),
            ScreenOrientation::West => (y, canvas_width - x - width, height, width),
        };
        Viewport { x, y, width, height }
    };
    let (top, bottom) = (top.map(rotate), bottom.map(rotate));

    let mut offset_x = (window_width as f32 - total_width * scale) / 2.0;
    let mut offset_y = (window_height as f32 - total_height * scale) / 2.0;
    if integer {
        // whole pixels, or every texel wouldn't get the same size
        offset_x = offset_x.floor();
        offset_y = offset_y.floor();
    }
    let offset = |viewport: Viewport| Viewport {
        x: offset_x + viewport.x,
        y: offset_y + viewport.y,
        ..viewport
    };
    (top.map(offset), bottom.map(offset))
}

/// how the top screen's two pictures (one per eye) get shown when the title draws in 3D
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StereoMode {
    /// the left eye's picture alone, like w/ the 3D slider down
    #[default]
    Off,
    /// the eyes mixed into red for the left one and cyan for the right, for
    /// glasses of those colors
    Anaglyph,
    /// each eye in its half of the window, for 3D TVs and headsets
    SideBySide,
    /// the same squeezed to half width, a 3D TV stretches it back
    HalfSideBySide,
    /// the eyes on alternate rows of the window, for passive 3D monitors
    Interlaced,
}

/// the 3D a presenter shows
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stereo {
    pub mode: StereoMode,
    /// the right eye's picture where the left one's goes, for cross eyed viewing, glasses worn backwards or rows counted the other way
    pub swap: bool,
}

/// which picture a place in the window shows
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// the top screen, as the left eye sees it
    Top,
    /// the top screen as the right eye sees it
    Right,
    Bottom,
    /// the top screen's two pictures mixed like the stereo mode does
    Both,
}

/// computes the top and optional bottom placements (including normalized UV crop) for `ScreenLayout::SingleScreen`
pub fn single_screen_layout(
    window_width: u32,
    window_height: u32,
    orientation: ScreenOrientation,
    top_w: f32,
    integer: bool,
    spec: SingleScreenSpec,
) -> (Option<(Viewport, [f32; 4])>, Option<(Viewport, [f32; 4])>) {
    let (Some(canvas), _) = layout(
        window_width,
        window_height,
        ScreenLayout::SingleScreen,
        orientation,
        top_w,
        integer,
    ) else {
        return (None, None);
    };
    let whole = [0.0, 0.0, 1.0, 1.0];
    if orientation != ScreenOrientation::North {
        return (Some((canvas, whole)), None);
    }
    match spec {
        SingleScreenSpec::CinematicFull => (Some((canvas, whole)), None),
        SingleScreenSpec::CornerPip {
            corner,
            uv_crop,
            height_ratio,
            margin_ratio,
        } => {
            let crop_w_px = (uv_crop[2].clamp(0.05, 1.0)) * 320.0;
            let crop_h_px = (uv_crop[3].clamp(0.05, 1.0)) * 240.0;
            let aspect = crop_w_px / crop_h_px;
            let pip_h = (canvas.height * height_ratio.clamp(0.12, 0.65)).round().max(1.0);
            let pip_w = (pip_h * aspect).round().max(1.0).min(canvas.width);
            let margin = (canvas.height * margin_ratio.clamp(0.0, 0.15)).round();
            let (px, py) = match corner {
                PipCorner::TopRight => (canvas.x + canvas.width - margin - pip_w, canvas.y + margin),
                PipCorner::BottomRight => (
                    canvas.x + canvas.width - margin - pip_w,
                    canvas.y + canvas.height - margin - pip_h,
                ),
                PipCorner::BottomLeft => (canvas.x + margin, canvas.y + canvas.height - margin - pip_h),
                PipCorner::TopLeft => (canvas.x + margin, canvas.y + margin),
            };
            let pip = Viewport {
                x: px,
                y: py,
                width: pip_w,
                height: pip_h,
            };
            (Some((canvas, whole)), Some((pip, uv_crop)))
        }
        SingleScreenSpec::InteractiveDeck => {
            let pad = (canvas.height * 0.035).round();
            let gap = (canvas.height * 0.025).round().max(8.0);
            let avail_w = (canvas.width - 2.0 * pad - gap).max(2.0);
            let avail_h = (canvas.height - 2.0 * pad).max(1.0);
            let aspect_top = (top_w / 240.0).max(1.0);
            let aspect_btm = 320.0 / 240.0;
            let panel_h = (avail_w / (aspect_top + aspect_btm)).min(avail_h).floor().max(1.0);
            let top_pw = (panel_h * aspect_top).floor().max(1.0);
            let btm_pw = (panel_h * aspect_btm).floor().max(1.0);
            let total_w = top_pw + gap + btm_pw;
            let start_x = (canvas.x + (canvas.width - total_w) * 0.5).floor();
            let start_y = (canvas.y + (canvas.height - panel_h) * 0.5).floor();
            let top_vp = Viewport {
                x: start_x,
                y: start_y,
                width: top_pw,
                height: panel_h,
            };
            let btm_vp = Viewport {
                x: start_x + top_pw + gap,
                y: start_y,
                width: btm_pw,
                height: panel_h,
            };
            (Some((top_vp, whole)), Some((btm_vp, whole)))
        }
    }
}

/// resolves the active bottom-screen touch viewport and normalized UV sub-crop for hit-testing mouse clicks
pub fn touch_viewport(
    window_width: u32,
    window_height: u32,
    arrangement: ScreenLayout,
    orientation: ScreenOrientation,
    top_width: f32,
    integer: bool,
    single_screen: SingleScreenSpec,
) -> Option<(Viewport, [f32; 4])> {
    if arrangement == ScreenLayout::SingleScreen {
        single_screen_layout(
            window_width,
            window_height,
            orientation,
            top_width,
            integer,
            single_screen,
        )
        .1
    } else {
        layout(window_width, window_height, arrangement, orientation, top_width, integer)
            .1
            .map(|vp| (vp, [0.0, 0.0, 1.0, 1.0]))
    }
}

/// full placement list including UV crops for `SingleScreen` and classic layouts
pub fn place_cropped(
    window_width: u32,
    window_height: u32,
    arrangement: ScreenLayout,
    orientation: ScreenOrientation,
    top_width: f32,
    integer: bool,
    stereo: Stereo,
    right: bool,
    single_screen: SingleScreenSpec,
) -> Vec<Placement> {
    if arrangement == ScreenLayout::SingleScreen && stereo.mode == StereoMode::Off {
        let (top, bottom) = single_screen_layout(
            window_width,
            window_height,
            orientation,
            top_width,
            integer,
            single_screen,
        );
        return top
            .map(|(viewport, uv_crop)| Placement {
                viewport,
                shown: Shown::Top,
                uv_crop,
            })
            .into_iter()
            .chain(bottom.map(|(viewport, uv_crop)| Placement {
                viewport,
                shown: Shown::Bottom,
                uv_crop,
            }))
            .collect();
    }
    place(
        window_width,
        window_height,
        arrangement,
        orientation,
        top_width,
        integer,
        stereo,
        right,
    )
    .into_iter()
    .map(|(viewport, shown)| Placement {
        viewport,
        shown,
        uv_crop: [0.0, 0.0, 1.0, 1.0],
    })
    .collect()
}

/// composites upright RGBA8 top (`top_px`, `top_src_w x top_src_h`) and bottom (`btm_px`, `btm_src_w x btm_src_h`) buffers
/// into a single `out_w x out_h` RGBA8 canvas using `SingleScreenSpec` (with subtle Digivice cyan framing on PiP/Deck)
pub fn compose_single_screen_rgba(
    out_w: u32,
    out_h: u32,
    top_w_logical: f32,
    spec: SingleScreenSpec,
    top_px: (&[u8], u32, u32),
    btm_px: (&[u8], u32, u32),
) -> Vec<u8> {
    let mut canvas = vec![0u8; (out_w * out_h * 4) as usize];
    for px in canvas.chunks_exact_mut(4) {
        px.copy_from_slice(&[10, 14, 22, 255]);
    }
    let blit = |dst: &mut [u8], vp: Viewport, crop: [f32; 4], src: (&[u8], u32, u32)| {
        let (sbuf, sw, sh) = src;
        if sw == 0 || sh == 0 || sbuf.len() < (sw * sh * 4) as usize {
            return;
        }
        let x0 = (vp.x.round() as i32).max(0) as u32;
        let y0 = (vp.y.round() as i32).max(0) as u32;
        let x1 = ((vp.x + vp.width).round() as i32).clamp(0, out_w as i32) as u32;
        let y1 = ((vp.y + vp.height).round() as i32).clamp(0, out_h as i32) as u32;
        let vw = vp.width.max(1.0);
        let vh = vp.height.max(1.0);
        for y in y0..y1 {
            let v = crop[1] + ((y as f32 + 0.5 - vp.y) / vh).clamp(0.0, 1.0) * crop[3];
            let sy = ((v * sh as f32) as u32).min(sh - 1);
            for x in x0..x1 {
                let u = crop[0] + ((x as f32 + 0.5 - vp.x) / vp_w_safe(vw)).clamp(0.0, 1.0) * crop[2];
                let sx = ((u * sw as f32) as u32).min(sw - 1);
                let si = ((sy * sw + sx) * 4) as usize;
                let di = ((y * out_w + x) * 4) as usize;
                dst[di..di + 3].copy_from_slice(&sbuf[si..si + 3]);
                dst[di + 3] = 255;
            }
        }
    };
    fn vp_w_safe(w: f32) -> f32 {
        w.max(1.0)
    }
    let draw_frame = |dst: &mut [u8], vp: Viewport, rgb: [u8; 3]| {
        let x0 = (vp.x.round() as i32 - 2).max(0) as u32;
        let y0 = (vp.y.round() as i32 - 2).max(0) as u32;
        let x1 = ((vp.x + vp.width).round() as i32 + 2).clamp(0, out_w as i32) as u32;
        let y1 = ((vp.y + vp.height).round() as i32 + 2).clamp(0, out_h as i32) as u32;
        let ix0 = (vp.x.round() as i32).max(0) as u32;
        let iy0 = (vp.y.round() as i32).max(0) as u32;
        let ix1 = ((vp.x + vp.width).round() as i32).clamp(0, out_w as i32) as u32;
        let iy1 = ((vp.y + vp.height).round() as i32).clamp(0, out_h as i32) as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                if x >= ix0 && x < ix1 && y >= iy0 && y < iy1 {
                    continue;
                }
                let di = ((y * out_w + x) * 4) as usize;
                dst[di..di + 3].copy_from_slice(&rgb);
                dst[di + 3] = 255;
            }
        }
    };

    let (top_place, btm_place) = single_screen_layout(
        out_w,
        out_h,
        ScreenOrientation::North,
        top_w_logical,
        false,
        spec,
    );
    if let Some((vp, crop)) = top_place {
        blit(&mut canvas, vp, crop, top_px);
        if matches!(spec, SingleScreenSpec::InteractiveDeck) {
            draw_frame(&mut canvas, vp, [52, 118, 168]);
        }
    }
    if let Some((vp, crop)) = btm_place {
        blit(&mut canvas, vp, crop, btm_px);
        draw_frame(&mut canvas, vp, [90, 210, 255]);
    }
    canvas
}

/// the screens a frame draws, where and from which picture
/// the 3D shows when the title drew a picture for the right eye,
/// side by side shows the left one's twice otherwise so a 3D TV keeps its halves
pub fn place(window_width: u32, window_height: u32, arrangement: ScreenLayout, orientation: ScreenOrientation, top_width: f32, integer: bool, stereo: Stereo, right: bool) -> Vec<(Viewport, Shown)> {
    let screens = |(top, bottom): (Option<Viewport>, Option<Viewport>), eye: Shown| {
        top.map(|viewport| (viewport, eye)).into_iter().chain(bottom.map(|viewport| (viewport, Shown::Bottom)))
    };
    let (first, second) = match (right, stereo.swap) {
        (false, _) => (Shown::Top, Shown::Top),
        (true, false) => (Shown::Top, Shown::Right),
        (true, true) => (Shown::Right, Shown::Top),
    };
    match stereo.mode {
        StereoMode::Off => screens(layout(window_width, window_height, arrangement, orientation, top_width, integer), Shown::Top).collect(),
        StereoMode::Anaglyph | StereoMode::Interlaced => {
            let top = if right { Shown::Both } else { Shown::Top };
            screens(layout(window_width, window_height, arrangement, orientation, top_width, integer), top).collect()
        }
        StereoMode::SideBySide => {
            // each half a window of its own
            let half = window_width / 2;
            let places = layout(half, window_height, arrangement, orientation, top_width, integer);
            let moved = |(viewport, shown): (Viewport, Shown)| (Viewport { x: viewport.x + half as f32, ..viewport }, shown);
            screens(places, first).chain(screens(places, second).map(moved)).collect()
        }
        StereoMode::HalfSideBySide => {
            // the whole window's places, squeezed into each half
            let places = layout(window_width, window_height, arrangement, orientation, top_width, integer);
            let half = window_width as f32 / 2.0;
            let squeezed = |by: f32| move |(viewport, shown): (Viewport, Shown)| {
                (Viewport { x: viewport.x / 2.0 + by, width: viewport.width / 2.0, ..viewport }, shown)
            };
            screens(places, first).map(squeezed(0.0)).chain(screens(places, second).map(squeezed(half))).collect()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PresentError {
    #[error("{0}")]
    Backend(String),
    #[error("the swapchain is out of date and was recreated")]
    OutOfDate,
}

pub trait Presenter {
    fn name(&self) -> &'static str;

    /// draws both screens into the window, and the overlay over them
    /// right is the top screen's picture for the right eye, empty when the title draws no 3D or none is shown
    fn present(
        &mut self,
        top: ScreenImage<'_>,
        bottom: ScreenImage<'_>,
        right: ScreenImage<'_>,
        overlay: &Overlay,
    ) -> Result<(), PresentError>;

    /// the window changed size
    fn resize(&mut self, width: u32, height: u32);

    /// how the screens are arranged from the next frame on
    fn set_layout(&mut self, arrangement: ScreenLayout);

    /// sets the orientation of both screens
    fn set_orientation(&mut self, orientation: ScreenOrientation);

    /// how wide the top screen shows, TOP_WIDTH for the console's shape
    fn set_top_width(&mut self, width: f32);

    /// how the screens are filtered, and if they're scaled by whole numbers, from the next frame on
    fn set_scaling(&mut self, filter: ScreenFilter, integer: bool);

    /// how the 3D shows from the next frame on
    fn set_stereo(&mut self, stereo: Stereo);

    /// sets the active sub-view configuration when `ScreenLayout::SingleScreen` is active
    fn set_single_screen(&mut self, spec: SingleScreenSpec);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(viewport: Viewport) -> (f32, f32, f32, f32) {
        (viewport.x, viewport.y, viewport.width, viewport.height)
    }

    #[test]
    fn layout_keeps_the_aspect_ratio_and_centers() {
        // a window exactly 400x480 needs no scaling or offset
        let (top, bottom) = layout(400, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!(top.x, 0.0);
        assert_eq!(top.y, 0.0);
        assert_eq!(top.width, 400.0);
        assert_eq!(bottom.y, 240.0);
        assert_eq!(bottom.x, 40.0);
        assert_eq!(bottom.width, 320.0);

        // doubling both dimensions doubles the scale
        let top = layout(800, 960, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false).0.unwrap();
        assert_eq!(top.width, 800.0);
        assert_eq!(top.height, 480.0);

        // a window that's too wide letterboxes horizontally
        let top = layout(1000, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false).0.unwrap();
        assert_eq!(top.width, 400.0);
        assert_eq!(top.x, 300.0);
    }

    #[test]
    fn the_other_layouts_place_the_screens_their_way() {
        // side by side, the bottom screen starts where the top one ends
        let (top, bottom) = layout(1440, 480, ScreenLayout::SideBySide, ScreenOrientation::North, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.y, top.width), (0.0, 0.0, 800.0));
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (800.0, 0.0, 640.0, 480.0));

        // the top screen alone fills a window of its shape, and a taller
        // one centers it
        let (top, bottom) = layout(800, 960, ScreenLayout::TopOnly, ScreenOrientation::North, TOP_WIDTH, false);
        assert!(bottom.is_none());
        let top = top.unwrap();
        assert_eq!((top.x, top.y, top.width, top.height), (0.0, 240.0, 800.0, 480.0));

        // and so does the bottom screen alone, a wider window centering it
        let (top, bottom) = layout(800, 480, ScreenLayout::BottomOnly, ScreenOrientation::North, TOP_WIDTH, false);
        assert!(top.is_none());
        let bottom = bottom.unwrap();
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (80.0, 0.0, 640.0, 480.0));
    }

    #[test]
    fn all_layouts_center_the_visible_screens() {
        for (arrangement, expected) in [
            (ScreenLayout::Stacked, (Some((100.0, 20.0, 800.0, 480.0)), Some((180.0, 500.0, 640.0, 480.0)))),
            (ScreenLayout::SideBySide, (Some((140.0, 380.0, 400.0, 240.0)), Some((540.0, 380.0, 320.0, 240.0)))),
            (ScreenLayout::LargeTop, (Some((220.0, 380.0, 400.0, 240.0)), Some((620.0, 500.0, 160.0, 120.0)))),
            (ScreenLayout::TopOnly, (Some((100.0, 260.0, 800.0, 480.0)), None)),
            (ScreenLayout::BottomOnly, (None, Some((20.0, 140.0, 960.0, 720.0)))),
        ] {
            let (top, bottom) = layout(1000, 1000, arrangement, ScreenOrientation::North, TOP_WIDTH, true);
            assert_eq!((top.map(bounds), bottom.map(bounds)), expected, "{arrangement:?}");
        }
    }

    #[test]
    fn the_large_top_screen_takes_most_of_the_window() {
        // the bottom screen at half size sits at the top one's lower right
        let (top, bottom) = layout(1120, 480, ScreenLayout::LargeTop, ScreenOrientation::North, TOP_WIDTH, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.y, top.width, top.height), (0.0, 0.0, 800.0, 480.0));
        assert_eq!((bottom.x, bottom.y, bottom.width, bottom.height), (800.0, 240.0, 320.0, 240.0));
    }

    /// a wider top screen fills a window of its shape, and the screens
    /// around it move over to make room
    #[test]
    fn a_wider_top_screen_takes_its_shape() {
        let wide = 240.0 * 16.0 / 9.0;
        let (top, _) = layout(1920, 1080, ScreenLayout::TopOnly, ScreenOrientation::North, wide, false);
        let top = top.unwrap();
        assert_eq!((top.x, top.y, top.width.round(), top.height), (0.0, 0.0, 1920.0, 1080.0));

        // stacked, the bottom screen stays centered under it
        let (top, bottom) = layout(560, 480, ScreenLayout::Stacked, ScreenOrientation::North, 560.0, false);
        let (top, bottom) = (top.unwrap(), bottom.unwrap());
        assert_eq!((top.x, top.width), (0.0, 560.0));
        assert_eq!((bottom.x, bottom.width), (120.0, 320.0));

        // side by side, it starts where the top screen ends
        let (_, bottom) = layout(880, 240, ScreenLayout::SideBySide, ScreenOrientation::North, 560.0, false);
        assert_eq!(bottom.unwrap().x, 560.0);
        assert_eq!(ScreenLayout::TopOnly.size(wide), (427, 240));
    }

    /// the screens each stereo mode draws, from which picture and where
    #[test]
    fn the_stereo_modes_place_the_eyes() {
        let on = |mode| Stereo { mode, swap: false };
        let shown = |places: &[(Viewport, Shown)]| places.iter().map(|(_, shown)| *shown).collect::<Vec<_>>();
        let at = |places: &[(Viewport, Shown)], index: usize| {
            let viewport = places[index].0;
            (viewport.x, viewport.y, viewport.width, viewport.height)
        };

        // off, or a title drawing no 3D, the screens as ever
        let off = place(400, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::Off), true);
        assert_eq!(shown(&off), [Shown::Top, Shown::Bottom]);
        let flat = place(400, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::Anaglyph), false);
        assert_eq!(shown(&flat), [Shown::Top, Shown::Bottom]);

        // red and cyan or rows, both pictures where the top screen goes
        let mixed = place(400, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::Interlaced), true);
        assert_eq!(shown(&mixed), [Shown::Both, Shown::Bottom]);
        assert_eq!(at(&mixed, 0), (0.0, 0.0, 400.0, 240.0));

        // side by side, each half a window of its own
        let halves = place(800, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::SideBySide), true);
        assert_eq!(shown(&halves), [Shown::Top, Shown::Bottom, Shown::Right, Shown::Bottom]);
        assert_eq!(at(&halves, 0), (0.0, 0.0, 400.0, 240.0));
        assert_eq!(at(&halves, 2), (400.0, 0.0, 400.0, 240.0));
        assert_eq!(at(&halves, 3), (440.0, 240.0, 320.0, 240.0));

        // squeezed, the whole window's places at half width in each half
        let squeezed = place(800, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::HalfSideBySide), true);
        assert_eq!(shown(&squeezed), [Shown::Top, Shown::Bottom, Shown::Right, Shown::Bottom]);
        assert_eq!(at(&squeezed, 0), (100.0, 0.0, 200.0, 240.0));
        assert_eq!(at(&squeezed, 1), (120.0, 240.0, 160.0, 240.0));
        assert_eq!(at(&squeezed, 2), (500.0, 0.0, 200.0, 240.0));

        // swapped, the right eye on the left, and w/ no 3D drawn both halves are the left eye's
        let swapped = place(800, 480, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, false, Stereo { mode: StereoMode::SideBySide, swap: true }, true);
        assert_eq!(shown(&swapped), [Shown::Right, Shown::Bottom, Shown::Top, Shown::Bottom]);
        let flat = place(800, 480, ScreenLayout::TopOnly, ScreenOrientation::North, TOP_WIDTH, false, on(StereoMode::SideBySide), false);
        assert_eq!(shown(&flat), [Shown::Top, Shown::Top]);
    }

    #[test]
    fn the_screens_rotate_together() {
        use ScreenOrientation::{East, South, West};

        for (orientation, width, height, expected) in [
            (East, 240, 560, ((0.0, 0.0, 240.0, 400.0), (0.0, 400.0, 120.0, 160.0))),
            (South, 560, 240, ((160.0, 0.0, 400.0, 240.0), (0.0, 0.0, 160.0, 120.0))),
            (West, 240, 560, ((0.0, 160.0, 240.0, 400.0), (120.0, 0.0, 120.0, 160.0))),
        ] {
            let (top, bottom) = layout(width, height, ScreenLayout::LargeTop, orientation, TOP_WIDTH, false);
            assert_eq!((bounds(top.unwrap()), bounds(bottom.unwrap())), expected, "{orientation:?}");
        }
    }

    #[test]
    fn rotated_layouts_keep_integer_scaling() {
        let (top, bottom) = layout(1001, 1201, ScreenLayout::Stacked, ScreenOrientation::East, 560.0, true);
        assert_eq!(bounds(top.unwrap()), (500.0, 40.0, 480.0, 1120.0));
        assert_eq!(bounds(bottom.unwrap()), (20.0, 280.0, 480.0, 640.0));
    }

    #[test]
    fn stereo_places_rotate_within_each_eye() {
        for (mode, width, expected) in [
            (StereoMode::SideBySide, 960, [
                (240.0, 0.0, 240.0, 400.0), (0.0, 40.0, 240.0, 320.0),
                (720.0, 0.0, 240.0, 400.0), (480.0, 40.0, 240.0, 320.0),
            ]),
            (StereoMode::HalfSideBySide, 480, [
                (120.0, 0.0, 120.0, 400.0), (0.0, 40.0, 120.0, 320.0),
                (360.0, 0.0, 120.0, 400.0), (240.0, 40.0, 120.0, 320.0),
            ]),
        ] {
            let places = place(width, 400, ScreenLayout::Stacked, ScreenOrientation::East,
                TOP_WIDTH, false, Stereo { mode, swap: false }, true);
            let actual: Vec<_> = places.iter().map(|(viewport, _)| bounds(*viewport)).collect();
            assert_eq!(actual, expected, "{mode:?}");
        }
    }

    #[test]
    fn integer_scaling_keeps_whole_multiples() {
        // 2.5 times fits, 2 is used and the rest is border
        let top = layout(1000, 1200, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, true).0.unwrap();
        assert_eq!((top.width, top.height), (800.0, 480.0));
        assert_eq!((top.x, top.y), (100.0, 120.0));
        // a window smaller than the console's screens still shows them whole
        let top = layout(200, 240, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, true).0.unwrap();
        assert_eq!(top.width, 200.0);
        // an odd window puts the screens on whole pixels
        let (top, bottom) = layout(1001, 961, ScreenLayout::Stacked, ScreenOrientation::North, TOP_WIDTH, true);
        assert_eq!((top.unwrap().x, top.unwrap().y), (100.0, 0.0));
        assert_eq!(bottom.unwrap().x, 180.0);
        // the small bottom screen of the big top layout keeps a whole scale
        let (top, bottom) = layout(1680, 720, ScreenLayout::LargeTop, ScreenOrientation::North, TOP_WIDTH, true);
        assert_eq!(top.unwrap().width, 1200.0);
        assert_eq!((bottom.unwrap().width, bottom.unwrap().height), (320.0, 240.0));
    }

    #[test]
    fn single_screen_modes_place_and_crop_cleanly() {
        let wide = 240.0 * 16.0 / 9.0;
        let minimap_crop = [50.0 / 320.0, 42.0 / 240.0, 252.0 / 320.0, 180.0 / 240.0];

        // CinematicFull fills 100% of 1280x720 with no bottom PiP
        let full = place_cropped(
            1280,
            720,
            ScreenLayout::SingleScreen,
            ScreenOrientation::North,
            wide,
            false,
            Stereo::default(),
            false,
            SingleScreenSpec::CinematicFull,
        );
        assert_eq!(full.len(), 1);
        assert_eq!(bounds(full[0].viewport), (0.0, 0.0, 1280.0, 720.0));

        // CornerPip places top-right cropped minimap inside 1280x720 without resizing top canvas
        let pip_spec = SingleScreenSpec::CornerPip {
            corner: PipCorner::TopRight,
            uv_crop: minimap_crop,
            height_ratio: 0.28,
            margin_ratio: 0.03,
        };
        let pip = place_cropped(
            1280,
            720,
            ScreenLayout::SingleScreen,
            ScreenOrientation::North,
            wide,
            false,
            Stereo::default(),
            false,
            pip_spec,
        );
        assert_eq!(pip.len(), 2);
        assert_eq!(bounds(pip[0].viewport), (0.0, 0.0, 1280.0, 720.0));
        assert_eq!(pip[1].uv_crop, minimap_crop);
        assert!(pip[1].viewport.x > 900.0 && pip[1].viewport.y < 40.0);

        // InteractiveDeck places both panels side by side with equal height inside 1280x720
        let deck = place_cropped(
            1280,
            720,
            ScreenLayout::SingleScreen,
            ScreenOrientation::North,
            wide,
            false,
            Stereo::default(),
            false,
            SingleScreenSpec::InteractiveDeck,
        );
        assert_eq!(deck.len(), 2);
        assert_eq!(deck[0].viewport.height, deck[1].viewport.height);
        assert_eq!(deck[0].viewport.y, deck[1].viewport.y);
        assert!(deck[1].viewport.x >= deck[0].viewport.x + deck[0].viewport.width);
    }
}
