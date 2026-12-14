use crate::i18n::{strings, Lang};
use crate::storage::vault::full_vault_path;
use crate::ui::components::icon_button;
use crate::ui::icons::Icon;
use crate::ui::theme::{font_medium, font_mono, ThemePalette};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke,
    TextureHandle, TextureId, TextureOptions, Vec2,
};
use image::{codecs::png::PngEncoder, ImageEncoder};
use krono_core::path::VaultFileKind;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub const MAX_IMAGE_VRAM_BYTES: usize = 192 * 1024 * 1024;
pub const MAX_IMAGE_ENTRIES: usize = 512;
const STAT_REVALIDATE_INTERVAL: Duration = Duration::from_secs(2);
pub const MAX_UPLOADS_PER_FRAME: usize = 4;
const MAX_PENDING_DECODED_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageProfile {
    Thumb,
    Full,
}

impl ImageProfile {
    pub fn max_dim(self) -> u32 {
        match self {
            Self::Thumb => 512,
            Self::Full => 2048,
        }
    }
}

struct DecodeJob {
    key: (String, ImageProfile),
    full_path: PathBuf,
    known_modified: i64,
    known_size: u64,
    ctx: egui::Context,
}

enum DecodeResult {
    Decoded {
        key: (String, ImageProfile),
        modified: i64,
        size: u64,
        image: Option<egui::ColorImage>,
    },
    Unchanged {
        key: (String, ImageProfile),
        modified: i64,
        size: u64,
    },
    Missing {
        key: (String, ImageProfile),
    },
}

fn decoded_key(result: &DecodeResult) -> Option<(String, ImageProfile)> {
    match result {
        DecodeResult::Decoded { key, .. }
        | DecodeResult::Unchanged { key, .. }
        | DecodeResult::Missing { key } => Some(key.clone()),
    }
}

fn decoded_bytes(result: &DecodeResult) -> usize {
    match result {
        DecodeResult::Decoded {
            image: Some(img), ..
        } => img.size[0].saturating_mul(img.size[1]).saturating_mul(4),
        _ => 0,
    }
}

struct DecodePool {
    job_tx: Sender<DecodeJob>,
    res_rx: Receiver<DecodeResult>,
}

impl DecodePool {
    fn spawn() -> Self {
        let (job_tx, job_rx) = mpsc::channel::<DecodeJob>();
        let (res_tx, res_rx) = mpsc::channel::<DecodeResult>();
        let shared_rx = Arc::new(Mutex::new(job_rx));

        for worker_idx in 0..2 {
            let rx = Arc::clone(&shared_rx);
            let tx = res_tx.clone();
            let _ = std::thread::Builder::new()
                .name(format!("krono-img-decode-{worker_idx}"))
                .spawn(move || loop {
                    let job = {
                        let Ok(guard) = rx.lock() else { break };
                        guard.recv()
                    };
                    let Ok(job) = job else { break };
                    let (modified, size) =
                        crate::storage::vault::file_mtime_and_size(&job.full_path);
                    if size == 0 {
                        let _ = tx.send(DecodeResult::Missing { key: job.key });
                        job.ctx.request_repaint();
                        continue;
                    }
                    if job.known_size != 0
                        && job.known_size == size
                        && job.known_modified == modified
                    {
                        let _ = tx.send(DecodeResult::Unchanged {
                            key: job.key,
                            modified,
                            size,
                        });
                        job.ctx.request_repaint();
                        continue;
                    }
                    let max_dim = job.key.1.max_dim();
                    let image = fs::read(&job.full_path)
                        .ok()
                        .and_then(|bytes| image::load_from_memory(&bytes).ok())
                        .map(|img| {
                            let thumb = if img.width() > max_dim || img.height() > max_dim {
                                img.thumbnail(max_dim, max_dim)
                            } else {
                                img
                            };
                            let rgba = thumb.to_rgba8();
                            let w = (rgba.width() as usize).max(1);
                            let h = (rgba.height() as usize).max(1);
                            egui::ColorImage::from_rgba_unmultiplied([w, h], rgba.as_raw())
                        });
                    let _ = tx.send(DecodeResult::Decoded {
                        key: job.key,
                        modified,
                        size,
                        image,
                    });
                    job.ctx.request_repaint();
                });
        }

        Self { job_tx, res_rx }
    }
}

struct CachedImage {
    modified: i64,
    size: u64,
    demo_pinned: bool,
    texture: Option<TextureHandle>,
    size_px: [usize; 2],
    vram_bytes: usize,
    last_used_tick: u64,
    last_checked: Instant,
    checked_epoch: u64,
}

#[derive(Default)]
pub struct ImageTextureCache {
    entries: HashMap<(String, ImageProfile), CachedImage>,
    in_flight: HashSet<(String, ImageProfile)>,
    pool: Option<DecodePool>,
    tick: u64,
    total_vram_bytes: usize,
    stat_epoch: u64,
    pending_decoded: VecDeque<DecodeResult>,
    last_drain_pass: u64,
    uploads_this_pass: usize,
}

impl ImageTextureCache {
    pub fn invalidate_stat_checks(&mut self) {
        self.stat_epoch = self.stat_epoch.wrapping_add(1);
    }
    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn insert_entry(&mut self, key: (String, ImageProfile), entry: CachedImage) {
        let new_vram = entry.vram_bytes;
        if let Some(old) = self.entries.insert(key, entry) {
            self.total_vram_bytes = self.total_vram_bytes.saturating_sub(old.vram_bytes);
        }
        self.total_vram_bytes = self.total_vram_bytes.saturating_add(new_vram);
    }

    fn remove_entry(&mut self, key: &(String, ImageProfile)) {
        if let Some(old) = self.entries.remove(key) {
            self.total_vram_bytes = self.total_vram_bytes.saturating_sub(old.vram_bytes);
        }
    }

    pub(crate) fn evict_lru_to_budget(&mut self, max_vram_bytes: usize) {
        while self.total_vram_bytes > max_vram_bytes || self.entries.len() > MAX_IMAGE_ENTRIES {
            let victim = self
                .entries
                .iter()
                .filter(|(_, e)| !e.demo_pinned)
                .min_by_key(|(_, e)| e.last_used_tick)
                .map(|(k, _)| k.clone());
            let Some(victim_key) = victim else {
                break;
            };
            self.remove_entry(&victim_key);
        }
    }

    fn drain_decoded(&mut self, ctx: &egui::Context) {
        if let Some(pool) = &self.pool {
            while let Ok(res) = pool.res_rx.try_recv() {
                self.pending_decoded.push_back(res);
                while self
                    .pending_decoded
                    .iter()
                    .map(decoded_bytes)
                    .sum::<usize>()
                    > MAX_PENDING_DECODED_BYTES
                {
                    if let Some(dropped) = self.pending_decoded.pop_front() {
                        if let Some(key) = decoded_key(&dropped) {
                            self.in_flight.remove(&key);
                        }
                    }
                }
            }
        }
        let pass = ctx.cumulative_pass_nr();
        if pass != self.last_drain_pass {
            self.last_drain_pass = pass;
            self.uploads_this_pass = 0;
        }
        while self.uploads_this_pass < MAX_UPLOADS_PER_FRAME {
            let Some(res) = self.pending_decoded.pop_front() else {
                break;
            };
            match res {
                DecodeResult::Unchanged {
                    key,
                    modified,
                    size,
                } => {
                    self.in_flight.remove(&key);
                    if let Some(entry) = self.entries.get_mut(&key) {
                        entry.modified = modified;
                        entry.size = size;
                        entry.last_checked = Instant::now();
                        entry.checked_epoch = self.stat_epoch;
                    }
                }
                DecodeResult::Missing { key } => {
                    self.in_flight.remove(&key);
                    self.insert_entry(
                        key,
                        CachedImage {
                            modified: 0,
                            size: 0,
                            demo_pinned: false,
                            texture: None,
                            size_px: [0, 0],
                            vram_bytes: 0,
                            last_used_tick: self.tick,
                            last_checked: Instant::now(),
                            checked_epoch: self.stat_epoch,
                        },
                    );
                }
                DecodeResult::Decoded {
                    key,
                    modified,
                    size,
                    image,
                } => {
                    self.in_flight.remove(&key);
                    let tick = self.next_tick();
                    let (texture, size_px, vram_bytes) = match image {
                        Some(color_img) => {
                            let size_px = [color_img.size[0].max(1), color_img.size[1].max(1)];
                            let vram_bytes = size_px[0] * size_px[1] * 4;
                            let tex_name = format!("krono_img:{}:{:?}", key.0, key.1);
                            let handle =
                                ctx.load_texture(tex_name, color_img, TextureOptions::LINEAR);
                            (Some(handle), size_px, vram_bytes)
                        }
                        None => (None, [0, 0], 0),
                    };
                    self.insert_entry(
                        key,
                        CachedImage {
                            modified,
                            size,
                            demo_pinned: false,
                            texture,
                            size_px,
                            vram_bytes,
                            last_used_tick: tick,
                            last_checked: Instant::now(),
                            checked_epoch: self.stat_epoch,
                        },
                    );
                    self.uploads_this_pass += 1;
                }
            }
        }
        self.evict_lru_to_budget(MAX_IMAGE_VRAM_BYTES);
        if !self.pending_decoded.is_empty() {
            ctx.request_repaint();
        }
    }

    #[cfg(debug_assertions)]
    pub fn insert_demo_texture(
        &mut self,
        ctx: &egui::Context,
        rel_path: &str,
        color_img: egui::ColorImage,
    ) {
        let norm_rel = rel_path.trim().replace('\\', "/");
        let size_px = color_img.size;
        let vram_bytes = size_px[0] * size_px[1] * 4;
        let handle = ctx.load_texture(
            format!("krono_demo_img:{norm_rel}"),
            color_img,
            TextureOptions::LINEAR,
        );
        let tick = self.next_tick();
        let stat_epoch = self.stat_epoch;
        self.insert_entry(
            (norm_rel, ImageProfile::Full),
            CachedImage {
                modified: i64::MAX,
                size: 0,
                demo_pinned: true,
                texture: Some(handle),
                size_px,
                vram_bytes,
                last_used_tick: tick,
                last_checked: Instant::now(),
                checked_epoch: stat_epoch,
            },
        );
    }

    pub fn get_or_load(
        &mut self,
        ctx: &egui::Context,
        vault_dir: &Path,
        rel_path: &str,
    ) -> Option<(TextureId, Vec2)> {
        self.get_or_load_with_profile(ctx, vault_dir, rel_path, ImageProfile::Full)
    }

    pub fn is_loading(&self, rel_path: &str) -> bool {
        let norm_rel = rel_path.trim().replace('\\', "/");
        self.in_flight.contains(&(norm_rel, ImageProfile::Full))
    }

    pub fn get_or_load_with_profile(
        &mut self,
        ctx: &egui::Context,
        vault_dir: &Path,
        rel_path: &str,
        profile: ImageProfile,
    ) -> Option<(TextureId, Vec2)> {
        self.drain_decoded(ctx);

        let norm_rel = rel_path.trim().replace('\\', "/");
        if VaultFileKind::from_path(&norm_rel) != Some(VaultFileKind::Asset) {
            return None;
        }

        let key = (norm_rel.clone(), profile);
        if let Some(cached) = self
            .entries
            .get(&key)
            .or_else(|| self.entries.get(&(norm_rel.clone(), ImageProfile::Full)))
        {
            if cached.demo_pinned {
                return cached.texture.as_ref().map(|t| {
                    (
                        t.id(),
                        vec2(cached.size_px[0] as f32, cached.size_px[1] as f32),
                    )
                });
            }
        }

        if let Some(hit) = self.entries.get(&key) {
            if !hit.demo_pinned
                && hit.checked_epoch == self.stat_epoch
                && hit.last_checked.elapsed() < STAT_REVALIDATE_INTERVAL
            {
                let res = hit
                    .texture
                    .as_ref()
                    .map(|t| (t.id(), vec2(hit.size_px[0] as f32, hit.size_px[1] as f32)));
                let tick = self.next_tick();
                if let Some(entry) = self.entries.get_mut(&key) {
                    entry.last_used_tick = tick;
                }
                return res;
            }
        }

        let full = full_vault_path(vault_dir, &norm_rel).ok()?;
        let source_key = if profile == ImageProfile::Thumb
            && (self
                .entries
                .get(&(norm_rel.clone(), ImageProfile::Full))
                .is_some_and(|e| e.texture.is_some())
                || self
                    .in_flight
                    .contains(&(norm_rel.clone(), ImageProfile::Full)))
        {
            (norm_rel.clone(), ImageProfile::Full)
        } else {
            key.clone()
        };
        if let Some(hit) = self.entries.get(&source_key) {
            if !hit.demo_pinned {
                let stale = hit.checked_epoch != self.stat_epoch
                    || hit.last_checked.elapsed() >= STAT_REVALIDATE_INTERVAL;
                let res = hit
                    .texture
                    .as_ref()
                    .map(|t| (t.id(), vec2(hit.size_px[0] as f32, hit.size_px[1] as f32)));
                let known_modified = hit.modified;
                let known_size = hit.size;
                let tick = self.next_tick();
                if let Some(entry) = self.entries.get_mut(&source_key) {
                    entry.last_used_tick = tick;
                }
                if stale && !self.in_flight.contains(&source_key) {
                    let pool = self.pool.get_or_insert_with(DecodePool::spawn);
                    if pool
                        .job_tx
                        .send(DecodeJob {
                            key: source_key.clone(),
                            full_path: full,
                            known_modified,
                            known_size,
                            ctx: ctx.clone(),
                        })
                        .is_ok()
                    {
                        self.in_flight.insert(source_key);
                    }
                }
                return res;
            }
        }
        if let Some(hit) = self.entries.get(&key) {
            if hit.texture.is_none()
                && hit.checked_epoch == self.stat_epoch
                && hit.last_checked.elapsed() < STAT_REVALIDATE_INTERVAL
            {
                return None;
            }
        }
        if self.in_flight.contains(&source_key) {
            return None;
        }
        let pool = self.pool.get_or_insert_with(DecodePool::spawn);
        if pool
            .job_tx
            .send(DecodeJob {
                key: source_key.clone(),
                full_path: full,
                known_modified: 0,
                known_size: 0,
                ctx: ctx.clone(),
            })
            .is_ok()
        {
            self.in_flight.insert(source_key);
        }
        None
    }
}

pub fn encode_rgba_to_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return Err("invalid clipboard image buffer".to_string());
    }
    let mut buf = Cursor::new(Vec::new());
    PngEncoder::new(&mut buf)
        .write_image(
            rgba,
            width as u32,
            height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| format!("encode png: {e}"))?;
    Ok(buf.into_inner())
}

pub fn copy_image_to_clipboard(vault_dir: &Path, rel_path: &str) -> Result<(), String> {
    let full_path = full_vault_path(vault_dir, rel_path)?;
    let img = image::open(&full_path)
        .map_err(|e| e.to_string())?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_image(arboard::ImageData {
        width: w as usize,
        height: h as usize,
        bytes: std::borrow::Cow::Owned(img.into_raw()),
    })
    .map_err(|e| e.to_string())
}

pub fn render_image_lightbox(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    vault_dir: &Path,
    cache: &mut ImageTextureCache,
    open_path: &mut Option<String>,
) {
    let Some(rel_path) = open_path.clone() else {
        return;
    };
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open_path = None;
        return;
    }

    let s = strings(lang);
    let screen = ctx.viewport_rect();
    let tex_info = cache.get_or_load(ctx, vault_dir, &rel_path);
    let is_loading = cache.is_loading(&rel_path);

    egui::Area::new(egui::Id::unique("krono_image_lightbox_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_response(screen.size(), Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(8, 8, 10, 214),
            );
            if resp.clicked() {
                *open_path = None;
            }
        });

    egui::Area::new(egui::Id::unique("krono_image_lightbox_card"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            let max_w = (screen.width() * 0.88).max(240.0);
            let max_h = (screen.height() * 0.86).max(200.0);

            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .shadow(p.shadow_floating)
                .inner_margin(egui::Margin::same(14))
                .show(ui, |ui| {
                    let body_max_w = (max_w - 28.0).max(200.0);
                    let body_max_h = (max_h - 72.0).max(120.0);
                    if let Some((tex_id, img_sz)) = tex_info {
                        let scale = (body_max_w / img_sz.x.max(1.0))
                            .min(body_max_h / img_sz.y.max(1.0))
                            .min(2.0);
                        let disp = img_sz * scale;
                        ui.set_width(disp.x.max(220.0));

                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&rel_path)
                                    .font(font_mono(11.5))
                                    .color(p.text_secondary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_button(ui, p, Icon::Close, s.tooltip_close, false)
                                        .clicked()
                                    {
                                        *open_path = None;
                                    }
                                },
                            );
                        });
                        ui.add_space(8.0);
                        let (img_rect, img_resp) = ui.allocate_exact_size(disp, Sense::click());
                        ui.painter().image(
                            tex_id,
                            img_rect,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                        ui.painter().rect_stroke(
                            img_rect,
                            CornerRadius::same(6),
                            Stroke::new(1.0_f32, p.border_hairline),
                            egui::StrokeKind::Inside,
                        );
                        let is_ru = matches!(lang, Lang::Ru);
                        img_resp.context_menu(|ui| {
                            if ui
                                .button(if is_ru {
                                    "Скопировать изображение"
                                } else {
                                    "Copy image"
                                })
                                .clicked()
                            {
                                let _ = copy_image_to_clipboard(vault_dir, &rel_path);
                                ui.close();
                            }
                            if ui.button(if is_ru { "Закрыть" } else { "Close" }).clicked() {
                                *open_path = None;
                                ui.close();
                            }
                        });
                        if img_resp.on_hover_cursor(CursorIcon::ZoomOut).clicked() {
                            *open_path = None;
                        }
                    } else {
                        ui.set_width(280.0);
                        ui.horizontal(|ui| {
                            if is_loading {
                                ui.spinner();
                                ui.label(
                                    egui::RichText::new(if matches!(lang, Lang::Ru) {
                                        "Загрузка изображения…"
                                    } else {
                                        "Loading image…"
                                    })
                                    .font(font_medium(12.5))
                                    .color(p.text_secondary),
                                );
                                ctx.request_repaint();
                            } else {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} ({rel_path})",
                                        s.image_not_found
                                    ))
                                    .font(font_medium(12.5))
                                    .color(p.text_muted),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_button(ui, p, Icon::Close, s.tooltip_close, false)
                                        .clicked()
                                    {
                                        *open_path = None;
                                    }
                                },
                            );
                        });
                    }
                });
        });
}

pub fn image_dimensions_from_bytes(bytes: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lru_eviction_enforces_vram_budget_and_preserves_pinned_entries() {
        let mut cache = ImageTextureCache::default();
        cache.insert_entry(
            ("pinned.png".into(), ImageProfile::Full),
            CachedImage {
                modified: 1,
                size: 10,
                demo_pinned: true,
                texture: None,
                size_px: [100, 100],
                vram_bytes: 500,
                last_used_tick: 1,
                last_checked: Instant::now(),
                checked_epoch: 0,
            },
        );
        cache.insert_entry(
            ("old.png".into(), ImageProfile::Thumb),
            CachedImage {
                modified: 1,
                size: 10,
                demo_pinned: false,
                texture: None,
                size_px: [100, 100],
                vram_bytes: 600,
                last_used_tick: 2,
                last_checked: Instant::now(),
                checked_epoch: 0,
            },
        );
        cache.insert_entry(
            ("fresh.png".into(), ImageProfile::Thumb),
            CachedImage {
                modified: 1,
                size: 10,
                demo_pinned: false,
                texture: None,
                size_px: [100, 100],
                vram_bytes: 400,
                last_used_tick: 10,
                last_checked: Instant::now(),
                checked_epoch: 0,
            },
        );

        cache.evict_lru_to_budget(1000);
        assert!(cache.total_vram_bytes <= 1000);
        assert!(cache
            .entries
            .contains_key(&("pinned.png".into(), ImageProfile::Full)));
        assert!(!cache
            .entries
            .contains_key(&("old.png".into(), ImageProfile::Thumb)));
        assert!(cache
            .entries
            .contains_key(&("fresh.png".into(), ImageProfile::Thumb)));
    }

    #[test]
    fn invalidate_stat_checks_bumps_epoch() {
        let mut cache = ImageTextureCache::default();
        assert_eq!(cache.stat_epoch, 0);
        cache.invalidate_stat_checks();
        assert_eq!(cache.stat_epoch, 1);
    }

    #[test]
    fn evict_lru_bounds_zero_byte_failed_entries() {
        let mut cache = ImageTextureCache::default();
        for i in 0..=MAX_IMAGE_ENTRIES {
            cache.insert_entry(
                (format!("broken_{i}.png"), ImageProfile::Full),
                CachedImage {
                    modified: 1,
                    size: 10,
                    demo_pinned: false,
                    texture: None,
                    size_px: [0, 0],
                    vram_bytes: 0,
                    last_used_tick: i as u64,
                    last_checked: Instant::now(),
                    checked_epoch: 0,
                },
            );
        }
        cache.evict_lru_to_budget(MAX_IMAGE_VRAM_BYTES);
        assert_eq!(cache.entries.len(), MAX_IMAGE_ENTRIES);
        assert!(!cache
            .entries
            .contains_key(&("broken_0.png".into(), ImageProfile::Full)));
    }

    #[test]
    fn missing_result_caches_negative_entry_until_epoch_changes() {
        let ctx = egui::Context::default();
        let mut cache = ImageTextureCache::default();
        let key = ("assets/missing.png".to_string(), ImageProfile::Thumb);
        cache.in_flight.insert(key.clone());
        cache
            .pending_decoded
            .push_back(DecodeResult::Missing { key: key.clone() });
        cache.drain_decoded(&ctx);

        let entry = cache
            .entries
            .get(&key)
            .expect("missing asset should be negatively cached");
        assert!(entry.texture.is_none());
        assert_eq!(entry.checked_epoch, cache.stat_epoch);

        let dir = std::env::temp_dir();
        assert!(cache
            .get_or_load_with_profile(&ctx, &dir, "assets/missing.png", ImageProfile::Thumb)
            .is_none());
        assert!(
            !cache.in_flight.contains(&key),
            "cached Missing entry must not re-enqueue stat/decode before epoch change"
        );
    }
}
