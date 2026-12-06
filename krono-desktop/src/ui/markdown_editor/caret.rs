use crate::ui::motion::with_alpha;
use crate::ui::theme::ThemePalette;
use eframe::egui;
use eframe::egui::{vec2, CornerRadius, Pos2, Rect, Ui};
use std::time::Duration;

#[derive(Clone, Copy)]
pub(super) struct SmoothCaretState {
    pub(super) local_pos: Pos2,
    pub(super) height: f32,
    pub(super) target_pos: Pos2,
    pub(super) last_move_t: f64,
    pub(super) initialized: bool,
}

impl Default for SmoothCaretState {
    fn default() -> Self {
        Self {
            local_pos: Pos2::ZERO,
            height: 18.0,
            target_pos: Pos2::ZERO,
            last_move_t: 0.0,
            initialized: false,
        }
    }
}

const CARET_BREATH_STOP_SECS: f64 = 8.0;
const CARET_STATIC_SECS: f64 = 30.0;
const CARET_BLINK_PERIOD_SECS: f64 = 0.53;

pub(super) fn caret_breath_alpha(idle_secs: f64) -> f32 {
    if idle_secs < 0.45 {
        1.0
    } else if idle_secs < CARET_BREATH_STOP_SECS {
        let phase = (idle_secs - 0.45) * std::f64::consts::TAU / 1.15;
        0.22 + 0.78 * (0.5 + 0.5 * phase.cos()) as f32
    } else if idle_secs < CARET_STATIC_SECS {
        let step = ((idle_secs - CARET_BREATH_STOP_SECS) / CARET_BLINK_PERIOD_SECS).floor() as u64;
        if step.is_multiple_of(2) {
            1.0
        } else {
            0.18
        }
    } else {
        1.0
    }
}

pub(super) fn caret_repaint_delay(moving: bool, idle_secs: f64) -> Option<Duration> {
    if moving {
        Some(Duration::ZERO)
    } else if idle_secs < CARET_BREATH_STOP_SECS {
        Some(Duration::from_millis(33))
    } else if idle_secs < CARET_STATIC_SECS {
        Some(Duration::from_millis(530))
    } else {
        None
    }
}

pub(super) fn step_smooth_caret(
    state: &mut SmoothCaretState,
    target_local: Rect,
    now_secs: f64,
    dt: f32,
) -> (Rect, f32, bool) {
    let target_h = target_local.height().max(12.0);
    if !state.initialized {
        state.local_pos = target_local.min;
        state.height = target_h;
        state.target_pos = target_local.min;
        state.last_move_t = now_secs;
        state.initialized = true;
    } else {
        if (target_local.min - state.target_pos).length_sq() > 0.25 {
            state.target_pos = target_local.min;
            state.last_move_t = now_secs;
            if (target_local.min - state.local_pos).length() > 420.0 {
                state.local_pos = state.local_pos.lerp(target_local.min, 0.65);
            }
        }
        let k = 1.0 - (-24.0_f32 * dt.clamp(0.0005, 0.05)).exp();
        state.local_pos = state.local_pos.lerp(target_local.min, k);
        state.height += (target_h - state.height) * k;
    }
    let moving = (target_local.min - state.local_pos).length_sq() > 0.08
        || (target_h - state.height).abs() > 0.25;
    let alpha = caret_breath_alpha((now_secs - state.last_move_t).max(0.0));
    (
        Rect::from_min_size(state.local_pos, vec2(1.8, state.height)),
        alpha,
        moving,
    )
}

/// Paints a smooth-gliding, breathing pill caret over a focused `TextEdit`.
pub fn paint_smooth_caret(
    ui: &Ui,
    p: &ThemePalette,
    editor_id: egui::Id,
    output: &egui::text_edit::TextEditOutput,
) {
    let caret_id = editor_id.with("smooth_caret");
    let has_focus = output.response.has_focus() || ui.ctx().memory(|m| m.has_focus(editor_id));
    if !has_focus {
        ui.data_mut(|d| d.remove::<SmoothCaretState>(caret_id));
        return;
    }
    let Some(cr) = output.state.cursor.char_range() else {
        return;
    };

    let target_local = output.galley.pos_from_cursor(cr.primary);
    let now_secs = ui.input(|i| i.time);
    let dt = ui.input(|i| i.unstable_dt);

    let mut state = ui
        .data(|d| d.get_temp::<SmoothCaretState>(caret_id))
        .unwrap_or_default();
    let (local_rect, mut alpha, moving) = step_smooth_caret(&mut state, target_local, now_secs, dt);
    ui.data_mut(|d| d.insert_temp(caret_id, state));

    if cr.primary.index != cr.secondary.index {
        alpha *= 0.65;
    }

    let mut caret_rect = local_rect.translate(output.galley_pos.to_vec2());
    if caret_rect.height() > 14.0 {
        caret_rect.min.y += 1.0;
        caret_rect.max.y -= 1.0;
    }

    let clip = ui.clip_rect().intersect(output.response.rect.expand(4.0));
    let painter = ui.painter().with_clip_rect(clip);
    painter.rect_filled(
        caret_rect,
        CornerRadius::same(1),
        with_alpha(p.accent, alpha),
    );

    let idle_secs = (now_secs - state.last_move_t).max(0.0);
    match caret_repaint_delay(moving, idle_secs) {
        Some(d) if d.is_zero() => ui.ctx().request_repaint(),
        Some(d) => ui.ctx().request_repaint_after(d),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_alpha_transitions_across_idle_phases() {
        assert_eq!(caret_breath_alpha(0.0), 1.0);
        assert_eq!(caret_breath_alpha(0.44), 1.0);
        let breath = caret_breath_alpha(1.0);
        assert!((0.22..=1.0).contains(&breath));
        // Blink phase [8s..30s): toggles between 1.0 and 0.18 every 530ms.
        assert_eq!(caret_breath_alpha(8.1), 1.0);
        assert!((caret_breath_alpha(8.6) - 0.18).abs() < f32::EPSILON);
        // Deep idle (>=30s): static solid caret.
        assert_eq!(caret_breath_alpha(30.0), 1.0);
        assert_eq!(caret_breath_alpha(120.0), 1.0);
    }

    #[test]
    fn caret_repaint_delay_throttles_to_zero_in_deep_idle() {
        assert_eq!(caret_repaint_delay(true, 100.0), Some(Duration::ZERO));
        assert_eq!(
            caret_repaint_delay(false, 2.0),
            Some(Duration::from_millis(33))
        );
        assert_eq!(
            caret_repaint_delay(false, 10.0),
            Some(Duration::from_millis(530))
        );
        assert_eq!(caret_repaint_delay(false, 30.0), None);
    }
}
