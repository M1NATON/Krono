use crate::config::{BgArtScope, BgArtSettings};
use crate::i18n::{strings, Lang};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, lerp_color, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::{CreateItemKind, NavTarget, NoteAction, ShellAction, UiAction};
use eframe::egui::{
    self,
    epaint::{Mesh, RectShape, Vertex},
    pos2, vec2, Color32, CornerRadius, CursorIcon, InnerResponse, Margin, Pos2, Rect, Sense, Shape,
    Stroke, TextureId,
};
use std::sync::OnceLock;

const EMPTY_BG_CHRONOS_BYTES: &[u8] = include_bytes!("../../assets/empty_bg_chronos.jpg");
const EMPTY_BG_TEX_KEY: &str = "krono_empty_chronos_bg_tex_v2";
const GLASS_FROST_TEX_KEY: &str = "krono_glass_frost_bg_tex_v2";
const BG_ART_SETTINGS_KEY: &str = "krono_bg_art_settings";

struct DecodedChronosMask {
    full_w: usize,
    full_h: usize,
    full_alpha: Vec<u8>,
    half_w: usize,
    half_h: usize,
    half_alpha: Vec<u8>,
}

static DECODED_MASK: OnceLock<Option<DecodedChronosMask>> = OnceLock::new();

pub fn set_frame_bg_art(ctx: &egui::Context, settings: BgArtSettings) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(BG_ART_SETTINGS_KEY), settings));
}

pub fn get_frame_bg_art(ctx: &egui::Context) -> BgArtSettings {
    ctx.data(|d| d.get_temp::<BgArtSettings>(egui::Id::unique(BG_ART_SETTINGS_KEY)))
        .unwrap_or_default()
}

fn luminance_to_alpha(lum: u8) -> u8 {
    const FLOOR: f32 = 18.0;
    const CEIL: f32 = 235.0;
    let l = lum as f32;
    if l <= FLOOR {
        return 0;
    }
    let norm = ((l - FLOOR) / (CEIL - FLOOR)).clamp(0.0, 1.0);
    let curved = norm.powf(1.15);
    (curved * 255.0).round().clamp(0.0, 255.0) as u8
}

fn decode_chronos_raw_mask(bytes: &[u8]) -> Option<DecodedChronosMask> {
    let img = image::load_from_memory(bytes).ok()?;
    let luma = img.to_luma8();
    let full_w = luma.width() as usize;
    let full_h = luma.height() as usize;
    if full_w == 0 || full_h == 0 {
        return None;
    }
    let full_alpha: Vec<u8> = luma
        .as_raw()
        .iter()
        .map(|&l| luminance_to_alpha(l))
        .collect();
    let half_w = (full_w / 2).max(1);
    let half_h = (full_h / 2).max(1);
    let mut half_alpha = Vec::with_capacity(half_w * half_h);
    for y in 0..half_h {
        let y0 = (y * 2).min(full_h - 1);
        let y1 = (y0 + 1).min(full_h - 1);
        for x in 0..half_w {
            let x0 = (x * 2).min(full_w - 1);
            let x1 = (x0 + 1).min(full_w - 1);
            let sum = full_alpha[y0 * full_w + x0] as u16
                + full_alpha[y0 * full_w + x1] as u16
                + full_alpha[y1 * full_w + x0] as u16
                + full_alpha[y1 * full_w + x1] as u16;
            half_alpha.push((sum / 4) as u8);
        }
    }
    Some(DecodedChronosMask {
        full_w,
        full_h,
        full_alpha,
        half_w,
        half_h,
        half_alpha,
    })
}

fn alpha_to_color_image(w: usize, h: usize, alpha: &[u8]) -> egui::ColorImage {
    let mut rgba = Vec::with_capacity(w * h * 4);
    for &a in alpha {
        rgba.extend_from_slice(&[255, 255, 255, a]);
    }
    egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba)
}

#[cfg(test)]
fn decode_chronos_mask(bytes: &[u8]) -> Option<egui::ColorImage> {
    let m = decode_chronos_raw_mask(bytes)?;
    Some(alpha_to_color_image(m.full_w, m.full_h, &m.full_alpha))
}

fn box_blur_alpha_3pass(src: &[u8], w: usize, h: usize, radius: usize) -> Vec<u8> {
    if radius == 0 || w == 0 || h == 0 || src.len() != w * h {
        return src.to_vec();
    }
    let r = radius as isize;
    let win = (radius * 2 + 1) as u32;
    let mut cur = src.to_vec();
    let mut tmp = vec![0u8; w * h];

    for _ in 0..3 {
        // Horizontal pass
        for y in 0..h {
            let row = y * w;
            let mut sum: u32 = 0;
            for k in -r..=r {
                let x = k.clamp(0, w as isize - 1) as usize;
                sum += cur[row + x] as u32;
            }
            tmp[row] = (sum / win).min(255) as u8;
            for x in 1..w {
                let add_x = (x as isize + r).clamp(0, w as isize - 1) as usize;
                let rem_x = (x as isize - r - 1).clamp(0, w as isize - 1) as usize;
                sum = sum + cur[row + add_x] as u32 - cur[row + rem_x] as u32;
                tmp[row + x] = (sum / win).min(255) as u8;
            }
        }
        // Vertical pass
        for x in 0..w {
            let mut sum: u32 = 0;
            for k in -r..=r {
                let y = k.clamp(0, h as isize - 1) as usize;
                sum += tmp[y * w + x] as u32;
            }
            cur[x] = (sum / win).min(255) as u8;
            for y in 1..h {
                let add_y = (y as isize + r).clamp(0, h as isize - 1) as usize;
                let rem_y = (y as isize - r - 1).clamp(0, h as isize - 1) as usize;
                sum = sum + tmp[add_y * w + x] as u32 - tmp[rem_y * w + x] as u32;
                cur[y * w + x] = (sum / win).min(255) as u8;
            }
        }
    }
    cur
}

fn get_or_load_frosted_glass_bg(
    ctx: &egui::Context,
    blur_radius: f32,
) -> Option<egui::TextureHandle> {
    let r = ((blur_radius.clamp(1.0, 14.0) * 2.5).round() as usize).clamp(3, 28);
    let key = r as u16;
    let id = egui::Id::unique(GLASS_FROST_TEX_KEY);
    if let Some(cached) = ctx.data(|d| d.get_temp::<Vec<(u16, Option<egui::TextureHandle>)>>(id)) {
        if let Some((_, tex)) = cached.iter().find(|(k, _)| *k == key) {
            return tex.clone();
        }
    }

    let mask = DECODED_MASK
        .get_or_init(|| decode_chronos_raw_mask(EMPTY_BG_CHRONOS_BYTES))
        .as_ref()?;
    let blurred = box_blur_alpha_3pass(&mask.half_alpha, mask.half_w, mask.half_h, r);
    let color_img = alpha_to_color_image(mask.half_w, mask.half_h, &blurred);
    let tex = ctx.load_texture(
        "krono_glass_frost_bg",
        color_img,
        egui::TextureOptions::LINEAR,
    );
    let out = Some(tex);
    ctx.data_mut(|d| {
        let mut entries = d
            .get_temp::<Vec<(u16, Option<egui::TextureHandle>)>>(id)
            .unwrap_or_default();
        entries.retain(|(k, _)| *k != key);
        if entries.len() >= 4 {
            entries.remove(0);
        }
        entries.push((key, out.clone()));
        d.insert_temp(id, entries);
    });
    out
}

fn get_or_load_chronos_bg(
    ctx: &egui::Context,
    settings: BgArtSettings,
) -> Option<egui::TextureHandle> {
    let blur_key: u16 = if settings.blur_enabled {
        (settings.blur_radius.clamp(1.0, 14.0) * 2.0).round() as u16
    } else {
        0
    };
    let id = egui::Id::unique(EMPTY_BG_TEX_KEY);
    if let Some(cached) = ctx.data(|d| d.get_temp::<Vec<(u16, Option<egui::TextureHandle>)>>(id)) {
        if let Some((_, tex)) = cached.iter().find(|(k, _)| *k == blur_key) {
            return tex.clone();
        }
    }

    let mask = DECODED_MASK
        .get_or_init(|| decode_chronos_raw_mask(EMPTY_BG_CHRONOS_BYTES))
        .as_ref()?;

    let color_img = if blur_key == 0 {
        alpha_to_color_image(mask.full_w, mask.full_h, &mask.full_alpha)
    } else {
        let r = ((settings.blur_radius * 0.5).round() as usize).clamp(1, 24);
        let blurred = box_blur_alpha_3pass(&mask.half_alpha, mask.half_w, mask.half_h, r);
        alpha_to_color_image(mask.half_w, mask.half_h, &blurred)
    };

    let tex = ctx.load_texture(
        "krono_empty_chronos_bg",
        color_img,
        egui::TextureOptions::LINEAR,
    );
    let out = Some(tex);
    ctx.data_mut(|d| {
        let mut entries = d
            .get_temp::<Vec<(u16, Option<egui::TextureHandle>)>>(id)
            .unwrap_or_default();
        entries.retain(|(k, _)| *k != blur_key);
        if entries.len() >= 4 {
            entries.remove(0);
        }
        entries.push((blur_key, out.clone()));
        d.insert_temp(id, entries);
    });
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassTier {
    Regular,
    Thick,
}

fn rounded_rect_perimeter(rect: Rect, rounding: CornerRadius) -> Vec<Pos2> {
    let max_r = (rect.width().min(rect.height()) * 0.5).max(0.0);
    let r_nw = (rounding.nw as f32).clamp(0.0, max_r);
    let r_ne = (rounding.ne as f32).clamp(0.0, max_r);
    let r_se = (rounding.se as f32).clamp(0.0, max_r);
    let r_sw = (rounding.sw as f32).clamp(0.0, max_r);

    let mut pts = Vec::with_capacity(28);
    let mut push_arc = |center: Pos2, r: f32, a0: f32, a1: f32| {
        if r <= 0.5 {
            pts.push(center);
            return;
        }
        const SEGS: usize = 6;
        for i in 0..=SEGS {
            let t = i as f32 / SEGS as f32;
            let ang = a0 + (a1 - a0) * t;
            pts.push(pos2(center.x + r * ang.cos(), center.y + r * ang.sin()));
        }
    };

    let pi = std::f32::consts::PI;
    let half_pi = std::f32::consts::FRAC_PI_2;
    push_arc(
        pos2(rect.left() + r_nw, rect.top() + r_nw),
        r_nw,
        pi,
        pi + half_pi,
    );
    push_arc(
        pos2(rect.right() - r_ne, rect.top() + r_ne),
        r_ne,
        -half_pi,
        0.0,
    );
    push_arc(
        pos2(rect.right() - r_se, rect.bottom() - r_se),
        r_se,
        0.0,
        half_pi,
    );
    push_arc(
        pos2(rect.left() + r_sw, rect.bottom() - r_sw),
        r_sw,
        half_pi,
        pi,
    );
    pts
}

fn build_rounded_image_mesh(
    rect: Rect,
    rounding: CornerRadius,
    tex_id: TextureId,
    uv_rect: Rect,
    tint: Color32,
) -> Mesh {
    let mut mesh = Mesh::with_texture(tex_id);
    if !rect.is_positive() {
        return mesh;
    }
    let pts = rounded_rect_perimeter(rect, rounding);
    if pts.len() < 3 {
        return mesh;
    }
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    let map_uv = |p: Pos2| -> Pos2 {
        let tx = ((p.x - rect.left()) / w).clamp(0.0, 1.0);
        let ty = ((p.y - rect.top()) / h).clamp(0.0, 1.0);
        pos2(
            uv_rect.left() + tx * uv_rect.width(),
            uv_rect.top() + ty * uv_rect.height(),
        )
    };

    let center = rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: map_uv(center),
        color: tint,
    });
    for &p in &pts {
        mesh.vertices.push(Vertex {
            pos: p,
            uv: map_uv(p),
            color: tint,
        });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + next]);
    }
    mesh
}

fn build_top_sheen_mesh(rect: Rect, rounding: CornerRadius, top_color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    if !rect.is_positive() || top_color.a() == 0 {
        return mesh;
    }
    let h_sheen = (rect.height() * 0.44).clamp(12.0, 96.0).min(rect.height());
    let sheen_rect = Rect::from_min_size(rect.min, vec2(rect.width(), h_sheen));
    let sheen_round = CornerRadius {
        nw: rounding.nw,
        ne: rounding.ne,
        sw: 0,
        se: 0,
    };
    let pts = rounded_rect_perimeter(sheen_rect, sheen_round);
    if pts.len() < 3 {
        return mesh;
    }
    let col_at = |y: f32| -> Color32 {
        let ty = ((y - sheen_rect.top()) / h_sheen.max(1.0)).clamp(0.0, 1.0);
        let k = (1.0 - ty) * (1.0 - ty);
        Color32::from_rgba_unmultiplied(
            top_color.r(),
            top_color.g(),
            top_color.b(),
            ((top_color.a() as f32) * k).round().clamp(0.0, 255.0) as u8,
        )
    };

    let center = sheen_rect.center();
    mesh.vertices.push(Vertex {
        pos: center,
        uv: Pos2::ZERO,
        color: col_at(center.y),
    });
    for &p in &pts {
        mesh.vertices.push(Vertex {
            pos: p,
            uv: Pos2::ZERO,
            color: col_at(p.y),
        });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        let next = (i + 1) % n;
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + next]);
    }
    mesh
}

fn build_horizontal_glint(
    rect: Rect,
    r_left: f32,
    r_right: f32,
    y0: f32,
    y1: f32,
    peak_color: Color32,
) -> Option<Mesh> {
    if !rect.is_positive() || peak_color.a() == 0 {
        return None;
    }
    let x0 = rect.left() + r_left.max(6.0);
    let x1 = rect.right() - r_right.max(6.0);
    let span = x1 - x0;
    if span < 12.0 {
        return None;
    }
    let xs = [x0, x0 + span * 0.22, x0 + span * 0.78, x1];
    let zero_col =
        Color32::from_rgba_unmultiplied(peak_color.r(), peak_color.g(), peak_color.b(), 0);
    let cols = [zero_col, peak_color, peak_color, zero_col];

    let mut mesh = Mesh::default();
    for (x, c) in xs.into_iter().zip(cols) {
        mesh.vertices.push(Vertex {
            pos: pos2(x, y0),
            uv: Pos2::ZERO,
            color: c,
        });
        mesh.vertices.push(Vertex {
            pos: pos2(x, y1),
            uv: Pos2::ZERO,
            color: c,
        });
    }
    for seg in 0..3u32 {
        let b = seg * 2;
        mesh.indices
            .extend_from_slice(&[b, b + 2, b + 3, b, b + 3, b + 1]);
    }
    Some(mesh)
}

fn build_top_specular_glint(
    rect: Rect,
    rounding: CornerRadius,
    peak_color: Color32,
) -> Option<Mesh> {
    let y0 = rect.top() + 0.5;
    build_horizontal_glint(
        rect,
        rounding.nw as f32,
        rounding.ne as f32,
        y0,
        y0 + 1.0,
        peak_color,
    )
}

fn sub_uv_for_rect(screen: Rect, surface: Rect, full_uv: Rect) -> Rect {
    let sw = screen.width().max(1.0);
    let sh = screen.height().max(1.0);
    let u0 = ((surface.left() - screen.left()) / sw).clamp(0.0, 1.0);
    let u1 = ((surface.right() - screen.left()) / sw).clamp(0.0, 1.0);
    let v0 = ((surface.top() - screen.top()) / sh).clamp(0.0, 1.0);
    let v1 = ((surface.bottom() - screen.top()) / sh).clamp(0.0, 1.0);
    Rect::from_min_max(
        pos2(
            (full_uv.left() + u0 * full_uv.width()).clamp(0.0, 1.0),
            (full_uv.top() + v0 * full_uv.height()).clamp(0.0, 1.0),
        ),
        pos2(
            (full_uv.left() + u1 * full_uv.width()).clamp(0.0, 1.0),
            (full_uv.top() + v1 * full_uv.height()).clamp(0.0, 1.0),
        ),
    )
}

fn paint_frosted_screen_layer(
    ui: &egui::Ui,
    p: &ThemePalette,
    rect: Rect,
    settings: BgArtSettings,
    intensity_scale: f32,
) {
    if !settings.enabled || !rect.is_positive() {
        return;
    }
    let Some(tex) = get_or_load_frosted_glass_bg(ui.ctx(), settings.blur_radius) else {
        return;
    };
    let screen = ui.ctx().viewport_rect();
    let full_uv = aspect_fill_uv_biased(tex.size(), screen.size(), 0.5);
    let uv = sub_uv_for_rect(screen, rect, full_uv);
    let frost_alpha = if p.is_dark {
        (settings.opacity * 0.72 * intensity_scale).clamp(0.10, 0.30)
    } else {
        (settings.opacity * 0.25 * intensity_scale).clamp(0.03, 0.10)
    };
    let frost_base = if p.is_dark {
        lerp_color(p.text_secondary, p.accent_text, 0.30)
    } else {
        p.text_muted
    };
    ui.painter().with_clip_rect(rect).image(
        tex.id(),
        rect,
        uv,
        with_alpha(frost_base, frost_alpha),
    );
}

pub fn paint_chrome_glass_overlay(
    ui: &egui::Ui,
    p: &ThemePalette,
    rect: Rect,
    is_horizontal_bar: bool,
) {
    let settings = get_frame_bg_art(ui.ctx());
    if !settings.glass_ui || !rect.is_positive() {
        return;
    }
    let painter = ui.painter().with_clip_rect(rect);

    paint_frosted_screen_layer(ui, p, rect, settings, 1.0);

    let sheen_h = (rect.height() * 0.32).clamp(14.0, 56.0);
    let sheen_rect = Rect::from_min_size(rect.min, vec2(rect.width(), sheen_h));
    let sheen_alpha = if p.is_dark { 0.035 } else { 0.22 };
    painter.add(Shape::mesh(build_top_sheen_mesh(
        sheen_rect,
        CornerRadius::ZERO,
        with_alpha(Color32::WHITE, sheen_alpha),
    )));

    let top_edge_alpha = if p.is_dark { 0.06 } else { 0.45 };
    painter.line_segment(
        [
            pos2(rect.left(), rect.top() + 0.5),
            pos2(rect.right(), rect.top() + 0.5),
        ],
        Stroke::new(1.0_f32, with_alpha(Color32::WHITE, top_edge_alpha)),
    );
    if !is_horizontal_bar {
        let side_alpha = if p.is_dark { 0.05 } else { 0.30 };
        painter.line_segment(
            [
                pos2(rect.right() - 0.5, rect.top()),
                pos2(rect.right() - 0.5, rect.bottom()),
            ],
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, side_alpha)),
        );
    }
}

pub fn glass_frame<R>(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    tier: GlassTier,
    rounding: CornerRadius,
    margin: Margin,
    alpha_mul: f32,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> InnerResponse<R> {
    let settings = get_frame_bg_art(ui.ctx());
    let a = alpha_mul.clamp(0.0, 1.0);
    if !settings.glass_ui {
        let frame = match tier {
            GlassTier::Regular => egui::Frame::NONE
                .fill(with_alpha(p.bg_card, a))
                .stroke(Stroke::new(1.0_f32, with_alpha(p.border_hairline, a)))
                .corner_radius(rounding)
                .inner_margin(margin),
            GlassTier::Thick => {
                let mut sh = p.shadow_floating;
                sh.color = with_alpha(sh.color, a);
                egui::Frame::NONE
                    .fill(with_alpha(p.bg_elevated, a))
                    .stroke(Stroke::new(1.0_f32, with_alpha(p.border_strong, a)))
                    .corner_radius(rounding)
                    .shadow(sh)
                    .inner_margin(margin)
            }
        };
        return frame.show(ui, add_contents);
    }

    let bg_idx = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::NONE
        .inner_margin(margin)
        .show(ui, add_contents);
    let rect = inner.response.rect;
    if !rect.is_positive() || a <= 0.005 {
        return inner;
    }

    let mut shapes: Vec<Shape> = Vec::with_capacity(6);
    if tier == GlassTier::Thick {
        let mut sh = p.shadow_floating;
        sh.color = with_alpha(sh.color, a);
        shapes.push(Shape::Rect(sh.as_shape(rect, rounding)));
    }

    let base_alpha = match (tier, p.is_dark) {
        (GlassTier::Regular, true) => 0.58 * a,
        (GlassTier::Regular, false) => 0.68 * a,
        (GlassTier::Thick, true) => 0.72 * a,
        (GlassTier::Thick, false) => 0.80 * a,
    };
    let base_col = if tier == GlassTier::Thick {
        p.bg_elevated
    } else {
        p.bg_card
    };
    shapes.push(Shape::rect_filled(
        rect,
        rounding,
        with_alpha(base_col, base_alpha),
    ));

    if settings.enabled {
        if let Some(tex) = get_or_load_frosted_glass_bg(ui.ctx(), settings.blur_radius) {
            let screen = ui.ctx().viewport_rect();
            let full_uv = aspect_fill_uv_biased(tex.size(), screen.size(), 0.5);
            let uv = sub_uv_for_rect(screen, rect, full_uv);
            let tint = if p.is_dark {
                with_alpha(
                    lerp_color(p.text_secondary, p.accent_text, 0.32),
                    (settings.opacity * 0.75).clamp(0.10, 0.34) * a,
                )
            } else {
                with_alpha(
                    p.text_muted,
                    (settings.opacity * 0.24).clamp(0.03, 0.11) * a,
                )
            };
            shapes.push(Shape::mesh(build_rounded_image_mesh(
                rect,
                rounding,
                tex.id(),
                uv,
                tint,
            )));
        }
    }

    let sheen_alpha = match (tier, p.is_dark) {
        (GlassTier::Thick, true) => 0.055 * a,
        (GlassTier::Regular, true) => 0.04 * a,
        (GlassTier::Thick, false) => 0.34 * a,
        (GlassTier::Regular, false) => 0.24 * a,
    };
    shapes.push(Shape::mesh(build_top_sheen_mesh(
        rect,
        rounding,
        with_alpha(Color32::WHITE, sheen_alpha),
    )));

    let rim_col = if p.is_dark {
        with_alpha(
            lerp_color(
                p.border_subtle,
                Color32::WHITE,
                if tier == GlassTier::Thick { 0.16 } else { 0.10 },
            ),
            0.85 * a,
        )
    } else {
        with_alpha(lerp_color(p.border_subtle, Color32::WHITE, 0.50), 0.90 * a)
    };
    shapes.push(Shape::Rect(RectShape::stroke(
        rect,
        rounding,
        Stroke::new(1.0_f32, rim_col),
        egui::StrokeKind::Inside,
    )));

    let glint_alpha = match (tier, p.is_dark) {
        (GlassTier::Thick, true) => 0.22 * a,
        (GlassTier::Regular, true) => 0.14 * a,
        (GlassTier::Thick, false) => 0.70 * a,
        (GlassTier::Regular, false) => 0.55 * a,
    };
    if let Some(glint) =
        build_top_specular_glint(rect, rounding, with_alpha(Color32::WHITE, glint_alpha))
    {
        shapes.push(Shape::mesh(glint));
    }

    ui.painter().set(bg_idx, Shape::Vec(shapes));
    inner
}

fn aspect_fill_uv_biased(tex_size: [usize; 2], target: egui::Vec2, x_bias: f32) -> Rect {
    let tw = tex_size[0].max(1) as f32;
    let th = tex_size[1].max(1) as f32;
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

#[cfg(test)]
fn aspect_fill_uv(tex_size: [usize; 2], target: egui::Vec2) -> Rect {
    aspect_fill_uv_biased(tex_size, target, 0.5)
}

fn paint_chronos_layer(
    ui: &egui::Ui,
    p: &ThemePalette,
    rect: Rect,
    settings: BgArtSettings,
    intensity_scale: f32,
    x_bias: f32,
) {
    if !settings.enabled || !rect.is_positive() {
        return;
    }
    let Some(tex) = get_or_load_chronos_bg(ui.ctx(), settings) else {
        return;
    };
    let uv = aspect_fill_uv_biased(tex.size(), rect.size(), x_bias);
    let alpha = if p.is_dark {
        (settings.opacity * intensity_scale).clamp(0.02, 0.75)
    } else {
        (settings.opacity * 0.36 * intensity_scale).clamp(0.015, 0.26)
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

pub fn paint_ambient_bg_if_everywhere(
    ui: &egui::Ui,
    p: &ThemePalette,
    rect: Rect,
    intensity_scale: f32,
) {
    let settings = get_frame_bg_art(ui.ctx());
    if settings.enabled && settings.scope == BgArtScope::Everywhere {
        if settings.glass_ui && rect.is_positive() {
            let scale = intensity_scale.clamp(0.72, 1.0);
            paint_frosted_screen_layer(ui, p, rect, settings, scale);
            let sheen_h = (rect.height() * 0.24).clamp(18.0, 64.0);
            let sheen_rect = Rect::from_min_size(rect.min, vec2(rect.width(), sheen_h));
            let sheen_alpha = if p.is_dark { 0.035 } else { 0.18 };
            ui.painter()
                .with_clip_rect(rect)
                .add(Shape::mesh(build_top_sheen_mesh(
                    sheen_rect,
                    CornerRadius::ZERO,
                    with_alpha(Color32::WHITE, sheen_alpha),
                )));
        } else {
            paint_chronos_layer(ui, p, rect, settings, intensity_scale, 0.5);
        }
    }
}

pub fn paint_sidebar_ambient_bg(ui: &egui::Ui, p: &ThemePalette, rect: Rect) {
    let settings = get_frame_bg_art(ui.ctx());
    if settings.glass_ui {
        // Liquid Glass chrome overlay renders the single frosted layer; skip sharp double-layering.
        return;
    }
    if settings.enabled && settings.scope == BgArtScope::Everywhere {
        paint_chronos_layer(ui, p, rect, settings, 0.62, 0.88);
    }
}

fn paint_empty_background(ui: &egui::Ui, p: &ThemePalette, bg_rect: Rect, menu_rect: Rect) {
    let settings = get_frame_bg_art(ui.ctx());
    if !settings.enabled || !bg_rect.is_positive() {
        return;
    }
    if settings.scope == BgArtScope::EmptyOnly {
        if settings.glass_ui {
            paint_frosted_screen_layer(ui, p, bg_rect, settings, 1.0);
        } else {
            paint_chronos_layer(ui, p, bg_rect, settings, 1.0, 0.5);
        }
    }

    // Soft readability scrim behind the centered menu, blending into p.bg_canvas.
    let painter = ui.painter().with_clip_rect(bg_rect);
    let scrim_layers = [
        (vec2(84.0, 58.0), 56.0, 0.16),
        (vec2(52.0, 36.0), 42.0, 0.22),
        (vec2(24.0, 18.0), 28.0, 0.26),
    ];
    for (expand, radius, alpha) in scrim_layers {
        painter.rect_filled(
            menu_rect.expand2(expand),
            CornerRadius::same((radius as f32).round().clamp(0.0, 255.0) as u8),
            with_alpha(p.bg_canvas, alpha),
        );
    }
}

fn ornate_hairline_h(ui: &mut egui::Ui, p: &ThemePalette) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 9.0), Sense::hover());
    let y = rect.center().y;
    let cx = rect.center().x;
    let r = 3.2;
    let line_col = with_alpha(p.border_subtle, 0.85);
    let diamond_col = with_alpha(p.text_muted, 0.72);

    if rect.width() > r * 4.0 {
        ui.painter().line_segment(
            [pos2(rect.left(), y), pos2(cx - r - 3.0, y)],
            Stroke::new(1.0_f32, line_col),
        );
        ui.painter().line_segment(
            [pos2(cx + r + 3.0, y), pos2(rect.right(), y)],
            Stroke::new(1.0_f32, line_col),
        );
    }
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            pos2(cx, y - r),
            pos2(cx + r, y),
            pos2(cx, y + r),
            pos2(cx - r, y),
        ],
        p.bg_canvas,
        Stroke::new(1.0_f32, diamond_col),
    ));
}

pub struct EmptyRecentEntry {
    pub title: String,
    pub folder_hint: String,
    pub icon: Icon,
    pub target: NavTarget,
}

pub fn render_empty_state(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    recent: &[EmptyRecentEntry],
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let s = strings(lang);
    let avail = ui.available_size();
    let card_w = (avail.x - 32.0).clamp(240.0, 368.0);

    let quick_items: [(Icon, &str, Option<&str>, UiAction); 4] = [
        (
            Icon::Plus,
            s.empty_action_new_note,
            Some("Ctrl+N"),
            ShellAction::OpenCreateModal(Some(CreateItemKind::Note)).into(),
        ),
        (
            Icon::Search,
            s.empty_action_search,
            Some("Ctrl+K"),
            ShellAction::OpenPalette.into(),
        ),
        (
            Icon::CalendarDays,
            s.empty_action_today,
            None,
            NoteAction::OpenTodayNote.into(),
        ),
        (
            Icon::Canvas,
            s.empty_action_canvas,
            None,
            ShellAction::OpenCreateModal(Some(CreateItemKind::Canvas)).into(),
        ),
    ];

    let recent_n = recent.len().min(4);
    let est_h = 64.0
        + (quick_items.len() as f32) * 34.0
        + if recent_n > 0 {
            34.0 + (recent_n as f32) * 30.0
        } else {
            0.0
        };
    let top_pad = ((avail.y - est_h) * 0.42).max(20.0);
    let bg_rect = ui.max_rect();
    let menu_rect = Rect::from_min_size(
        pos2(bg_rect.center().x - card_w * 0.5, bg_rect.top() + top_pad),
        vec2(card_w, est_h + 12.0),
    );
    paint_empty_background(ui, p, bg_rect, menu_rect);

    ui.vertical_centered(|ui| {
        ui.add_space(top_pad);
        ui.allocate_ui_with_layout(
            vec2(card_w, est_h + 24.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                // Muted brand mark [K] Krono
                ui.horizontal(|ui| {
                    let badge_sz = 26.0;
                    let total_w = badge_sz + 8.0 + 48.0;
                    let lead = ((card_w - total_w) * 0.5).max(0.0);
                    ui.add_space(lead);

                    let (b_rect, _) =
                        ui.allocate_exact_size(vec2(badge_sz, badge_sz), Sense::hover());
                    ui.painter().rect_filled(
                        b_rect,
                        CornerRadius::same(7),
                        with_alpha(p.accent_soft, 0.55),
                    );
                    ui.painter().rect_stroke(
                        b_rect,
                        CornerRadius::same(7),
                        Stroke::new(1.0_f32, with_alpha(p.border_subtle, 0.9)),
                        egui::StrokeKind::Inside,
                    );
                    let kg = ui.painter().layout_no_wrap(
                        "K".to_string(),
                        font_semibold(14.0),
                        with_alpha(p.accent_text, 0.85),
                    );
                    ui.painter().galley(
                        pos2(
                            b_rect.center().x - kg.size().x * 0.5,
                            b_rect.center().y - kg.size().y * 0.5,
                        ),
                        kg,
                        with_alpha(p.accent_text, 0.85),
                    );

                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new("Krono")
                            .font(font_semibold(17.5))
                            .color(with_alpha(p.text_secondary, 0.82)),
                    );
                });

                ui.add_space(22.0);

                // Quick actions
                for (idx, (icon, label, hotkey, action)) in quick_items.into_iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(card_w, 32.0), Sense::click());
                    let hov = anim_bool_eased(
                        ui.ctx(),
                        ui.make_persistent_id(("empty_act", idx)),
                        resp.hovered(),
                        0.10,
                    );
                    if hov > 0.01 {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(7),
                            with_alpha(p.bg_hover, hov * 0.88),
                        );
                    }
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(
                            pos2(rect.left() + 16.0, rect.center().y),
                            vec2(14.0, 14.0),
                        ),
                        icon,
                        lerp_color(p.text_muted, p.accent_text, hov),
                    );
                    let fg = lerp_color(p.text_secondary, p.text_primary, hov);
                    let lg = ui
                        .painter()
                        .layout_no_wrap(label.to_string(), font_body(13.0), fg);
                    ui.painter().galley(
                        pos2(rect.left() + 34.0, rect.center().y - lg.size().y * 0.5),
                        lg,
                        fg,
                    );
                    if let Some(hk) = hotkey {
                        let hk_col =
                            lerp_color(with_alpha(p.text_muted, 0.75), p.text_secondary, hov);
                        let hg =
                            ui.painter()
                                .layout_no_wrap(hk.to_string(), font_mono(11.0), hk_col);
                        ui.painter().galley(
                            pos2(
                                rect.right() - 10.0 - hg.size().x,
                                rect.center().y - hg.size().y * 0.5,
                            ),
                            hg,
                            hk_col,
                        );
                    }
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        actions.push(action);
                    }
                    ui.add_space(2.0);
                }

                // Recent items (omitted if empty)
                if !recent.is_empty() {
                    ui.add_space(14.0);
                    ornate_hairline_h(ui, p);
                    ui.add_space(10.0);

                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(s.empty_recent_heading)
                                .font(font_medium(11.0))
                                .color(with_alpha(p.text_muted, 0.85)),
                        );
                    });
                    ui.add_space(4.0);

                    for (idx, item) in recent.iter().take(4).enumerate() {
                        let (rect, resp) =
                            ui.allocate_exact_size(vec2(card_w, 28.0), Sense::click());
                        let hov = anim_bool_eased(
                            ui.ctx(),
                            ui.make_persistent_id(("empty_rec", idx, &item.title)),
                            resp.hovered(),
                            0.10,
                        );
                        if hov > 0.01 {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(6),
                                with_alpha(p.bg_hover, hov * 0.88),
                            );
                        }
                        draw_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                pos2(rect.left() + 16.0, rect.center().y),
                                vec2(13.0, 13.0),
                            ),
                            item.icon,
                            lerp_color(p.text_muted, p.text_secondary, hov),
                        );

                        let hint_w = if item.folder_hint.is_empty() {
                            0.0
                        } else {
                            let hg = ui.painter().layout_no_wrap(
                                item.folder_hint.clone(),
                                font_body(11.0),
                                with_alpha(p.text_muted, 0.75),
                            );
                            let hw = hg.size().x.min(card_w * 0.36);
                            ui.painter().galley(
                                pos2(
                                    rect.right() - 10.0 - hw,
                                    rect.center().y - hg.size().y * 0.5,
                                ),
                                hg,
                                with_alpha(p.text_muted, 0.75),
                            );
                            hw + 14.0
                        };

                        let title_max_w = (card_w - 42.0 - hint_w).max(60.0);
                        let fg = lerp_color(p.text_secondary, p.text_primary, hov);
                        let tg =
                            ui.painter()
                                .layout_no_wrap(item.title.clone(), font_body(12.5), fg);
                        let clip = ui.painter().clip_rect().intersect(Rect::from_min_max(
                            pos2(rect.left() + 34.0, rect.top()),
                            pos2(rect.left() + 34.0 + title_max_w, rect.bottom()),
                        ));
                        ui.painter().with_clip_rect(clip).galley(
                            pos2(rect.left() + 34.0, rect.center().y - tg.size().y * 0.5),
                            tg,
                            fg,
                        );

                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            actions.push(ShellAction::OpenNavTarget(item.target.clone()).into());
                        }
                        ui.add_space(1.0);
                    }
                }
            },
        );
    });

    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luminance_to_alpha_maps_floor_and_ceiling() {
        assert_eq!(luminance_to_alpha(0), 0);
        assert_eq!(luminance_to_alpha(18), 0);
        assert!(luminance_to_alpha(19) <= 2);
        assert_eq!(luminance_to_alpha(235), 255);
        assert_eq!(luminance_to_alpha(255), 255);

        let a1 = luminance_to_alpha(64);
        let a2 = luminance_to_alpha(128);
        let a3 = luminance_to_alpha(192);
        assert!(a1 < a2 && a2 < a3);
    }

    #[test]
    fn aspect_fill_uv_handles_wide_and_tall_boxes() {
        let wide = aspect_fill_uv([1600, 900], vec2(1200.0, 400.0));
        assert!(wide.min.x >= 0.0 && wide.max.x <= 1.0);
        assert!(wide.min.y > 0.0 && wide.max.y < 1.0);

        let tall = aspect_fill_uv([1600, 900], vec2(400.0, 900.0));
        assert!(tall.min.x > 0.0 && tall.max.x < 1.0);
        assert!(tall.min.y >= 0.0 && tall.max.y <= 1.0);

        let zero = aspect_fill_uv([0, 0], vec2(0.0, 0.0));
        assert!(!zero.min.x.is_nan() && !zero.min.y.is_nan());
        assert!(!zero.max.x.is_nan() && !zero.max.y.is_nan());
    }

    #[test]
    fn embedded_chronos_bg_decodes_to_valid_mask() {
        let img = decode_chronos_mask(EMPTY_BG_CHRONOS_BYTES)
            .expect("embedded Chronos engraving should decode");
        assert!(img.size[0] >= 800 && img.size[1] >= 450);
        let has_transparent = img.pixels.iter().any(|c| c.a() == 0);
        let has_visible = img.pixels.iter().any(|c| c.a() > 40);
        assert!(
            has_transparent,
            "mask should keep dark background transparent"
        );
        assert!(has_visible, "mask should contain visible engraving strokes");
    }

    #[test]
    fn box_blur_3pass_softens_impulse_and_preserves_bounds() {
        let w = 15;
        let h = 15;
        let mut src = vec![0u8; w * h];
        src[7 * w + 7] = 255;
        let out = box_blur_alpha_3pass(&src, w, h, 2);
        assert_eq!(out.len(), w * h);
        assert!(out[7 * w + 7] < 255 && out[7 * w + 7] > 0);
        assert!(out[7 * w + 8] > 0);
        assert_eq!(out[0], 0);
    }

    #[test]
    fn rounded_rect_mesh_generates_valid_triangles_and_uvs() {
        let rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(220.0, 120.0));
        let uv_rect = Rect::from_min_max(pos2(0.1, 0.2), pos2(0.8, 0.9));
        let mesh = build_rounded_image_mesh(
            rect,
            CornerRadius::same(12),
            TextureId::default(),
            uv_rect,
            Color32::WHITE,
        );
        assert!(!mesh.vertices.is_empty());
        assert!(!mesh.indices.is_empty());
        assert_eq!(mesh.indices.len() % 3, 0);
        for &idx in &mesh.indices {
            assert!((idx as usize) < mesh.vertices.len());
        }
        for v in &mesh.vertices {
            assert!(v.uv.x >= 0.0 && v.uv.x <= 1.0);
            assert!(v.uv.y >= 0.0 && v.uv.y <= 1.0);
            assert!(!v.pos.x.is_nan() && !v.pos.y.is_nan());
        }
    }

    #[test]
    fn top_specular_glint_skips_tiny_rects_and_builds_for_normal() {
        let tiny = Rect::from_min_size(pos2(0.0, 0.0), vec2(8.0, 20.0));
        assert!(build_top_specular_glint(tiny, CornerRadius::same(6), Color32::WHITE).is_none());

        let normal = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 60.0));
        let mesh = build_top_specular_glint(normal, CornerRadius::same(10), Color32::WHITE)
            .expect("normal rect should produce specular glint mesh");
        assert_eq!(mesh.vertices.len(), 8);
        assert_eq!(mesh.indices.len(), 18);
    }
}
