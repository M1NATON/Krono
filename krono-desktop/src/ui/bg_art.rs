use crate::config::{BgArtFit, BgArtPreset, BgArtScope, BgArtSettings};
use crate::ui::motion::{lerp_color, with_alpha};
use crate::ui::theme::ThemePalette;
use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, Rect};
use image::imageops::FilterType;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};

const CHRONOS_BYTES: &[u8] = include_bytes!("../../assets/backgrounds/bg_chronos.webp");
const ASTROLABE_BYTES: &[u8] = include_bytes!("../../assets/backgrounds/bg_astrolabe.webp");
const ALEXANDRIA_BYTES: &[u8] = include_bytes!("../../assets/backgrounds/bg_alexandria.webp");
const ATLAS_BYTES: &[u8] = include_bytes!("../../assets/backgrounds/bg_atlas.webp");
const HERBARIUM_BYTES: &[u8] = include_bytes!("../../assets/backgrounds/bg_herbarium.webp");
const MOUNTAINS_BYTES: &[u8] = include_bytes!("../../assets/backgrounds/bg_mountains.webp");
const NIGHTSKY_BYTES: &[u8] = include_bytes!("../../assets/backgrounds/bg_nightsky.webp");
const BG_ART_SETTINGS_KEY: &str = "krono_bg_art_settings";

pub(crate) struct DecodedMask {
    full_w: usize,
    full_h: usize,
    full_alpha: Vec<u8>,
    blur_w: usize,
    blur_h: usize,
    blur_alpha: Vec<u8>,
}

const MAX_CUSTOM_BG_BYTES: u64 = 25 * 1024 * 1024;

type ActiveMaskSlot = Mutex<Option<(BgArtPreset, Arc<DecodedMask>)>>;
static ACTIVE_MASK: OnceLock<ActiveMaskSlot> = OnceLock::new();

pub fn set_frame_bg_art(ctx: &egui::Context, settings: BgArtSettings) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(BG_ART_SETTINGS_KEY), settings));
}

pub fn get_frame_bg_art(ctx: &egui::Context) -> BgArtSettings {
    ctx.data(|d| d.get_temp::<BgArtSettings>(egui::Id::unique(BG_ART_SETTINGS_KEY)))
        .unwrap_or_default()
}

pub fn builtin_bytes(preset: BgArtPreset) -> Option<&'static [u8]> {
    match preset {
        BgArtPreset::Chronos => Some(CHRONOS_BYTES),
        BgArtPreset::Astrolabe => Some(ASTROLABE_BYTES),
        BgArtPreset::Alexandria => Some(ALEXANDRIA_BYTES),
        BgArtPreset::Atlas => Some(ATLAS_BYTES),
        BgArtPreset::Herbarium => Some(HERBARIUM_BYTES),
        BgArtPreset::Mountains => Some(MOUNTAINS_BYTES),
        BgArtPreset::Nightsky => Some(NIGHTSKY_BYTES),
        BgArtPreset::None | BgArtPreset::Custom => None,
    }
}

pub fn luminance_to_alpha(lum: u8) -> u8 {
    const FLOOR: f32 = 16.0;
    const CEIL: f32 = 235.0;
    let l = lum as f32;
    if l <= FLOOR {
        return 0;
    }
    let norm = ((l - FLOOR) / (CEIL - FLOOR)).clamp(0.0, 1.0);
    (norm.powf(1.15) * 255.0).round().clamp(0.0, 255.0) as u8
}

fn decode_raw_mask(bytes: &[u8]) -> Option<DecodedMask> {
    let img = image::load_from_memory(bytes).ok()?;
    let luma = img.to_luma8();
    let (full_w, full_h) = (luma.width() as usize, luma.height() as usize);
    if full_w == 0 || full_h == 0 {
        return None;
    }
    let full_alpha: Vec<u8> = luma
        .as_raw()
        .iter()
        .map(|&l| luminance_to_alpha(l))
        .collect();
    let blur_img = if img.width().max(img.height()) > 640 {
        img.resize(640, 640, FilterType::Triangle).to_luma8()
    } else {
        luma
    };
    let (blur_w, blur_h) = (blur_img.width() as usize, blur_img.height() as usize);
    let blur_alpha: Vec<u8> = blur_img
        .as_raw()
        .iter()
        .map(|&l| luminance_to_alpha(l))
        .collect();
    Some(DecodedMask {
        full_w,
        full_h,
        full_alpha,
        blur_w,
        blur_h,
        blur_alpha,
    })
}

fn get_mask(preset: BgArtPreset) -> Option<Arc<DecodedMask>> {
    let bytes = builtin_bytes(preset)?;
    let slot = ACTIVE_MASK.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached_preset, mask)) = guard.as_ref() {
        if *cached_preset == preset {
            return Some(Arc::clone(mask));
        }
    }
    let decoded = Arc::new(decode_raw_mask(bytes)?);
    *guard = Some((preset, Arc::clone(&decoded)));
    Some(decoded)
}

fn alpha_to_color_image(w: usize, h: usize, alpha: &[u8]) -> egui::ColorImage {
    let mut rgba = Vec::with_capacity(w * h * 4);
    for &a in alpha {
        rgba.extend_from_slice(&[255, 255, 255, a]);
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba)
}

fn box_blur_channel_3pass(
    buf: &mut [u8],
    w: usize,
    h: usize,
    radius: usize,
    stride: usize,
    offset: usize,
) {
    let r = radius as isize;
    let win = (radius * 2 + 1) as u32;
    let mut tmp = vec![0u8; w * h];
    for _ in 0..3 {
        for y in 0..h {
            let mut sum: u32 = 0;
            for k in -r..=r {
                let x = k.clamp(0, w as isize - 1) as usize;
                sum += buf[(y * w + x) * stride + offset] as u32;
            }
            tmp[y * w] = (sum / win).min(255) as u8;
            for x in 1..w {
                let add_x = (x as isize + r).clamp(0, w as isize - 1) as usize;
                let rem_x = (x as isize - r - 1).clamp(0, w as isize - 1) as usize;
                sum = sum + buf[(y * w + add_x) * stride + offset] as u32
                    - buf[(y * w + rem_x) * stride + offset] as u32;
                tmp[y * w + x] = (sum / win).min(255) as u8;
            }
        }
        for x in 0..w {
            let mut sum: u32 = 0;
            for k in -r..=r {
                let y = k.clamp(0, h as isize - 1) as usize;
                sum += tmp[y * w + x] as u32;
            }
            buf[x * stride + offset] = (sum / win).min(255) as u8;
            for y in 1..h {
                let add_y = (y as isize + r).clamp(0, h as isize - 1) as usize;
                let rem_y = (y as isize - r - 1).clamp(0, h as isize - 1) as usize;
                sum = sum + tmp[add_y * w + x] as u32 - tmp[rem_y * w + x] as u32;
                buf[(y * w + x) * stride + offset] = (sum / win).min(255) as u8;
            }
        }
    }
}

pub(crate) fn box_blur_alpha_3pass(src: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    if radius == 0 || w == 0 || h == 0 || src.len() != w * h {
        return src.to_vec();
    }
    let mut cur = src.to_vec();
    box_blur_channel_3pass(&mut cur, w, h, radius, 1, 0);
    cur
}

fn box_blur_rgba_3pass(rgba: &mut [u8], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return;
    }
    for c in 0..3 {
        box_blur_channel_3pass(rgba, w, h, radius, 4, c);
    }
}

struct ThumbPipeline {
    tx: mpsc::Sender<(BgArtPreset, egui::Context)>,
    rx: mpsc::Receiver<(BgArtPreset, egui::ColorImage)>,
    requested: HashSet<BgArtPreset>,
    textures: HashMap<BgArtPreset, egui::TextureHandle>,
}

static THUMB_PIPE: OnceLock<Mutex<ThumbPipeline>> = OnceLock::new();

fn thumb_pipeline() -> &'static Mutex<ThumbPipeline> {
    THUMB_PIPE.get_or_init(|| {
        let (job_tx, job_rx) = mpsc::channel::<(BgArtPreset, egui::Context)>();
        let (done_tx, done_rx) = mpsc::channel::<(BgArtPreset, egui::ColorImage)>();
        std::thread::Builder::new()
            .name("krono-bg-thumbs".into())
            .spawn(move || {
                while let Ok((preset, ctx)) = job_rx.recv() {
                    let Some(bytes) = builtin_bytes(preset) else {
                        continue;
                    };
                    let Ok(img) = image::load_from_memory(bytes) else {
                        continue;
                    };
                    let thumb = if img.width() > 240 {
                        img.resize(240, 240, FilterType::Triangle)
                    } else {
                        img
                    };
                    let luma = thumb.to_luma8();
                    let alpha: Vec<u8> = luma
                        .as_raw()
                        .iter()
                        .map(|&l| luminance_to_alpha(l))
                        .collect();
                    let color_img =
                        alpha_to_color_image(luma.width() as usize, luma.height() as usize, &alpha);
                    let _ = done_tx.send((preset, color_img));
                    ctx.request_repaint();
                }
            })
            .ok();
        Mutex::new(ThumbPipeline {
            tx: job_tx,
            rx: done_rx,
            requested: HashSet::new(),
            textures: HashMap::new(),
        })
    })
}

pub fn get_or_load_preset_thumbnail(
    ctx: &egui::Context,
    preset: BgArtPreset,
) -> Option<egui::TextureHandle> {
    if !preset.is_active() || preset == BgArtPreset::Custom {
        return None;
    }
    let Ok(mut pipe) = thumb_pipeline().lock() else {
        return None;
    };
    while let Ok((done_preset, img)) = pipe.rx.try_recv() {
        let tex = ctx.load_texture(
            format!("krono_bg_thumb_{done_preset:?}"),
            img,
            egui::TextureOptions::LINEAR,
        );
        pipe.textures.insert(done_preset, tex);
    }
    if let Some(tex) = pipe.textures.get(&preset) {
        return Some(tex.clone());
    }
    if pipe.requested.insert(preset) {
        let _ = pipe.tx.send((preset, ctx.clone()));
    }
    None
}

#[derive(Clone)]
struct DecodedCustomSource {
    full_w: usize,
    full_h: usize,
    full_rgba: Vec<u8>,
    blur_w: usize,
    blur_h: usize,
    blur_rgba: Vec<u8>,
}

fn decode_custom_source_bytes(bytes: &[u8]) -> Result<DecodedCustomSource, String> {
    let mut img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    if img.width().max(img.height()) > 1920 {
        img = img.resize(1920, 1920, FilterType::Triangle);
    }
    let full = img.to_rgba8();
    let (full_w, full_h) = (full.width() as usize, full.height() as usize);
    let blur_img = if img.width().max(img.height()) > 640 {
        img.resize(640, 640, FilterType::Triangle).to_rgba8()
    } else {
        full.clone()
    };
    let (blur_w, blur_h) = (blur_img.width() as usize, blur_img.height() as usize);
    Ok(DecodedCustomSource {
        full_w,
        full_h,
        full_rgba: full.into_raw(),
        blur_w,
        blur_h,
        blur_rgba: blur_img.into_raw(),
    })
}

fn render_custom_source(
    src: &DecodedCustomSource,
    blur_px: f32,
    desaturate: bool,
) -> egui::ColorImage {
    let blur_clamped = blur_px.clamp(0.0, 20.0);
    let (w, h, mut raw) = if blur_clamped <= 0.01 {
        (src.full_w, src.full_h, src.full_rgba.clone())
    } else {
        (src.blur_w, src.blur_h, src.blur_rgba.clone())
    };
    if desaturate {
        for px in raw.as_chunks_mut::<4>().0 {
            let lum = 0.2126 * px[0] as f32 + 0.7152 * px[1] as f32 + 0.0722 * px[2] as f32;
            px[0] = (px[0] as f32 * 0.45 + lum * 0.55).clamp(0.0, 255.0) as u8;
            px[1] = (px[1] as f32 * 0.45 + lum * 0.55).clamp(0.0, 255.0) as u8;
            px[2] = (px[2] as f32 * 0.45 + lum * 0.55).clamp(0.0, 255.0) as u8;
        }
    }
    if blur_clamped > 0.01 {
        let r = (blur_clamped * 0.6).round() as usize;
        if r > 0 {
            box_blur_rgba_3pass(&mut raw, w, h, r.clamp(1, 14));
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &raw)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum BgSlot {
    Main = 0,
    Frost = 1,
}

#[derive(Clone, PartialEq, Eq)]
struct BgJobKey {
    preset: BgArtPreset,
    blur_tenths: u16,
    custom_path: Option<String>,
    desat: bool,
}

struct BgJob {
    slot: BgSlot,
    req_id: u64,
    key: BgJobKey,
    ctx: egui::Context,
}

struct BgJobDone {
    slot: BgSlot,
    req_id: u64,
    key: BgJobKey,
    img: Result<egui::ColorImage, String>,
}

struct SlotState {
    gen: Arc<AtomicU64>,
    desired_key: Option<BgJobKey>,
    loaded_key: Option<BgJobKey>,
    tex: Option<egui::TextureHandle>,
    last_error: Option<String>,
}

impl SlotState {
    fn new() -> Self {
        Self {
            gen: Arc::new(AtomicU64::new(0)),
            desired_key: None,
            loaded_key: None,
            tex: None,
            last_error: None,
        }
    }
}

struct ActiveBgPipeline {
    tx: mpsc::Sender<BgJob>,
    rx: mpsc::Receiver<BgJobDone>,
    slots: [SlotState; 2],
}

static BG_PIPE: OnceLock<Mutex<ActiveBgPipeline>> = OnceLock::new();

fn build_bg_color_image(
    key: &BgJobKey,
    is_frost: bool,
    cached_custom: &mut Option<(String, i64, u64, Arc<DecodedCustomSource>)>,
) -> Result<egui::ColorImage, String> {
    if key.preset == BgArtPreset::Custom {
        let path_str = key
            .custom_path
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| "missing path".to_string())?;
        let path = Path::new(path_str);
        let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
        let size = meta.len();
        if size > MAX_CUSTOM_BG_BYTES {
            return Err("custom background exceeds 25 MiB limit".to_string());
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let src = if let Some((_, _, _, cs)) = cached_custom
            .as_ref()
            .filter(|(cp, cm, csz, _)| cp == path_str && *cm == mtime && *csz == size)
        {
            Arc::clone(cs)
        } else {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let decoded = Arc::new(decode_custom_source_bytes(&bytes)?);
            *cached_custom = Some((path_str.to_string(), mtime, size, Arc::clone(&decoded)));
            decoded
        };
        return Ok(render_custom_source(
            &src,
            key.blur_tenths as f32 / 10.0,
            key.desat,
        ));
    }
    let mask = get_mask(key.preset).ok_or_else(|| "decode failed".to_string())?;
    if key.blur_tenths == 0 {
        Ok(alpha_to_color_image(
            mask.full_w,
            mask.full_h,
            &mask.full_alpha,
        ))
    } else {
        let blur_px = key.blur_tenths as f32 / 10.0;
        let r = if is_frost {
            ((blur_px.clamp(0.0, 14.0) * 1.4).round() as usize).clamp(1, 20)
        } else {
            ((blur_px.clamp(0.0, 14.0) * 0.7).round() as usize).clamp(1, 14)
        };
        let blurred = box_blur_alpha_3pass(&mask.blur_alpha, mask.blur_w, mask.blur_h, r);
        Ok(alpha_to_color_image(mask.blur_w, mask.blur_h, &blurred))
    }
}

fn bg_pipeline() -> &'static Mutex<ActiveBgPipeline> {
    BG_PIPE.get_or_init(|| {
        let main_slot = SlotState::new();
        let frost_slot = SlotState::new();
        let gens = [Arc::clone(&main_slot.gen), Arc::clone(&frost_slot.gen)];
        let (job_tx, job_rx) = mpsc::channel::<BgJob>();
        let (done_tx, done_rx) = mpsc::channel::<BgJobDone>();
        std::thread::Builder::new()
            .name("krono-bg-worker".into())
            .spawn(move || {
                let mut cached_custom: Option<(String, i64, u64, Arc<DecodedCustomSource>)> = None;
                while let Ok(job) = job_rx.recv() {
                    if job.req_id != gens[job.slot as usize].load(Ordering::Relaxed) {
                        continue;
                    }
                    let img = build_bg_color_image(
                        &job.key,
                        job.slot == BgSlot::Frost,
                        &mut cached_custom,
                    );
                    if job.req_id != gens[job.slot as usize].load(Ordering::Relaxed) {
                        continue;
                    }
                    let _ = done_tx.send(BgJobDone {
                        slot: job.slot,
                        req_id: job.req_id,
                        key: job.key,
                        img,
                    });
                    job.ctx.request_repaint();
                }
            })
            .ok();
        Mutex::new(ActiveBgPipeline {
            tx: job_tx,
            rx: done_rx,
            slots: [main_slot, frost_slot],
        })
    })
}

fn quantize_blur(blur: f32) -> u16 {
    if blur <= 0.01 {
        0
    } else {
        (blur.clamp(0.0, 20.0) * 10.0).round() as u16
    }
}

fn make_job_key(settings: &BgArtSettings, slot: BgSlot) -> BgJobKey {
    let blur_px = match (settings.preset, slot) {
        (BgArtPreset::Custom, BgSlot::Frost) => {
            (settings.custom_blur + settings.blur_radius).clamp(0.0, 20.0)
        }
        (BgArtPreset::Custom, BgSlot::Main) => settings.custom_blur.clamp(0.0, 20.0),
        (_, BgSlot::Frost) => settings.blur_radius.clamp(0.0, 14.0),
        (_, BgSlot::Main) => {
            if settings.blur_enabled {
                settings.blur_radius.clamp(0.0, 14.0)
            } else {
                0.0
            }
        }
    };
    BgJobKey {
        preset: settings.preset,
        blur_tenths: quantize_blur(blur_px),
        custom_path: if settings.preset == BgArtPreset::Custom {
            settings.custom_path.clone()
        } else {
            None
        },
        desat: settings.preset == BgArtPreset::Custom && settings.custom_tint,
    }
}

fn drain_bg_results(ctx: &egui::Context, pipe: &mut ActiveBgPipeline) {
    while let Ok(done) = pipe.rx.try_recv() {
        let s = &mut pipe.slots[done.slot as usize];
        if done.req_id != s.gen.load(Ordering::Relaxed) {
            continue;
        }
        s.loaded_key = Some(done.key);
        match done.img {
            Ok(color_img) => {
                s.tex = Some(ctx.load_texture(
                    format!("krono_bg_slot_{:?}", done.slot as u8),
                    color_img,
                    egui::TextureOptions::LINEAR,
                ));
                s.last_error = None;
            }
            Err(err) => {
                s.tex = None;
                s.last_error = Some(err);
            }
        }
    }
}

fn get_or_request_slot(
    ctx: &egui::Context,
    settings: &BgArtSettings,
    slot: BgSlot,
) -> (Option<egui::TextureHandle>, Option<String>) {
    if !settings.enabled {
        return (None, None);
    }
    let key = make_job_key(settings, slot);
    let Ok(mut pipe) = bg_pipeline().lock() else {
        return (None, None);
    };
    drain_bg_results(ctx, &mut pipe);
    let tx = pipe.tx.clone();
    let s = &mut pipe.slots[slot as usize];
    if s.desired_key.as_ref() != Some(&key) {
        s.desired_key = Some(key.clone());
        let req_id = s.gen.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = tx.send(BgJob {
            slot,
            req_id,
            key,
            ctx: ctx.clone(),
        });
    }
    (s.tex.clone(), s.last_error.clone())
}

pub fn custom_bg_error(
    ctx: &egui::Context,
    settings: &BgArtSettings,
    _p: &ThemePalette,
) -> Option<String> {
    if settings.preset != BgArtPreset::Custom || settings.custom_path.as_deref().is_none() {
        return None;
    }
    get_or_request_slot(ctx, settings, BgSlot::Main).1
}

pub(crate) fn aspect_fill_uv_biased(tex_size: [usize; 2], target: egui::Vec2, x_bias: f32) -> Rect {
    let (tw, th) = (tex_size[0].max(1) as f32, tex_size[1].max(1) as f32);
    let tex_aspect = tw / th;
    let box_aspect = (target.x / target.y.max(1.0)).max(0.01);
    if tex_aspect > box_aspect {
        let keep = box_aspect / tex_aspect;
        let dx = (1.0 - keep) * x_bias.clamp(0.0, 1.0);
        Rect::from_min_max(pos2(dx, 0.0), pos2(dx + keep, 1.0))
    } else {
        let keep = tex_aspect / box_aspect;
        let dy = (1.0 - keep) * 0.5;
        Rect::from_min_max(pos2(0.0, dy), pos2(1.0, 1.0 - dy))
    }
}

fn aspect_fit_rect(tex_size: [usize; 2], target: Rect) -> Rect {
    let (tw, th) = (tex_size[0].max(1) as f32, tex_size[1].max(1) as f32);
    let scale = (target.width() / tw).min(target.height() / th);
    Rect::from_center_size(target.center(), vec2(tw * scale, th * scale))
}

fn custom_gpu_tint(p: &ThemePalette, settings: &BgArtSettings, alpha: f32) -> Color32 {
    let base = if settings.custom_tint {
        lerp_color(
            Color32::WHITE,
            lerp_color(p.bg_canvas, p.accent, 0.28),
            0.32,
        )
    } else {
        Color32::WHITE
    };
    with_alpha(base, alpha)
}

fn paint_custom_image(
    ui: &egui::Ui,
    screen: Rect,
    rect: Rect,
    tex: &egui::TextureHandle,
    fit: BgArtFit,
    tint: Color32,
) {
    let full_uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    let (dst, uv) = match fit {
        BgArtFit::Cover => {
            let screen_uv = aspect_fill_uv_biased(tex.size(), screen.size(), 0.5);
            (
                rect,
                super::empty_state::sub_uv_for_rect(screen, rect, screen_uv),
            )
        }
        BgArtFit::Contain => (aspect_fit_rect(tex.size(), screen), full_uv),
    };
    ui.painter()
        .with_clip_rect(rect)
        .image(tex.id(), dst, uv, tint);
}

fn frosted_alpha(settings: &BgArtSettings, dark: bool, intensity: f32) -> f32 {
    let opacity = settings.opacity.clamp(0.05, 0.90) * intensity;
    if settings.preset == BgArtPreset::Custom {
        (opacity * 0.82).clamp(0.05, 0.72)
    } else if dark {
        (opacity * 0.78).clamp(0.05, 0.62)
    } else {
        (opacity * 0.48).clamp(0.03, 0.42)
    }
}

pub fn paint_frosted_screen_layer(
    ui: &egui::Ui,
    p: &ThemePalette,
    rect: Rect,
    settings: &BgArtSettings,
    intensity_scale: f32,
) {
    paint_frosted_layer(
        ui,
        p,
        rect,
        ui.ctx().viewport_rect(),
        settings,
        intensity_scale,
    );
}

pub(super) fn paint_frosted_layer(
    ui: &egui::Ui,
    p: &ThemePalette,
    rect: Rect,
    screen: Rect,
    settings: &BgArtSettings,
    intensity_scale: f32,
) {
    if !settings.enabled || !rect.is_positive() {
        return;
    }
    let Some(tex) = get_or_request_slot(ui.ctx(), settings, BgSlot::Frost).0 else {
        return;
    };
    let alpha = frosted_alpha(settings, p.is_dark, intensity_scale);
    if settings.preset == BgArtPreset::Custom {
        paint_custom_image(
            ui,
            screen,
            rect,
            &tex,
            settings.custom_fit,
            custom_gpu_tint(p, settings, alpha),
        );
        return;
    }
    let full_uv = aspect_fill_uv_biased(tex.size(), screen.size(), 0.5);
    let uv = super::empty_state::sub_uv_for_rect(screen, rect, full_uv);
    let base = if p.is_dark {
        lerp_color(p.text_secondary, p.accent_text, 0.30)
    } else {
        p.text_muted
    };
    ui.painter()
        .with_clip_rect(rect)
        .image(tex.id(), rect, uv, with_alpha(base, alpha));
}

pub fn paint_bg_layer(
    ui: &egui::Ui,
    p: &ThemePalette,
    rect: Rect,
    settings: &BgArtSettings,
    intensity_scale: f32,
    _x_bias: f32,
) {
    if !settings.enabled || !rect.is_positive() {
        return;
    }
    let Some(tex) = get_or_request_slot(ui.ctx(), settings, BgSlot::Main).0 else {
        return;
    };
    if settings.preset == BgArtPreset::Custom {
        let alpha = (settings.opacity * intensity_scale).clamp(0.05, 0.95);
        paint_custom_image(
            ui,
            ui.ctx().viewport_rect(),
            rect,
            &tex,
            settings.custom_fit,
            custom_gpu_tint(p, settings, alpha),
        );
        return;
    }
    let screen = ui.ctx().viewport_rect();
    let full_uv = aspect_fill_uv_biased(tex.size(), screen.size(), 0.5);
    let uv = super::empty_state::sub_uv_for_rect(screen, rect, full_uv);
    let alpha = if p.is_dark {
        (settings.opacity * intensity_scale).clamp(0.02, 0.95)
    } else {
        (settings.opacity * 0.68 * intensity_scale).clamp(0.015, 0.72)
    };
    let base = if p.is_dark {
        lerp_color(p.text_secondary, p.accent_text, 0.28)
    } else {
        lerp_color(p.text_primary, p.text_muted, 0.35)
    };
    ui.painter()
        .with_clip_rect(rect)
        .image(tex.id(), rect, uv, with_alpha(base, alpha));
}

pub(super) fn glass_canvas_scrim(dark: bool, active: bool) -> f32 {
    match (dark, active) {
        (true, true) => 0.50,
        (false, true) => 0.64,
        (true, false) => 0.28,
        (false, false) => 0.42,
    }
}

pub fn paint_ambient_bg_if_everywhere(
    ui: &egui::Ui,
    p: &ThemePalette,
    rect: Rect,
    intensity_scale: f32,
) {
    let settings = get_frame_bg_art(ui.ctx());
    if !settings.enabled
        || settings.scope != BgArtScope::Everywhere
        || settings.surface_style == crate::config::SurfaceStyle::Ink
        || !rect.is_positive()
    {
        return;
    }
    let active = intensity_scale < 0.99;
    let wash = if settings.glass_ui {
        paint_frosted_screen_layer(ui, p, rect, &settings, 1.0);
        glass_canvas_scrim(p.is_dark, active)
    } else {
        paint_bg_layer(ui, p, rect, &settings, intensity_scale, 0.5);
        if !active {
            return;
        }
        if p.is_dark {
            0.36
        } else {
            0.48
        }
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, with_alpha(p.bg_canvas, wash));
}

pub fn paint_sidebar_ambient_bg(ui: &egui::Ui, p: &ThemePalette, rect: Rect) {
    let settings = get_frame_bg_art(ui.ctx());
    if !settings.glass_ui && settings.enabled && settings.scope == BgArtScope::Everywhere {
        paint_bg_layer(ui, p, rect, &settings, 0.52, 0.5);
        let wash = if p.is_dark { 0.22 } else { 0.28 };
        ui.painter().with_clip_rect(rect).rect_filled(
            rect,
            CornerRadius::ZERO,
            with_alpha(p.bg_sidebar, wash),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_glass_preserves_visible_engraving() {
        let settings = BgArtSettings {
            preset: BgArtPreset::Chronos,
            opacity: 0.28,
            ..Default::default()
        };
        for (dark, expected) in [(true, 0.1092), (false, 0.048384)] {
            let visible =
                frosted_alpha(&settings, dark, 1.0) * (1.0 - glass_canvas_scrim(dark, true));
            assert!((visible - expected).abs() < 0.0001);
        }
    }

    #[test]
    fn luminance_to_alpha_maps_floor_and_ceiling() {
        assert_eq!(luminance_to_alpha(0), 0);
        assert_eq!(luminance_to_alpha(16), 0);
        assert!(luminance_to_alpha(17) <= 2);
        assert_eq!(luminance_to_alpha(235), 255);
        assert_eq!(luminance_to_alpha(255), 255);
        assert!(luminance_to_alpha(64) < luminance_to_alpha(128));
    }

    #[test]
    fn all_embedded_presets_decode_cleanly() {
        for preset in BgArtPreset::GALLERY {
            if !preset.is_active() {
                continue;
            }
            let mask = get_mask(preset).expect("embedded preset should decode");
            assert!(mask.full_w >= 400 && mask.full_h >= 200);
            assert!(mask.blur_w.max(mask.blur_h) <= 640);
            assert!(mask.full_alpha.contains(&0));
            assert!(mask.full_alpha.iter().any(|&a| a > 40));
            let img = alpha_to_color_image(2, 1, &[0, 200]);
            assert_eq!(img.pixels[0].a(), 0);
            assert!(img
                .pixels
                .iter()
                .all(|c| c.r() == c.a() && c.g() == c.a() && c.b() == c.a()));
        }
    }

    #[test]
    fn box_blur_3pass_softens_impulse_and_preserves_bounds() {
        let mut src = vec![0u8; 15 * 15];
        src[7 * 15 + 7] = 255;
        let out = box_blur_alpha_3pass(&src, 15, 15, 2);
        assert!(out[7 * 15 + 7] < 255 && out[7 * 15 + 7] > 0 && out[7 * 15 + 8] > 0);
        assert_eq!(out[0], 0);
    }

    #[test]
    fn aspect_fill_uv_handles_wide_and_tall_boxes() {
        let wide = aspect_fill_uv_biased([1600, 900], vec2(1200.0, 400.0), 0.5);
        assert!(wide.min.y > 0.0 && wide.max.y < 1.0);
        let tall = aspect_fill_uv_biased([1600, 900], vec2(400.0, 900.0), 0.5);
        assert!(tall.min.x > 0.0 && tall.max.x < 1.0);
    }

    #[test]
    fn custom_bg_missing_file_returns_err_without_panic() {
        let key = BgJobKey {
            preset: BgArtPreset::Custom,
            blur_tenths: 40,
            custom_path: Some("Z:/no_such_dir_krono_test/missing_bg.png".into()),
            desat: false,
        };
        let mut cache = None;
        assert!(build_bg_color_image(&key, false, &mut cache).is_err());
    }

    #[test]
    fn custom_bg_downscales_oversized_image_to_1920() {
        let img = image::DynamicImage::new_rgba8(2400, 1200);
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        let src = decode_custom_source_bytes(buf.get_ref()).unwrap();
        let decoded = render_custom_source(&src, 0.0, false);
        assert_eq!(decoded.size, [1920, 960]);
    }
}
