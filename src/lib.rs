use anyhow::Result;
use image::DynamicImage;
use rayon::prelude::*;
use std::path::Path;
#[cfg(feature = "turbo")]
use turbojpeg;
use wide::f32x8;

#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug)]
pub struct EnhanceConfig {
    pub name: &'static str,
    pub temp: f32,
    pub tint: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub texture: f32,
    pub clarity: f32,
    pub dehaze: f32,
    pub vibrance: f32,
    pub saturation: f32,
}

pub const PROFILES: &[EnhanceConfig] = &[
    EnhanceConfig {
        name: "standard_pop",
        temp: 0.0,
        tint: 0.0,
        exposure: 0.3,
        contrast: 15.0,
        highlights: -10.0,
        shadows: 20.0,
        whites: 10.0,
        blacks: -5.0,
        texture: 10.0,
        clarity: 15.0,
        dehaze: 5.0,
        vibrance: 20.0,
        saturation: 5.0,
    },
    EnhanceConfig {
        name: "warm_portrait",
        temp: 25.0,
        tint: 10.0,
        exposure: 0.2,
        contrast: 5.0,
        highlights: -15.0,
        shadows: 25.0,
        whites: 5.0,
        blacks: -5.0,
        texture: -5.0,
        clarity: -5.0,
        dehaze: 0.0,
        vibrance: 30.0,
        saturation: 8.0,
    },
    EnhanceConfig {
        name: "cool_landscape",
        temp: -20.0,
        tint: -5.0,
        exposure: 0.0,
        contrast: 10.0,
        highlights: -5.0,
        shadows: 10.0,
        whites: 15.0,
        blacks: -10.0,
        texture: 25.0,
        clarity: 20.0,
        dehaze: 25.0,
        vibrance: 25.0,
        saturation: 5.0,
    },
    EnhanceConfig {
        name: "moody_lowkey",
        temp: -5.0,
        tint: 0.0,
        exposure: -0.3,
        contrast: 5.0,
        highlights: -30.0,
        shadows: 35.0,
        whites: -10.0,
        blacks: -25.0,
        texture: 0.0,
        clarity: 10.0,
        dehaze: 10.0,
        vibrance: 15.0,
        saturation: 0.0,
    },
    EnhanceConfig {
        name: "hdr_like",
        temp: 0.0,
        tint: 0.0,
        exposure: 0.5,
        contrast: 5.0,
        highlights: -40.0,
        shadows: 50.0,
        whites: 25.0,
        blacks: -25.0,
        texture: 15.0,
        clarity: 30.0,
        dehaze: 15.0,
        vibrance: 20.0,
        saturation: 10.0,
    },
    EnhanceConfig {
        name: "ultra_fast",
        temp: 0.0,
        tint: 0.0,
        exposure: 0.25,
        contrast: 10.0,
        highlights: -15.0,
        shadows: 20.0,
        whites: 5.0,
        blacks: -5.0,
        texture: 0.0,
        clarity: 0.0,
        dehaze: 0.0,
        vibrance: 10.0,
        saturation: 5.0,
    },
];

pub fn open_image_any(path: &Path) -> Result<DynamicImage> {
    #[cfg(feature = "turbo")]
    {
        use anyhow::Context;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "jpg" | "jpeg" | "jfif") {
            if let Ok(bytes) = std::fs::read(path) {
                if let Ok(mut decomp) = turbojpeg::Decompressor::new() {
                    if let Ok(header) = decomp.read_header(&bytes) {
                        let w = header.width as usize;
                        let h = header.height as usize;
                        let mut buf_vec = vec![0u8; w * h * 3];
                        let image = turbojpeg::Image {
                            pixels: &mut buf_vec[..],
                            width: w,
                            pitch: w * 3,
                            height: h,
                            format: turbojpeg::PixelFormat::RGB,
                        };
                        if decomp.decompress(&bytes, image).is_ok() {
                            if let Some(rgb) =
                                image::RgbImage::from_raw(w as u32, h as u32, buf_vec)
                            {
                                return Ok(DynamicImage::ImageRgb8(rgb));
                            }
                        }
                    }
                }
            }
        }
        Ok(image::open(path).with_context(|| format!("open {:?}", path))?)
    }
    #[cfg(not(feature = "turbo"))]
    {
        Ok(image::open(path)?)
    }
}

pub fn process_image(img: &DynamicImage, cfg: EnhanceConfig) -> DynamicImage {
    let rgb = img.to_rgb8();
    let (w, h) = rgb.dimensions();
    process_image_bytes(rgb.as_raw(), w, h, cfg)
}

pub fn process_image_bytes(data: &[u8], w: u32, h: u32, cfg: EnhanceConfig) -> DynamicImage {
    #[cfg(feature="profile")]
    let t_start = std::time::Instant::now();
    // ...existing code (moved from main.rs) ...
    let n = (w * h) as usize;
    let mut r: Vec<f32> = vec![0.0; n];
    let mut g: Vec<f32> = vec![0.0; n];
    let mut b: Vec<f32> = vec![0.0; n];
    let apply_wb = cfg.temp.abs() > 0.01 || cfg.tint.abs() > 0.01;
    let t = (cfg.temp / 100.0).clamp(-1.0, 1.0);
    let ti = (cfg.tint / 100.0).clamp(-1.0, 1.0);
    let r_scale = if apply_wb { 1.0 + t * 0.4 } else { 1.0 };
    let b_scale = if apply_wb { 1.0 - t * 0.4 } else { 1.0 };
    let g_scale = if apply_wb { 1.0 + ti * 0.3 } else { 1.0 };
    let gain = if cfg.exposure.abs() > 1e-4 {
        2f32.powf(cfg.exposure)
    } else {
        1.0
    };
    {
        const LANES: usize = 8;
        let rs = f32x8::splat(r_scale * gain / 255.0);
        let gs = f32x8::splat(g_scale * gain / 255.0);
        let bs = f32x8::splat(b_scale * gain / 255.0);
        let mut i = 0;
        while i + LANES <= n {
            let base = i * 3;
            let mut rv_a = [0f32; LANES];
            let mut gv_a = [0f32; LANES];
            let mut bv_a = [0f32; LANES];
            for k in 0..LANES {
                let p = base + k * 3;
                rv_a[k] = data[p] as f32;
                gv_a[k] = data[p + 1] as f32;
                bv_a[k] = data[p + 2] as f32;
            }
            let rv = f32x8::new(rv_a) * rs;
            let gv = f32x8::new(gv_a) * gs;
            let bv = f32x8::new(bv_a) * bs;
            let rv_s: [f32; 8] = rv.into();
            let gv_s: [f32; 8] = gv.into();
            let bv_s: [f32; 8] = bv.into();
            for k in 0..LANES {
                r[i + k] = rv_s[k].min(4.0);
                g[i + k] = gv_s[k].min(4.0);
                b[i + k] = bv_s[k].min(4.0);
            }
            i += LANES;
        }
        for j in i..n {
            let p = j * 3;
            r[j] = (data[p] as f32 / 255.0 * r_scale * gain).min(4.0);
            g[j] = (data[p + 1] as f32 / 255.0 * g_scale * gain).min(4.0);
            b[j] = (data[p + 2] as f32 / 255.0 * b_scale * gain).min(4.0);
        }
    }
    let mut luma_orig: Vec<f32> = vec![0.0; n];
    let mut luma: Vec<f32> = vec![0.0; n];
    #[cfg(feature="profile")]
    let t_after_wb = std::time::Instant::now();
    {
        const LANES: usize = 8;
        let cr = f32x8::splat(0.299);
        let cg = f32x8::splat(0.587);
        let cb = f32x8::splat(0.114);
        let mut i = 0;
        while i + LANES <= n {
            let mut ra = [0f32; LANES];
            let mut ga = [0f32; LANES];
            let mut ba = [0f32; LANES];
            for k in 0..LANES {
                ra[k] = r[i + k];
                ga[k] = g[i + k];
                ba[k] = b[i + k];
            }
            let rv = f32x8::new(ra);
            let gv = f32x8::new(ga);
            let bv = f32x8::new(ba);
            let lv = rv * cr + gv * cg + bv * cb;
            let la: [f32; 8] = lv.into();
            for k in 0..LANES {
                luma_orig[i + k] = la[k];
                luma[i + k] = la[k];
            }
            i += LANES;
        }
        for j in i..n {
            let val = 0.299 * r[j] + 0.587 * g[j] + 0.114 * b[j];
            luma_orig[j] = val;
            luma[j] = val;
        }
    }
    let effective_dehaze = if cfg.dehaze.abs() < 8.0 {
        0.0
    } else {
        cfg.dehaze
    };
    let effective_clarity = if cfg.clarity.abs() < 18.0 {
        0.0
    } else {
        cfg.clarity
    };
    let effective_texture = if cfg.texture.abs() < 8.0 {
        0.0
    } else {
        cfg.texture
    };
    let mut blur_big_cache: Option<Vec<f32>> = None;
    if effective_dehaze.abs() > 0.1 {
        let blur_big = fast_big_blur(&luma, w as usize, h as usize);
        blur_big_cache = Some(blur_big.clone());
        let de = effective_dehaze / 100.0;
        let a_light = approximate_percentile(&blur_big, 0.95);
        let hpos = (de * 0.75).clamp(0.0, 0.95);
        let hneg = (-de * 0.5).clamp(0.0, 0.95);
        if de > 0.0 {
            for x in &mut luma {
                *x = ((*x - a_light * hpos) / (1.0 - hpos)).clamp(0.0, 1.0);
            }
        } else {
            for x in &mut luma {
                *x = (*x * (1.0 - hneg) + a_light * hneg).clamp(0.0, 1.0);
            }
        }
    }
    let tone_lut = build_tone_lut(&cfg);
    if let Some(lut) = &tone_lut {
        let scale = (lut.len() - 1) as f32;
        for v in &mut luma {
            let idx = (v.clamp(0.0, 1.0) * scale).round() as usize;
            *v = lut[idx];
        }
    }
    let need_texture = effective_texture.abs() > 0.1;
    let need_clarity = effective_clarity.abs() > 0.1;
    if need_texture || need_clarity {
        let base_luma = luma.clone();
        let blur_small = if need_texture {
            Some(box_blur(&base_luma, w as usize, h as usize, 1))
        } else {
            None
        };
        let blur_big = if need_clarity {
            if let Some(ref cached) = blur_big_cache {
                Some(cached.clone())
            } else {
                Some(box_blur(&base_luma, w as usize, h as usize, 3))
            }
        } else {
            None
        };
        for i in 0..luma.len() {
            let mut v = luma[i];
            if let (true, Some(ref bs)) = (need_texture, &blur_small) {
                let amount = effective_texture / 100.0 * 0.4;
                v = (v + (base_luma[i] - bs[i]) * amount).clamp(0.0, 1.0);
            }
            if let (true, Some(ref bb)) = (need_clarity, &blur_big) {
                let amount = effective_clarity / 100.0 * 0.5;
                v = (v + (base_luma[i] - bb[i]) * amount).clamp(0.0, 1.0);
            }
            luma[i] = v;
        }
    }
    #[cfg(feature="profile")]
    let t_after_local = std::time::Instant::now();
    let vib = cfg.vibrance / 100.0;
    let sat_all = cfg.saturation / 100.0;
    let mut out_buf = vec![0u8; r.len() * 3];
    let parallel = r.len() > 250_000;
    if parallel {
        out_buf.par_chunks_mut(3).enumerate().for_each(|(i, px)| {
            let old_l = luma_orig[i];
            let new_l = luma[i];
            let mut rr = r[i];
            let mut gg = g[i];
            let mut bb = b[i];
            if old_l > 1e-5 {
                let scale = (new_l / old_l).clamp(0.0, 4.0);
                rr *= scale;
                gg *= scale;
                bb *= scale;
            }
            if vib.abs() > 1e-6 || sat_all.abs() > 1e-6 {
                let gray = (rr + gg + bb) / 3.0;
                let mut rr2 = rr;
                let mut gg2 = gg;
                let mut bb2 = bb;
                if vib.abs() > 1e-6 {
                    let maxc = rr.max(gg).max(bb);
                    let minc = rr.min(gg).min(bb);
                    let sat = (maxc - minc).clamp(0.0, 1.0);
                    let factor = 1.0 + vib * (1.0 - sat);
                    rr2 = gray + (rr - gray) * factor;
                    gg2 = gray + (gg - gray) * factor;
                    bb2 = gray + (bb - gray) * factor;
                }
                if sat_all.abs() > 1e-6 {
                    let factor = 1.0 + sat_all;
                    rr2 = gray + (rr2 - gray) * factor;
                    gg2 = gray + (gg2 - gray) * factor;
                    bb2 = gray + (bb2 - gray) * factor;
                }
                rr = rr2;
                gg = gg2;
                bb = bb2;
            }
            px[0] = (rr.clamp(0.0, 1.0) * 255.0) as u8;
            px[1] = (gg.clamp(0.0, 1.0) * 255.0) as u8;
            px[2] = (bb.clamp(0.0, 1.0) * 255.0) as u8;
        });
    } else {
        for i in 0..r.len() {
            let old_l = luma_orig[i];
            let new_l = luma[i];
            if old_l > 1e-5 {
                let scale = (new_l / old_l).clamp(0.0, 4.0);
                r[i] *= scale;
                g[i] *= scale;
                b[i] *= scale;
            }
            if vib.abs() > 1e-6 || sat_all.abs() > 1e-6 {
                let gray = (r[i] + g[i] + b[i]) / 3.0;
                if vib.abs() > 1e-6 {
                    let maxc = r[i].max(g[i]).max(b[i]);
                    let minc = r[i].min(g[i]).min(b[i]);
                    let sat = (maxc - minc).clamp(0.0, 1.0);
                    let factor = 1.0 + vib * (1.0 - sat);
                    r[i] = gray + (r[i] - gray) * factor;
                    g[i] = gray + (g[i] - gray) * factor;
                    b[i] = gray + (b[i] - gray) * factor;
                }
                if sat_all.abs() > 1e-6 {
                    let factor = 1.0 + sat_all;
                    r[i] = gray + (r[i] - gray) * factor;
                    g[i] = gray + (g[i] - gray) * factor;
                    b[i] = gray + (b[i] - gray) * factor;
                }
            }
            let o = i * 3;
            out_buf[o] = (r[i].clamp(0.0, 1.0) * 255.0) as u8;
            out_buf[o + 1] = (g[i].clamp(0.0, 1.0) * 255.0) as u8;
            out_buf[o + 2] = (b[i].clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    let img_out = DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, out_buf).expect("buffer size correct"));
    #[cfg(feature="profile")]
    {
        let t_end = std::time::Instant::now();
        eprintln!("TIMING wb+load={:.3}ms luma/tone={:.3}ms local={:.3}ms total={:.3}ms", 
            (t_after_wb - t_start).as_secs_f64()*1000.0,
            (t_after_local - t_after_wb).as_secs_f64()*1000.0,
            (t_end - t_after_local).as_secs_f64()*1000.0,
            (t_end - t_start).as_secs_f64()*1000.0);
    }
    img_out
}

// helper functions copied from main.rs
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn box_blur(src: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    if radius == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0f32; src.len()];
    let mut dst = vec![0f32; src.len()];
    let size = 2 * radius + 1;
    for y in 0..h {
        let row = &src[y * w..y * w + w];
        let mut acc = 0f32;
        for x in 0..w + radius {
            if x < w {
                acc += row[x];
            }
            if x >= size {
                let left = x - size;
                if left < w {
                    acc -= row[left];
                }
            }
            if x >= radius {
                let out_x = x - radius;
                if out_x < w {
                    tmp[y * w + out_x] = acc / size as f32;
                }
            }
        }
    }
    for x in 0..w {
        let mut acc = 0f32;
        for y in 0..h + radius {
            if y < h {
                acc += tmp[y * w + x];
            }
            if y >= size {
                let up = y - size;
                if up < h {
                    acc -= tmp[up * w + x];
                }
            }
            if y >= radius {
                let out_y = y - radius;
                if out_y < h {
                    dst[out_y * w + x] = acc / size as f32;
                }
            }
        }
    }
    dst
}
fn approximate_percentile(data: &[f32], p: f32) -> f32 {
    use rand::{rngs::SmallRng, Rng, SeedableRng};
    let len = data.len();
    if len == 0 {
        return 0.0;
    }
    let samples = len.min(512);
    let mut rng = SmallRng::seed_from_u64(12345);
    let mut buf: Vec<f32> = Vec::with_capacity(samples);
    for _ in 0..samples {
        let idx = rng.gen_range(0..len);
        buf.push(data[idx]);
    }
    let k = ((samples as f32 - 1.0) * p).round() as usize;
    if k < buf.len() {
        buf.select_nth_unstable_by(k, |a, b| a.partial_cmp(b).unwrap());
        buf[k].clamp(0.0, 1.0)
    } else {
        buf.iter().cloned().fold(0. / 0., f32::max).clamp(0.0, 1.0)
    }
}
const TONE_LUT_SIZE: usize = 1024;
fn build_tone_lut(cfg: &EnhanceConfig) -> Option<Vec<f32>> {
    if cfg.highlights.abs() < 0.1
        && cfg.shadows.abs() < 0.1
        && cfg.whites.abs() < 0.1
        && cfg.blacks.abs() < 0.1
        && cfg.contrast.abs() < 0.1
    {
        return None;
    }
    let hl = cfg.highlights / 100.0;
    let sh = cfg.shadows / 100.0;
    let wh = cfg.whites / 100.0;
    let bl = cfg.blacks / 100.0;
    let ct = cfg.contrast / 100.0;
    let mut lut = vec![0f32; TONE_LUT_SIZE];
    for i in 0..TONE_LUT_SIZE {
        let mut x = i as f32 / (TONE_LUT_SIZE as f32 - 1.0);
        if ct.abs() > 1e-6 {
            x = 0.5 + (x - 0.5) * (1.0 + ct).clamp(0.0, 2.0);
        }
        if hl.abs() > 1e-6 && x > 0.5 {
            let w = smoothstep(0.5, 1.0, x);
            if hl > 0.0 {
                x += (1.0 - x) * hl * w;
            } else {
                x -= (x - 0.5) * (-hl) * w;
            }
        }
        if sh.abs() > 1e-6 && x < 0.5 {
            let w = smoothstep(0.0, 0.5, x);
            if sh > 0.0 {
                x += (0.5 - x) * sh * w;
            } else {
                x -= x * (-sh) * w;
            }
        }
        if wh.abs() > 1e-6 && x > 0.9 {
            let w = smoothstep(0.9, 1.0, x);
            if wh > 0.0 {
                x += (1.0 - x) * wh * w;
            } else {
                x -= (x - 0.9) * (-wh) * w;
            }
        }
        if bl.abs() > 1e-6 && x < 0.1 {
            let w = 1.0 - smoothstep(0.0, 0.1, x);
            if bl > 0.0 {
                x += (0.1 - x) * bl * w;
            } else {
                x -= x * (-bl) * w;
            }
        }
        lut[i] = x.clamp(0.0, 1.0);
    }
    Some(lut)
}
fn fast_big_blur(luma: &[f32], w: usize, h: usize) -> Vec<f32> {
    if w * h > 400_000 {
        let w2 = w / 2;
        let h2 = h / 2;
        if w2 > 4 && h2 > 4 {
            let mut ds = vec![0f32; w2 * h2];
            for y in 0..h2 {
                for x in 0..w2 {
                    let sx = x * 2;
                    let sy = y * 2;
                    let mut sum = 0.0;
                    let mut cnt = 0;
                    for dy in 0..2 {
                        for dx in 0..2 {
                            if sx + dx < w && sy + dy < h {
                                sum += luma[(sy + dy) * w + (sx + dx)];
                                cnt += 1;
                            }
                        }
                    }
                    ds[y * w2 + x] = sum / cnt as f32;
                }
            }
            let blur_ds = box_blur(&ds, w2, h2, 3);
            let mut up = vec![0f32; w * h];
            for y in 0..h {
                let sy = (y / 2).min(h2 - 1);
                for x in 0..w {
                    let sx = (x / 2).min(w2 - 1);
                    up[y * w + x] = blur_ds[sy * w2 + sx];
                }
            }
            return up;
        }
    }
    box_blur(luma, w, h, 3)
}

// JSON payload (without name) for web API
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EnhanceParams {
    pub temp: f32,
    pub tint: f32,
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub texture: f32,
    pub clarity: f32,
    pub dehaze: f32,
    pub vibrance: f32,
    pub saturation: f32,
}
impl From<EnhanceParams> for EnhanceConfig {
    fn from(p: EnhanceParams) -> Self {
        EnhanceConfig {
            name: "custom",
            temp: p.temp,
            tint: p.tint,
            exposure: p.exposure,
            contrast: p.contrast,
            highlights: p.highlights,
            shadows: p.shadows,
            whites: p.whites,
            blacks: p.blacks,
            texture: p.texture,
            clarity: p.clarity,
            dehaze: p.dehaze,
            vibrance: p.vibrance,
            saturation: p.saturation,
        }
    }
}
