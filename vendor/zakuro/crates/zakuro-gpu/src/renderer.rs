//! the rendering backend interface

use std::path::Path;

/// everything a draw needs, handed over w/o copying the register file
pub struct DrawCall<'a> {
    pub indexed: bool,
    pub registers: &'a [u32],
}

/// which backend a frontend asked for
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RendererKind {
    /// no 3D rasterization, the framebuffers get presented as the fill and transfer engines leave them
    #[default]
    Software,
    OpenGl,
    Vulkan,
}

impl RendererKind {
    pub fn parse(name: &str) -> Option<RendererKind> {
        match name.to_ascii_lowercase().as_str() {
            "software" | "none" | "null" => Some(RendererKind::Software),
            "opengl" | "gl" => Some(RendererKind::OpenGl),
            "vulkan" | "vk" => Some(RendererKind::Vulkan),
            _ => None,
        }
    }
}

/// Telemetry counters for AOT vertex shader prewarming, disk caching, and draw dispatch.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ShaderStats {
    pub aot_prewarmed: u64,
    pub compiled_draws: u64,
    pub interpreted_draws: u64,
    pub cache_hits: u64,
}

pub trait Renderer {
    /// name shown in logs and in the window title
    fn name(&self) -> &'static str;

    /// runs a draw w/ the current register state
    fn draw(&mut self, call: DrawCall<'_>);

    /// one word of vertex shader program upload
    fn upload_shader_code(&mut self, word: u32) {
        let _ = word;
    }

    /// one word of vertex shader operand descriptor upload
    fn upload_shader_operand_descriptor(&mut self, word: u32) {
        let _ = word;
    }

    /// called once per emulated frame after both screens got transferred, so a deferred backend can flush
    fn end_frame(&mut self) {}

    /// configures the directory used for persistent SPIR-V and pipeline caches
    fn set_shader_cache_dir(&mut self, dir: &Path) {
        let _ = dir;
    }

    /// prewarms all shaders inside a `MARV+KCAP` or raw `DVLB` shader binary pack ahead of frame 0
    fn prewarm_dvlb_pack(&mut self, bytes: &[u8]) -> usize {
        let _ = bytes;
        0
    }

    /// returns shader compilation and draw telemetry counters
    fn shader_stats(&self) -> ShaderStats {
        ShaderStats::default()
    }
}

/// the do nothing backend (it's very good at it)
#[derive(Default)]
pub struct SoftwareRenderer {
    pub draws: u64,
}

impl Renderer for SoftwareRenderer {
    fn name(&self) -> &'static str {
        "software"
    }

    fn draw(&mut self, _call: DrawCall<'_>) {
        self.draws += 1;
    }
}
