//! Procedural textures, type, and 2D canvas helpers.
//!
//! The game ships no bitmap art. Every surface, dial, sign and poster texture is
//! painted at startup into RGBA buffers and uploaded as a Bevy image asset.

use bevy::asset::RenderAssetUsages;
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor,
};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use fontdue::Font;

pub type Rgba = [u8; 4];

pub const CREAM: Rgba = [226, 214, 188, 255];
pub const CREAM_DIM: Rgba = [164, 154, 132, 255];
pub const INK: Rgba = [27, 28, 25, 255];
pub const ORANGE: Rgba = [222, 128, 54, 255];
pub const RED: Rgba = [214, 70, 52, 255];
pub const TEAL: Rgba = [82, 166, 156, 255];
pub const VIOLET: Rgba = [154, 128, 194, 255];
pub const AMBER: Rgba = [236, 174, 66, 255];
pub const GREEN_LED: Rgba = [140, 197, 94, 255];

#[derive(Clone, Copy, Debug)]
pub enum FontKind {
    Mono,
    MonoBold,
    CondMed,
    CondSemi,
    CondBold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// The typefaces used when baking world textures with `fontdue`.
pub struct Fonts {
    pub mono: Font,
    pub mono_bold: Font,
    pub cond_med: Font,
    pub cond_semi: Font,
    pub cond_bold: Font,
}

impl Fonts {
    pub fn embedded() -> Self {
        let load = |bytes: &[u8]| {
            Font::from_bytes(bytes, fontdue::FontSettings::default()).expect("embedded font")
        };
        Self {
            mono: load(include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf")),
            mono_bold: load(include_bytes!("../assets/fonts/IBMPlexMono-Bold.ttf")),
            cond_med: load(include_bytes!("../assets/fonts/BarlowCondensed-Medium.ttf")),
            cond_semi: load(include_bytes!("../assets/fonts/BarlowCondensed-SemiBold.ttf")),
            cond_bold: load(include_bytes!("../assets/fonts/BarlowCondensed-Bold.ttf")),
        }
    }

    fn pick(&self, kind: FontKind) -> &Font {
        match kind {
            FontKind::Mono => &self.mono,
            FontKind::MonoBold => &self.mono_bold,
            FontKind::CondMed => &self.cond_med,
            FontKind::CondSemi => &self.cond_semi,
            FontKind::CondBold => &self.cond_bold,
        }
    }
}

/// A tiny software RGBA canvas. Origin is top-left.
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Canvas {
    pub fn new(w: usize, h: usize, color: Rgba) -> Self {
        let mut px = Vec::with_capacity(w * h * 4);
        for _ in 0..w * h {
            px.extend_from_slice(&color);
        }
        Self { w, h, px }
    }

    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, color: Rgba, coverage: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let a = (color[3] as f32 / 255.0) * coverage.clamp(0.0, 1.0);
        if a <= 0.001 {
            return;
        }
        let i = ((y as usize) * self.w + x as usize) * 4;
        let da = self.px[i + 3] as f32 / 255.0;
        let out_a = a + da * (1.0 - a);
        for c in 0..3 {
            let src = color[c] as f32 / 255.0;
            let dst = self.px[i + c] as f32 / 255.0;
            let out = if out_a > 1e-5 {
                (src * a + dst * da * (1.0 - a)) / out_a
            } else {
                0.0
            };
            self.px[i + c] = (out * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        self.px[i + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: i32, h: i32, color: Rgba) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.blend(xx, yy, color, 1.0);
            }
        }
    }

    pub fn frame_rect(&mut self, x: i32, y: i32, w: i32, h: i32, t: i32, color: Rgba) {
        self.fill_rect(x, y, w, t, color);
        self.fill_rect(x, y + h - t, w, t, color);
        self.fill_rect(x, y, t, h, color);
        self.fill_rect(x + w - t, y, t, h, color);
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, color: Rgba) {
        let x0 = (cx - r - 1.0).floor() as i32;
        let x1 = (cx + r + 1.0).ceil() as i32;
        let y0 = (cy - r - 1.0).floor() as i32;
        let y1 = (cy + r + 1.0).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let cov = (r - d + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, color, cov);
                }
            }
        }
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, color: Rgba) {
        let outer = r + thickness * 0.5;
        let inner = (r - thickness * 0.5).max(0.0);
        let x0 = (cx - outer - 1.0).floor() as i32;
        let x1 = (cx + outer + 1.0).ceil() as i32;
        let y0 = (cy - outer - 1.0).floor() as i32;
        let y1 = (cy + outer + 1.0).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let outer_cov = (outer - d + 0.5).clamp(0.0, 1.0);
                let inner_cov = (d - inner + 0.5).clamp(0.0, 1.0);
                let cov = outer_cov * inner_cov;
                if cov > 0.0 {
                    self.blend(x, y, color, cov);
                }
            }
        }
    }

    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, thickness: f32, a0: f32, a1: f32, color: Rgba) {
        // Angles in radians, 0 = up, clockwise positive.
        let outer = r + thickness * 0.5;
        let inner = (r - thickness * 0.5).max(0.0);
        let x0 = (cx - outer - 1.0).floor() as i32;
        let x1 = (cx + outer + 1.0).ceil() as i32;
        let y0 = (cy - outer - 1.0).floor() as i32;
        let y1 = (cy + outer + 1.0).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let d = (dx * dx + dy * dy).sqrt();
                let th = dx.atan2(-dy);
                if th < a0 || th > a1 {
                    continue;
                }
                let cov = ((outer - d + 0.5).clamp(0.0, 1.0)) * ((d - inner + 0.5).clamp(0.0, 1.0));
                if cov > 0.0 {
                    self.blend(x, y, color, cov);
                }
            }
        }
    }

    /// Draw a soft round dot (for LED bloom / highlights).
    pub fn glow(&mut self, cx: f32, cy: f32, r: f32, color: Rgba) {
        let x0 = (cx - r).floor() as i32;
        let x1 = (cx + r).ceil() as i32;
        let y0 = (cy - r).floor() as i32;
        let y1 = (cy + r).ceil() as i32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let t = (1.0 - d / r).clamp(0.0, 1.0);
                self.blend(x, y, color, t * t);
            }
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, color: Rgba) {
        let minx = x0.min(x1) - width - 1.0;
        let maxx = x0.max(x1) + width + 1.0;
        let miny = y0.min(y1) - width - 1.0;
        let maxy = y0.max(y1) + width + 1.0;
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len2 = (vx * vx + vy * vy).max(1e-6);
        for y in miny.floor() as i32..=maxy.ceil() as i32 {
            for x in minx.floor() as i32..=maxx.ceil() as i32 {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let t = (((px - x0) * vx + (py - y0) * vy) / len2).clamp(0.0, 1.0);
                let qx = x0 + vx * t;
                let qy = y0 + vy * t;
                let d = ((px - qx).powi(2) + (py - qy).powi(2)).sqrt();
                let cov = (width * 0.5 - d + 0.5).clamp(0.0, 1.0);
                if cov > 0.0 {
                    self.blend(x, y, color, cov);
                }
            }
        }
    }

    pub fn measure(&self, fonts: &Fonts, text: &str, px: f32, kind: FontKind, tracking: f32) -> f32 {
        let font = fonts.pick(kind);
        let mut w = 0.0;
        for ch in text.chars() {
            let (m, _) = font.rasterize(ch, px);
            w += m.advance_width + tracking;
        }
        (w - tracking).max(0.0)
    }

    /// Draw text. `baseline` is the baseline position in pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn text(
        &mut self,
        fonts: &Fonts,
        text: &str,
        x: f32,
        baseline: f32,
        px: f32,
        kind: FontKind,
        color: Rgba,
        align: Align,
        tracking: f32,
    ) -> f32 {
        let font = fonts.pick(kind);
        let lines: Vec<&str> = text.split('\n').collect();
        let mut max_w: f32 = 0.0;
        let line_h = px * 1.20;
        for (li, line) in lines.iter().enumerate() {
            let width = self.measure(fonts, line, px, kind, tracking);
            max_w = max_w.max(width);
            let mut pen = match align {
                Align::Left => x,
                Align::Center => x - width * 0.5,
                Align::Right => x - width,
            };
            let base = baseline + li as f32 * line_h;
            for ch in line.chars() {
                let (m, bitmap) = font.rasterize(ch, px);
                if !bitmap.is_empty() {
                    let gx = pen + m.xmin as f32;
                    let gy = base - (m.ymin + m.height as i32) as f32;
                    for row in 0..m.height {
                        for col in 0..m.width {
                            let a = bitmap[row * m.width + col];
                            if a > 0 {
                                let cov = (a as f32 / 255.0).clamp(0.0, 1.0);
                                self.blend(
                                    gx.round() as i32 + col as i32,
                                    gy.round() as i32 + row as i32,
                                    color,
                                    cov,
                                );
                            }
                        }
                    }
                }
                pen += m.advance_width + tracking;
            }
        }
        max_w
    }

    /// Apply per-pixel grunge and edge vignette to make a plate look old.
    pub fn age_plate(&mut self, seed: u32, wear: f32, edge_dark: f32) {
        for y in 0..self.h {
            for x in 0..self.w {
                let i = (y * self.w + x) * 4;
                let u = x as f32 / self.w as f32;
                let v = y as f32 / self.h as f32;
                let n = fbm(u * 6.0, v * 6.0, 4, 6.0, seed);
                let n2 = fbm(u * 22.0 + 9.0, v * 22.0, 2, 22.0, seed.wrapping_add(91));
                let speck = hash2(x as i32, y as i32, seed.wrapping_add(7));
                let ex = (u.min(1.0 - u) * 2.0).min(1.0);
                let ey = (v.min(1.0 - v) * 2.0).min(1.0);
                let edge = ((1.0 - ex) * (1.0 - ey)).clamp(0.0, 1.0);
                let grime = 0.84 + 0.16 * n + 0.07 * (n2 - 0.5);
                let mut mul = grime * (1.0 - edge * edge_dark * 0.45);
                // Chipped paint patches on worn enamel.
                if wear > 0.0 {
                    let chip = smoothstep(0.67 - wear * 0.10, 0.72 - wear * 0.10, n2 * 0.7 + n * 0.3);
                    if chip > 0.0 {
                        let rust = if hash2(x as i32 / 3, y as i32 / 3, seed.wrapping_add(3)) > 0.55 {
                            [104.0, 62.0, 34.0]
                        } else {
                            [66.0, 63.0, 56.0]
                        };
                        for c in 0..3 {
                            let base = self.px[i + c] as f32;
                            let m = mix(base, rust[c], chip * wear * 0.85);
                            self.px[i + c] = (m * mul).clamp(0.0, 255.0) as u8;
                        }
                    } else {
                        for c in 0..3 {
                            let base = self.px[i + c] as f32;
                            self.px[i + c] = (base * mul).clamp(0.0, 255.0) as u8;
                        }
                    }
                } else {
                    let mul2 = mul * (1.0 - (speck - 0.5).max(0.0) * 0.04);
                    for c in 0..3 {
                        self.px[i + c] = (self.px[i + c] as f32 * mul2).clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
}

#[inline]
pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
pub fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd8163841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

#[inline]
fn wrap_i(v: i32, period: i32) -> i32 {
    ((v % period) + period) % period
}

/// Tileable value noise. `x`,`y` are in lattice units; `period` wraps.
pub fn value_noise(x: f32, y: f32, period: i32, seed: u32) -> f32 {
    let xi = x.floor() as i32;
    let yi = y.floor() as i32;
    let fx = x - xi as f32;
    let fy = y - yi as f32;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(wrap_i(xi, period), wrap_i(yi, period), seed);
    let b = hash2(wrap_i(xi + 1, period), wrap_i(yi, period), seed);
    let c = hash2(wrap_i(xi, period), wrap_i(yi + 1, period), seed);
    let d = hash2(wrap_i(xi + 1, period), wrap_i(yi + 1, period), seed);
    mix(mix(a, b, ux), mix(c, d, ux), uy)
}

/// Tileable fractal noise. `u`,`v` in 0..1; `freq` lattice cells per tile.
pub fn fbm(u: f32, v: f32, octaves: u32, freq: f32, seed: u32) -> f32 {
    let mut amp = 0.5;
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut f = freq;
    for o in 0..octaves {
        let period = f.round().max(1.0) as i32;
        sum += amp * value_noise(u * f, v * f, period, seed.wrapping_add(o * 131));
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

/// Non-periodic fractal noise used for scuffs and paint chips.
pub fn fbm_free(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let mut amp = 0.5;
    let mut sum = 0.0;
    let mut norm = 0.0;
    let mut f = 1.0;
    for o in 0..octaves {
        let period = 4096;
        sum += amp * value_noise(x * f + 31.0, y * f + 17.0, period, seed.wrapping_add(o * 977));
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

/// Convert a height map into a tangent-space normal map image (linear data).
pub fn normal_from_height(height: &[f32], w: usize, h: usize, strength: f32) -> Image {
    let mut c = Canvas::new(w, h, [128, 128, 255, 255]);
    let at = |x: i32, y: i32| -> f32 {
        let xx = wrap_i(x, w as i32) as usize;
        let yy = wrap_i(y, h as i32) as usize;
        height[yy * w + xx]
    };
    for y in 0..h {
        for x in 0..w {
            let dx = at(x as i32 + 1, y as i32) - at(x as i32 - 1, y as i32);
            let dy = at(x as i32, y as i32 + 1) - at(x as i32, y as i32 - 1);
            let nx = -dx * strength;
            let ny = dy * strength;
            let nz = 1.0;
            let len = (nx * nx + ny * ny + nz * nz).sqrt();
            let i = (y * w + x) * 4;
            c.px[i] = (((nx / len) * 0.5 + 0.5) * 255.0) as u8;
            c.px[i + 1] = (((ny / len) * 0.5 + 0.5) * 255.0) as u8;
            c.px[i + 2] = (((nz / len) * 0.5 + 0.5) * 255.0) as u8;
            c.px[i + 3] = 255;
        }
    }
    image_linear(&c, true, true)
}

pub fn image_srgb(canvas: &Canvas, repeat: bool) -> Image {
    make_image(canvas, repeat, true)
}

pub fn image_linear(canvas: &Canvas, repeat: bool, clamp: bool) -> Image {
    let _ = clamp;
    make_image(canvas, repeat, false)
}

fn make_image(canvas: &Canvas, repeat: bool, srgb: bool) -> Image {
    let format = if srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    };
    let mut image = Image::new(
        Extent3d {
            width: canvas.w as u32,
            height: canvas.h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        canvas.px.clone(),
        format,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: if repeat {
            ImageAddressMode::Repeat
        } else {
            ImageAddressMode::ClampToEdge
        },
        address_mode_v: if repeat {
            ImageAddressMode::Repeat
        } else {
            ImageAddressMode::ClampToEdge
        },
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

// ===========================================================================
// Surface textures
// ===========================================================================

pub struct SurfaceTex {
    pub albedo: Image,
    pub normal: Option<Image>,
}

/// Aged, yellowed plaster with water staining and peeling patches.
pub fn tex_wall(seed: u32) -> SurfaceTex {
    let w = 512;
    let h = 512;
    let mut c = Canvas::new(w, h, [0, 0, 0, 255]);
    let mut height = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let big = fbm(u, v, 4, 4.0, seed);
            let fine = fbm(u, v, 3, 24.0, seed.wrapping_add(11));
            let drip = fbm(u * 3.0, v, 3, 12.0, seed.wrapping_add(29));
            let base = if big > 0.56 {
                [150.0, 139.0, 113.0]
            } else {
                [128.0, 118.0, 95.0]
            };
            let mut col = [0.0f32; 3];
            for k in 0..3 {
                col[k] = base[k] * (0.82 + fine * 0.32);
            }
            // Brown water streaks from above.
            let streak = smoothstep(0.60, 0.76, drip) * smoothstep(0.15, 0.75, v);
            col[0] = mix(col[0], col[0] * 0.66 + 12.0, streak * 0.55);
            col[1] = mix(col[1], col[1] * 0.60 + 6.0, streak * 0.55);
            col[2] = mix(col[2], col[2] * 0.50, streak * 0.6);
            // Peeling paint showing concrete beneath.
            let peel_n = fbm(u, v, 4, 7.0, seed.wrapping_add(77));
            let peel = smoothstep(0.615, 0.645, peel_n * 0.72 + big * 0.28);
            if peel > 0.0 {
                let concrete = [102.0 + fine * 26.0, 97.0 + fine * 24.0, 86.0 + fine * 20.0];
                for k in 0..3 {
                    col[k] = mix(col[k], concrete[k], peel * 0.9);
                }
                // dark lip around peeled plaster
                let lip = smoothstep(0.60, 0.625, peel_n * 0.72 + big * 0.28) * (1.0 - peel);
                for k in 0..3 {
                    col[k] *= 1.0 - lip * 0.35;
                }
            }
            // Hairline cracks.
            let crack_n = (fbm(u, v, 4, 9.0, seed.wrapping_add(201)) - 0.5).abs();
            if crack_n < 0.008 && big > 0.35 {
                let k = (1.0 - crack_n / 0.008) * 0.55;
                for ch in 0..3 {
                    col[ch] *= 1.0 - k;
                }
            }
            let grime = 0.9 + 0.1 * hash2(x as i32, y as i32, seed);
            let i = (y * w + x) * 4;
            for k in 0..3 {
                c.px[i + k] = (col[k] * grime).clamp(0.0, 255.0) as u8;
            }
            let plaster_h = (big * 0.6 + fine * 0.4) * (1.0 - peel) + peel * 0.2;
            height[y * w + x] = plaster_h + peel * 0.25;
        }
    }
    SurfaceTex {
        albedo: image_srgb(&c, true),
        normal: Some(normal_from_height(&height, w, h, 3.0)),
    }
}

/// Institutional green oil paint over plaster, chipped and scuffed.
pub fn tex_dado(seed: u32) -> SurfaceTex {
    let w = 512;
    let h = 512;
    let mut c = Canvas::new(w, h, [0, 0, 0, 255]);
    let mut height = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let big = fbm(u, v, 4, 4.0, seed);
            let fine = fbm(u, v, 3, 26.0, seed.wrapping_add(5));
            let base = [67.0, 80.0, 68.0];
            let mut col = [0.0f32; 3];
            for k in 0..3 {
                col[k] = base[k] * (0.78 + big * 0.36 + fine * 0.1);
            }
            // grime band near the floor (bottom of texture) and scuffs
            let floor_dirt = smoothstep(0.72, 1.0, v) * (0.55 + fine * 0.4);
            for k in 0..3 {
                col[k] = mix(col[k], 28.0, floor_dirt * 0.55);
            }
            let chip_n = fbm(u, v, 4, 9.0, seed.wrapping_add(71));
            let chip_mask = smoothstep(0.68, 0.705, chip_n * 0.8 + big * 0.2);
            if chip_mask > 0.0 {
                let under = [128.0 + fine * 30.0, 122.0 + fine * 26.0, 108.0 + fine * 20.0];
                for k in 0..3 {
                    col[k] = mix(col[k], under[k], chip_mask * 0.92);
                }
            }
            // Panel seams every quarter tile.
            let seam_x = ((u * 4.0) - (u * 4.0).round()).abs();
            if seam_x < 0.012 {
                let k = 1.0 - seam_x / 0.012;
                for ch in 0..3 {
                    col[ch] *= 1.0 - k * 0.45;
                }
            }
            let i = (y * w + x) * 4;
            let grime = 0.92 + 0.08 * hash2(x as i32, y as i32, seed);
            for k in 0..3 {
                c.px[i + k] = (col[k] * grime).clamp(0.0, 255.0) as u8;
            }
            height[y * w + x] = (big * 0.4 + fine * 0.2) * (1.0 - chip_mask) + 0.15;
        }
    }
    SurfaceTex {
        albedo: image_srgb(&c, true),
        normal: Some(normal_from_height(&height, w, h, 2.2)),
    }
}

/// Worn olive-brown linoleum tiles with grout, scuffs and stains.
pub fn tex_floor(seed: u32) -> SurfaceTex {
    let w = 512;
    let h = 512;
    let mut c = Canvas::new(w, h, [0, 0, 0, 255]);
    let mut height = vec![0.0f32; w * h];
    let tiles = 4.0;
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let tx = (u * tiles).floor() as i32;
            let ty = (v * tiles).floor() as i32;
            let fx = u * tiles - tx as f32;
            let fy = v * tiles - ty as f32;
            let checker = (tx + ty) % 2 == 0;
            let big = fbm(u, v, 4, 5.0, seed);
            let fine = fbm(u, v, 3, 30.0, seed.wrapping_add(17));
            let base = if checker {
                [88.0, 79.0, 59.0]
            } else {
                [73.0, 71.0, 57.0]
            };
            let mut col = [0.0f32; 3];
            for k in 0..3 {
                col[k] = base[k] * (0.78 + big * 0.34 + fine * 0.14);
            }
            // Mottled vinyl marbling.
            let marble = fbm(u * 2.0, v * 2.0, 3, 18.0, seed.wrapping_add(3));
            for k in 0..3 {
                col[k] += (marble - 0.5) * 18.0;
            }
            // Dark worn stains.
            let stain = smoothstep(0.60, 0.74, fbm(u + 0.31, v + 0.12, 4, 6.0, seed.wrapping_add(121)));
            for k in 0..3 {
                col[k] = mix(col[k], col[k] * 0.52, stain * 0.6);
            }
            // Grout / seams between tiles.
            let edge = fx.min(1.0 - fx).min(fy).min(1.0 - fy);
            let grout = 1.0 - smoothstep(0.012, 0.035, edge);
            for k in 0..3 {
                col[k] = mix(col[k], 26.0, grout * 0.85);
            }
            // Scratches: sparse thin lines.
            let scratch = hash2(x as i32 / 7, (y + x * 2) as i32 / 3, seed.wrapping_add(55));
            if scratch > 0.9972 && edge > 0.05 {
                for k in 0..3 {
                    col[k] = mix(col[k], 142.0, 0.35);
                }
            }
            let i = (y * w + x) * 4;
            let grain = 0.93 + 0.07 * hash2(x as i32, y as i32, seed);
            for k in 0..3 {
                c.px[i + k] = (col[k] * grain).clamp(0.0, 255.0) as u8;
            }
            height[y * w + x] = 0.7 * (1.0 - grout) + (big - 0.5) * 0.08 + (marble - 0.5) * 0.04;
        }
    }
    SurfaceTex {
        albedo: image_srgb(&c, true),
        normal: Some(normal_from_height(&height, w, h, 2.4)),
    }
}

/// Stained acoustic ceiling tiles.
pub fn tex_ceiling(seed: u32) -> SurfaceTex {
    let w = 512;
    let h = 512;
    let mut c = Canvas::new(w, h, [0, 0, 0, 255]);
    let tiles = 2.0;
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let fx = u * tiles - (u * tiles).floor();
            let fy = v * tiles - (v * tiles).floor();
            let big = fbm(u, v, 4, 4.0, seed);
            let fine = hash2(x as i32, y as i32, seed);
            let pore = fbm(u, v, 2, 48.0, seed.wrapping_add(9));
            let mut base = 0.72 + big * 0.3 + (fine - 0.5) * 0.06 + (pore - 0.5) * 0.16;
            // brown water rings
            let ring_n = fbm(u + 0.2, v + 0.4, 3, 5.0, seed.wrapping_add(51));
            let ring_band = 1.0 - ((ring_n - 0.55).abs() / 0.035).min(1.0);
            let ring2 = 1.0 - ((ring_n - 0.50).abs() / 0.02).min(1.0);
            let mut col = [126.0 * base, 121.0 * base, 108.0 * base];
            let tint = (ring_band * 0.65).max(ring2 * 0.4);
            col[0] = mix(col[0], 96.0, tint);
            col[1] = mix(col[1], 82.0, tint);
            col[2] = mix(col[2], 58.0, tint);
            let edge = fx.min(1.0 - fx).min(fy).min(1.0 - fy);
            let seam = 1.0 - smoothstep(0.008, 0.03, edge);
            for k in 0..3 {
                col[k] = mix(col[k], 30.0, seam * 0.9);
            }
            let i = (y * w + x) * 4;
            for k in 0..3 {
                c.px[i + k] = col[k].clamp(0.0, 255.0) as u8;
            }
            base = 0.0;
            let _ = base;
        }
    }
    SurfaceTex {
        albedo: image_srgb(&c, true),
        normal: None,
    }
}

/// Rusty / chipped structural concrete.
pub fn tex_concrete(seed: u32) -> SurfaceTex {
    let w = 512;
    let h = 512;
    let mut c = Canvas::new(w, h, [0, 0, 0, 255]);
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let big = fbm(u, v, 4, 5.0, seed);
            let fine = fbm(u, v, 3, 36.0, seed.wrapping_add(13));
            let speck = hash2(x as i32, y as i32, seed.wrapping_add(3));
            let mut g = 112.0 * (0.72 + big * 0.42 + fine * 0.18) + (speck - 0.5) * 18.0;
            let rust = smoothstep(0.58, 0.75, fbm(u * 2.0, v * 2.0, 3, 6.0, seed.wrapping_add(99)));
            let col = [
                mix(g, g * 0.8 + 32.0, rust * 0.5),
                mix(g * 0.97, g * 0.6 + 10.0, rust * 0.5),
                mix(g * 0.91, g * 0.45, rust * 0.5),
            ];
            let i = (y * w + x) * 4;
            for k in 0..3 {
                c.px[i + k] = col[k].clamp(0.0, 255.0) as u8;
            }
        }
    }
    SurfaceTex {
        albedo: image_srgb(&c, true),
        normal: None,
    }
}

/// Baked enamel paint over steel, chipped at the edges. `variant` selects tone.
pub fn tex_enamel(seed: u32, base: [f32; 3], wear: f32, repeat: bool, w: usize, h: usize) -> SurfaceTex {
    let mut c = Canvas::new(w, h, [0, 0, 0, 255]);
    let mut height = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let big = fbm(u, v, 4, 5.0, seed);
            let fine = fbm(u, v, 3, 24.0, seed.wrapping_add(5));
            let brush = fbm(u * 4.0, v * 2.0, 2, 16.0, seed.wrapping_add(31));
            let mut col = [0.0f32; 3];
            for k in 0..3 {
                col[k] = base[k] * (0.80 + big * 0.26 + fine * 0.10 + (brush - 0.5) * 0.09);
            }
            // Chipped enamel with rust bloom.
            let chip_n = fbm(u + 0.13, v + 0.47, 4, 11.0, seed.wrapping_add(211));
            let chip = smoothstep(0.69 - wear * 0.12, 0.725 - wear * 0.12, chip_n * 0.75 + big * 0.25);
            let halo = smoothstep(0.66 - wear * 0.12, 0.69 - wear * 0.12, chip_n * 0.75 + big * 0.25) * (1.0 - chip);
            if halo > 0.0 {
                col[0] = mix(col[0], 92.0, halo * wear * 0.45);
                col[1] = mix(col[1], 56.0, halo * wear * 0.45);
                col[2] = mix(col[2], 34.0, halo * wear * 0.45);
            }
            if chip > 0.0 {
                let steel = [71.0 + fine * 20.0, 68.0 + fine * 16.0, 62.0 + fine * 12.0];
                for k in 0..3 {
                    col[k] = mix(col[k], steel[k], chip * wear);
                }
            }
            // Edge wear dirt, scaled small on tiles.
            let scuff_n = fbm(u + 0.7, v + 0.2, 2, 17.0, seed.wrapping_add(401));
            let scuff = smoothstep(0.72, 0.80, scuff_n);
            for k in 0..3 {
                col[k] *= 1.0 - scuff * 0.16;
            }
            let i = (y * w + x) * 4;
            let grain = 0.94 + 0.06 * hash2(x as i32, y as i32, seed);
            for k in 0..3 {
                c.px[i + k] = (col[k] * grain).clamp(0.0, 255.0) as u8;
            }
            height[y * w + x] = 0.6 * (1.0 - chip) + (big - 0.5) * 0.06 - (brush - 0.5) * 0.04;
        }
    }
    SurfaceTex {
        albedo: image_srgb(&c, repeat),
        normal: Some(normal_from_height(&height, w, h, 2.0)),
    }
}

/// Worn dark laminate worktop with wood grain, cup rings and scratches.
pub fn tex_wood(seed: u32) -> SurfaceTex {
    let w = 512;
    let h = 512;
    let mut c = Canvas::new(w, h, [0, 0, 0, 255]);
    let mut height = vec![0.0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            // Long grain stretched along U.
            let g1 = fbm(u, v * 6.0, 4, 4.0, seed);
            let g2 = fbm(u + 0.3, v * 12.0, 2, 14.0, seed.wrapping_add(7));
            let grain = smoothstep(0.35, 0.68, g1 * 0.7 + g2 * 0.3);
            let base = [107.0, 77.0, 48.0];
            let mut col = [
                base[0] * (0.62 + grain * 0.55),
                base[1] * (0.60 + grain * 0.52),
                base[2] * (0.56 + grain * 0.46),
            ];
            // cup ring
            let d = ((u - 0.71).powi(2) + (v - 0.34).powi(2)).sqrt();
            let ring = 1.0 - ((d - 0.085).abs() / 0.006).min(1.0);
            let ring_in = 1.0 - smoothstep(0.0, 0.085, d);
            for k in 0..3 {
                col[k] = mix(col[k], col[k] * 0.72, ring * 0.7 + ring_in * 0.12);
            }
            // water stain
            let stain = smoothstep(0.56, 0.7, fbm(u + 0.4, v + 0.2, 3, 5.0, seed.wrapping_add(43)));
            for k in 0..3 {
                col[k] *= 1.0 - stain * 0.28;
            }
            // scratches
            let sc = hash2((x + y / 2) as i32 / 5, y as i32 / 2, seed.wrapping_add(19));
            if sc > 0.995 {
                for k in 0..3 {
                    col[k] = mix(col[k], 160.0, 0.26);
                }
            }
            let i = (y * w + x) * 4;
            for k in 0..3 {
                c.px[i + k] = col[k].clamp(0.0, 255.0) as u8;
            }
            height[y * w + x] = grain * 0.5 + g2 * 0.2;
        }
    }
    SurfaceTex {
        albedo: image_srgb(&c, true),
        normal: Some(normal_from_height(&height, w, h, 1.8)),
    }
}

/// Yellowed paper sheet with subtle stains and fibre noise.
pub fn tex_paper(seed: u32, w: usize, h: usize) -> Image {
    let mut c = Canvas::new(w, h, [0, 0, 0, 255]);
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let n = fbm(u, v, 3, 5.0, seed);
            let fiber = hash2(x as i32, y as i32, seed.wrapping_add(1));
            let mut col = [219.0 + n * 18.0, 207.0 + n * 16.0, 174.0 + n * 16.0];
            let edge = (u.min(1.0 - u) * 8.0).min(v.min(1.0 - v) * 8.0).clamp(0.0, 1.0);
            let yellow = (1.0 - edge) * 0.28 + smoothstep(0.55, 0.75, fbm(u + 0.2, v, 3, 4.0, seed.wrapping_add(31))) * 0.16;
            col[0] = mix(col[0], 158.0, yellow);
            col[1] = mix(col[1], 132.0, yellow);
            col[2] = mix(col[2], 86.0, yellow);
            let i = (y * w + x) * 4;
            for k in 0..3 {
                c.px[i + k] = (col[k] + (fiber - 0.5) * 8.0).clamp(0.0, 255.0) as u8;
            }
        }
    }
    image_srgb(&c, false)
}

// ===========================================================================
// Gauge dials
// ===========================================================================

#[derive(Clone, Copy, Debug)]
pub struct DialSpec {
    pub label: &'static str,
    pub unit: &'static str,
    pub min: f32,
    pub max: f32,
    pub minor_div: u32,
    pub major_div: u32,
    pub danger: Option<(f32, f32)>,
    pub size: u32,
}

pub fn make_dial(fonts: &Fonts, spec: &DialSpec, seed: u32) -> Image {
    let s = spec.size;
    let mut c = Canvas::new(s as usize, s as usize, [0, 0, 0, 255]);
    let cx = s as f32 * 0.5;
    let cy = s as f32 * 0.5;
    let r = s as f32 * 0.5;

    // Aged ivory dial face with warm center and dirty rim.
    for y in 0..s {
        for x in 0..s {
            let u = x as f32 / s as f32;
            let v = y as f32 / s as f32;
            let dx = u - 0.5;
            let dy = v - 0.5;
            let d = (dx * dx + dy * dy).sqrt() * 2.0;
            let grain = fbm(u, v, 3, 22.0, seed);
            let blotch = fbm(u + 0.3, v + 0.1, 3, 4.0, seed.wrapping_add(17));
            let mut col = [223.0 + grain * 14.0, 212.0 + grain * 12.0, 180.0 + grain * 10.0];
            let dirt = smoothstep(0.68, 1.0, d) * 0.55 + smoothstep(0.58, 0.74, blotch) * 0.22;
            col[0] = mix(col[0], 108.0, dirt);
            col[1] = mix(col[1], 92.0, dirt);
            col[2] = mix(col[2], 62.0, dirt);
            let i = (y as usize * s as usize + x as usize) * 4;
            for k in 0..3 {
                c.px[i + k] = col[k].clamp(0.0, 255.0) as u8;
            }
        }
    }
    c.ring(cx, cy, r * 0.90, r * 0.06, [48, 45, 38, 255]);
    c.ring(cx, cy, r * 0.84, r * 0.02, [120, 105, 78, 255]);

    let arc_r = r * 0.66;
    let start = -120.0f32.to_radians();
    let end = 120.0f32.to_radians();
    // Danger band
    if let Some((d0, d1)) = spec.danger {
        let a0 = start + ((d0 - spec.min) / (spec.max - spec.min)).clamp(0.0, 1.0) * (end - start);
        let a1 = start + ((d1 - spec.min) / (spec.max - spec.min)).clamp(0.0, 1.0) * (end - start);
        c.arc(cx, cy, arc_r + r * 0.075, r * 0.075, a0, a1, [176, 46, 34, 255]);
    }
    c.arc(cx, cy, arc_r, r * 0.018, start, end, [30, 29, 26, 255]);

    let total_ticks = spec.minor_div;
    for i in 0..=total_ticks {
        let t = i as f32 / total_ticks as f32;
        let ang = start + t * (end - start);
        let major = i % (spec.minor_div / spec.major_div.max(1)).max(1) == 0;
        let len = if major { r * 0.13 } else { r * 0.065 };
        let dir_x = ang.sin();
        let dir_y = -ang.cos();
        let p0 = (cx + dir_x * (arc_r - len), cy + dir_y * (arc_r - len));
        let p1 = (cx + dir_x * arc_r, cy + dir_y * arc_r);
        c.line(p0.0, p0.1, p1.0, p1.1, if major { r * 0.022 } else { r * 0.011 }, [30, 29, 26, 255]);
        if major {
            let val = spec.min + t * (spec.max - spec.min);
            let label = if (spec.max - spec.min) >= 10.0 {
                format!("{:.0}", val)
            } else {
                format!("{:.1}", val)
            };
            let nr = arc_r - len - r * 0.16;
            let tx = cx + dir_x * nr;
            let ty = cy + dir_y * nr + r * 0.04;
            c.text(fonts, &label, tx, ty, r * 0.135, FontKind::MonoBold, [32, 31, 28, 255], Align::Center, 0.0);
        }
    }
    // Label plate near bottom of dial.
    let lw = r * 0.92;
    let ly = cy + r * 0.42;
    c.fill_rect((cx - lw) as i32, (ly - r * 0.105) as i32, (lw * 2.0) as i32, (r * 0.27) as i32, [35, 36, 32, 235]);
    c.text(fonts, spec.label, cx, ly + r * 0.075, r * 0.15, FontKind::MonoBold, [228, 216, 190, 255], Align::Center, r * 0.012);
    c.text(fonts, spec.unit, cx, ly + r * 0.42, r * 0.13, FontKind::Mono, [56, 52, 44, 255], Align::Center, r * 0.01);

    // Fine scratches.
    for k in 0..8 {
        let a = hash2(k, 5, seed) * 6.28;
        let rr = r * (0.2 + hash2(k, 9, seed) * 0.55);
        let x0 = cx + a.cos() * rr;
        let y0 = cy + a.sin() * rr;
        c.line(x0, y0, x0 + 10.0 * a.cos(), y0 + 10.0 * a.sin(), 1.0, [255, 250, 230, 26]);
    }
    image_srgb(&c, false)
}

pub fn make_synchro_dial(fonts: &Fonts, size: u32, seed: u32) -> Image {
    let s = size;
    let mut c = Canvas::new(s as usize, s as usize, [0, 0, 0, 255]);
    let cx = s as f32 * 0.5;
    let cy = s as f32 * 0.5;
    let r = s as f32 * 0.5;
    for y in 0..s {
        for x in 0..s {
            let u = x as f32 / s as f32;
            let v = y as f32 / s as f32;
            let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt() * 2.0;
            let n = fbm(u, v, 3, 20.0, seed);
            let mut col = [28.0 + n * 10.0, 31.0 + n * 10.0, 29.0 + n * 9.0];
            let dirt = smoothstep(0.75, 1.0, d);
            col[0] += dirt * 18.0;
            col[1] += dirt * 16.0;
            col[2] += dirt * 12.0;
            let i = (y as usize * s as usize + x as usize) * 4;
            for k in 0..3 {
                c.px[i + k] = col[k].clamp(0.0, 255.0) as u8;
            }
        }
    }
    c.ring(cx, cy, r * 0.90, r * 0.05, [116, 104, 78, 255]);
    // Green sync arc around top and red arcs near bottom.
    c.arc(cx, cy, r * 0.70, r * 0.085, -0.22, 0.22, [112, 190, 96, 255]);
    c.arc(cx, cy, r * 0.70, r * 0.085, 2.70, 3.58, [196, 65, 48, 255]);
    c.arc(cx, cy, r * 0.74, r * 0.018, 0.0, std::f32::consts::TAU, [118, 108, 86, 255]);
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU;
        let (sx, sy) = (a.sin(), -a.cos());
        c.line(cx + sx * r * 0.62, cy + sy * r * 0.62, cx + sx * r * 0.78, cy + sy * r * 0.78, r * 0.016, [186, 174, 146, 255]);
        let tx = cx + sx * r * 0.50;
        let ty = cy + sy * r * 0.50 + r * 0.035;
        let txt = format!("{}", i * 30);
        if i != 0 {
            c.text(fonts, &txt, tx, ty, r * 0.105, FontKind::Mono, [160, 149, 122, 255], Align::Center, 0.0);
        }
    }
    c.fill_rect((cx - r * 0.12) as i32, (cy - r * 0.88) as i32, (r * 0.24) as i32, (r * 0.13) as i32, [132, 204, 112, 255]);
    c.text(fonts, "0", cx, cy - r * 0.785, r * 0.11, FontKind::MonoBold, [20, 28, 20, 255], Align::Center, 0.0);
    c.text(fonts, "SYNCHROSCOPE", cx, cy + r * 0.56, r * 0.13, FontKind::MonoBold, [218, 206, 178, 255], Align::Center, r * 0.02);
    c.text(fonts, "TG-1 · 50 Hz", cx, cy + r * 0.73, r * 0.105, FontKind::Mono, [160, 150, 126, 255], Align::Center, r * 0.01);
    image_srgb(&c, false)
}

pub fn make_clock_face(fonts: &Fonts, size: u32, seed: u32) -> Image {
    let s = size;
    let mut c = Canvas::new(s as usize, s as usize, [0, 0, 0, 255]);
    let cx = s as f32 * 0.5;
    let cy = s as f32 * 0.5;
    let r = s as f32 * 0.5;
    for y in 0..s {
        for x in 0..s {
            let u = x as f32 / s as f32;
            let v = y as f32 / s as f32;
            let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt() * 2.0;
            let n = fbm(u, v, 3, 18.0, seed);
            let mut col = [216.0 + n * 14.0, 204.0 + n * 12.0, 172.0 + n * 10.0];
            let dirt = smoothstep(0.62, 1.0, d) * 0.62;
            col[0] = mix(col[0], 92.0, dirt);
            col[1] = mix(col[1], 80.0, dirt);
            col[2] = mix(col[2], 56.0, dirt);
            let i = (y as usize * s as usize + x as usize) * 4;
            for k in 0..3 {
                c.px[i + k] = col[k].clamp(0.0, 255.0) as u8;
            }
        }
    }
    c.ring(cx, cy, r * 0.92, r * 0.05, [52, 48, 40, 255]);
    c.ring(cx, cy, r * 0.86, r * 0.015, [128, 112, 84, 255]);
    for i in 0..60 {
        let a = i as f32 / 60.0 * std::f32::consts::TAU;
        let (sx, sy) = (a.sin(), -a.cos());
        let major = i % 5 == 0;
        let inner = if major { r * 0.68 } else { r * 0.76 };
        c.line(cx + sx * inner, cy + sy * inner, cx + sx * r * 0.84, cy + sy * r * 0.84, if major { r * 0.028 } else { r * 0.011 }, [34, 32, 28, 255]);
    }
    // Tick blocks in place of numerals (kept graphic and legible at distance).
    for i in 0..12 {
        let a = i as f32 / 12.0 * std::f32::consts::TAU;
        let rr = r * 0.59;
        let tx = cx + a.sin() * rr;
        let ty = cy - a.cos() * rr + r * 0.055;
        let txt = if i == 0 { "12".to_string() } else { format!("{}", i) };
        c.text(fonts, &txt, tx, ty, r * 0.15, FontKind::MonoBold, [34, 32, 28, 255], Align::Center, 0.0);
    }
    c.text(fonts, "Nucleon Works", cx, cy + r * 0.34, r * 0.095, FontKind::MonoBold, [84, 74, 58, 255], Align::Center, r * 0.018);
    image_srgb(&c, false)
}
