use crate::i18n::{strings, Lang, Strings};
use crate::storage::index::VaultTaskRow;
use crate::ui::components::{
    hairline_h, icon_button, secondary_button, styled_text_input, tag_chip,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, with_alpha};
use crate::ui::theme::{
    font_body, font_medium, font_mono, font_semibold, font_serif_bold, ThemePalette,
};
use crate::ui::{LayoutClass, NoteAction, ShellAction, TaskAction, UiAction, ViewMode};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Margin, Rect, Sense,
    Stroke, Ui,
};
use krono_core::{daily::SimpleDate, markdown::TaskPriority, tasks::TaskRecurrence};

use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TasksTab {
    #[default]
    Active,
    Archive,
}

#[derive(Default)]
pub struct TasksViewState {
    pub query: String,
    pub show_no_date: bool,
    pub quick_add_draft: String,
    pub tab: TasksTab,
    pub completed_today_collapsed: bool,
    filter_cache_key: u64,
    cached_filtered_indices: Vec<usize>,
    row_heights: HashMap<(String, usize), f32>,
    last_width_bucket: i32,
}

fn tasks_filter_cache_key(vault_revision: u64, tasks_len: usize, query: &str) -> u64 {
    let mut h: u64 = 14695981039346656037;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
    };
    mix(&vault_revision.to_le_bytes());
    mix(&tasks_len.to_le_bytes());
    mix(query.trim().as_bytes());
    h
}

#[allow(clippy::too_many_arguments)]
pub fn render_tasks_view(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    today: SimpleDate,
    vault_revision: u64,
    tasks: &[VaultTaskRow],
    state: &mut TasksViewState,
) -> Vec<UiAction> {
    let s = strings(lang);
    let mut actions = Vec::new();
    let is_mobile = layout.is_mobile();

    if !is_mobile {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(s.tasks_title)
                    .font(font_serif_bold(24.0))
                    .color(p.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if secondary_button(ui, p, Some(Icon::CalendarDays), s.tasks_carry_over_btn)
                    .clicked()
                {
                    actions.push(TaskAction::CarryOverDailyTasks.into());
                }
                ui.add_space(6.0);
                if secondary_button(ui, p, Some(Icon::Notes), s.weekly_review_btn).clicked() {
                    actions.push(TaskAction::GenerateWeeklyReview.into());
                }
            });
        });
        ui.add_space(12.0);
    }

    // Quick-add bar -> Today's Diary
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let input_w = (ui.available_width() - 96.0).clamp(140.0, 460.0);
        let resp = ui.add(
            egui::TextEdit::singleline(&mut state.quick_add_draft)
                .hint_text(s.tasks_quick_add_placeholder)
                .desired_width(input_w)
                .font(font_body(13.0)),
        );
        let enter_submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let btn_submit = crate::ui::components::primary_button(
            ui,
            p,
            Some(Icon::Plus),
            s.tasks_quick_add_btn,
            false,
        )
        .clicked();
        if (enter_submit || btn_submit) && !state.quick_add_draft.trim().is_empty() {
            let txt = std::mem::take(&mut state.quick_add_draft);
            actions.push(TaskAction::QuickAddDailyTask(txt).into());
        }
    });
    ui.add_space(10.0);

    // Filter toolbar
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        let search_w = if is_mobile {
            ui.available_width()
        } else {
            240.0
        };
        styled_text_input(
            ui,
            p,
            &mut state.query,
            s.search_placeholder,
            false,
            search_w,
        );

        tab_pill(
            ui,
            p,
            s.tasks_tab_active,
            state.tab == TasksTab::Active,
            || {
                state.tab = TasksTab::Active;
            },
        );
        tab_pill(
            ui,
            p,
            s.tasks_tab_archive,
            state.tab == TasksTab::Archive,
            || {
                state.tab = TasksTab::Archive;
            },
        );

        if state.tab == TasksTab::Active {
            filter_toggle_pill(ui, p, s.tasks_show_no_date, &mut state.show_no_date);
        }

        if is_mobile
            && secondary_button(ui, p, Some(Icon::CalendarDays), s.tasks_carry_over_btn).clicked()
        {
            actions.push(TaskAction::CarryOverDailyTasks.into());
        }
    });
    ui.add_space(12.0);

    let width_bucket = (ui.available_width().min(860.0) / 4.0).round() as i32;
    if state.last_width_bucket != width_bucket {
        state.row_heights.clear();
        state.last_width_bucket = width_bucket;
    }

    let filter_key = tasks_filter_cache_key(vault_revision, tasks.len(), &state.query);
    if state.filter_cache_key != filter_key {
        let q_lower = state.query.trim().to_lowercase();
        state.cached_filtered_indices = tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                q_lower.is_empty()
                    || t.clean_text.to_lowercase().contains(&q_lower)
                    || t.note_title.to_lowercase().contains(&q_lower)
                    || t.path.to_lowercase().contains(&q_lower)
                    || t.tags.iter().any(|tg| tg.to_lowercase().contains(&q_lower))
            })
            .map(|(i, _)| i)
            .collect();
        state.filter_cache_key = filter_key;
    }

    if state.tab == TasksTab::Archive {
        let mut by_date: BTreeMap<Option<SimpleDate>, Vec<&VaultTaskRow>> = BTreeMap::new();
        for &idx in &state.cached_filtered_indices {
            let t = &tasks[idx];
            if t.done {
                by_date.entry(t.completed_at).or_default().push(t);
            }
        }
        egui::ScrollArea::vertical()
            .id_salt("tasks_archive_scroll")
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                let content_top = ui.cursor().top();
                let max_w = ui.available_width().min(860.0);
                ui.set_max_width(max_w);
                if by_date.is_empty() {
                    ui.add_space(48.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            egui::RichText::new(s.tasks_archive_empty)
                                .font(font_body(14.0))
                                .color(p.text_muted),
                        );
                    });
                    return;
                }
                let mut groups: Vec<(Option<SimpleDate>, Vec<&VaultTaskRow>)> =
                    by_date.into_iter().collect();
                groups.sort_by(|a, b| match (a.0, b.0) {
                    (Some(da), Some(db)) => db.cmp(&da),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                });
                for (date_opt, mut list) in groups {
                    list.sort_by(|a, b| {
                        a.path
                            .cmp(&b.path)
                            .then_with(|| a.task_idx.cmp(&b.task_idx))
                    });
                    let heading = match date_opt {
                        Some(d) if d == today => format!("{} · {}", s.tasks_today, d.format_iso()),
                        Some(d) => d.format_iso(),
                        None => s.tasks_completed_no_date.to_string(),
                    };
                    render_task_section(
                        ui,
                        p,
                        lang,
                        s,
                        &heading,
                        p.success,
                        &list,
                        today,
                        content_top,
                        viewport,
                        &mut state.row_heights,
                        &mut actions,
                    );
                    ui.add_space(14.0);
                }
            });
        return actions;
    }

    let mut overdue: Vec<&VaultTaskRow> = Vec::new();
    let mut due_today: Vec<&VaultTaskRow> = Vec::new();
    let mut upcoming: Vec<&VaultTaskRow> = Vec::new();
    let mut no_date: Vec<&VaultTaskRow> = Vec::new();
    let mut completed_today: Vec<&VaultTaskRow> = Vec::new();

    for &idx in &state.cached_filtered_indices {
        let t = &tasks[idx];
        if t.done {
            if t.completed_at == Some(today) {
                completed_today.push(t);
            }
            continue;
        }
        match t.due_date {
            Some(d) if d < today => overdue.push(t),
            Some(d) if d == today => due_today.push(t),
            Some(_) => upcoming.push(t),
            None => {
                if state.show_no_date {
                    no_date.push(t);
                }
            }
        }
    }

    let sort_group = |list: &mut Vec<&VaultTaskRow>| {
        list.sort_by(|a, b| {
            a.due_date
                .cmp(&b.due_date)
                .then_with(|| prio_rank(a.priority).cmp(&prio_rank(b.priority)))
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.task_idx.cmp(&b.task_idx))
        });
    };
    sort_group(&mut overdue);
    sort_group(&mut due_today);
    sort_group(&mut upcoming);
    sort_group(&mut no_date);
    sort_group(&mut completed_today);

    egui::ScrollArea::vertical()
        .id_salt("tasks_view_scroll")
        .auto_shrink([false, false])
        .show_viewport(ui, |ui, viewport| {
            let content_top = ui.cursor().top();
            let max_w = ui.available_width().min(860.0);
            ui.set_max_width(max_w);

            let any_visible = !overdue.is_empty()
                || !due_today.is_empty()
                || !upcoming.is_empty()
                || !no_date.is_empty()
                || !completed_today.is_empty();

            if !any_visible {
                ui.add_space(48.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(s.tasks_empty)
                            .font(font_body(14.0))
                            .color(p.text_muted),
                    );
                });
                return;
            }

            if !overdue.is_empty() {
                render_task_section(
                    ui,
                    p,
                    lang,
                    s,
                    s.tasks_overdue,
                    p.danger,
                    &overdue,
                    today,
                    content_top,
                    viewport,
                    &mut state.row_heights,
                    &mut actions,
                );
                ui.add_space(16.0);
            }
            if !due_today.is_empty() {
                render_task_section(
                    ui,
                    p,
                    lang,
                    s,
                    s.tasks_today,
                    p.accent_text,
                    &due_today,
                    today,
                    content_top,
                    viewport,
                    &mut state.row_heights,
                    &mut actions,
                );
                ui.add_space(16.0);
            }
            if !upcoming.is_empty() {
                render_task_section(
                    ui,
                    p,
                    lang,
                    s,
                    s.tasks_upcoming,
                    p.text_secondary,
                    &upcoming,
                    today,
                    content_top,
                    viewport,
                    &mut state.row_heights,
                    &mut actions,
                );
                ui.add_space(16.0);
            }
            if !no_date.is_empty() {
                render_task_section(
                    ui,
                    p,
                    lang,
                    s,
                    s.tasks_no_date,
                    p.text_muted,
                    &no_date,
                    today,
                    content_top,
                    viewport,
                    &mut state.row_heights,
                    &mut actions,
                );
                ui.add_space(16.0);
            }
            if !completed_today.is_empty() {
                let hdr_resp = ui.horizontal(|ui| {
                    let chev = if state.completed_today_collapsed {
                        "▸"
                    } else {
                        "▾"
                    };
                    let lbl = format!("{chev} {}", s.tasks_completed_today);
                    let r = ui.add(
                        egui::Label::new(
                            egui::RichText::new(lbl)
                                .font(font_semibold(14.5))
                                .color(p.success),
                        )
                        .sense(Sense::click()),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(format!("{}", completed_today.len()))
                            .font(font_mono(12.0))
                            .color(p.text_muted),
                    );
                    r
                });
                if hdr_resp
                    .inner
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    state.completed_today_collapsed = !state.completed_today_collapsed;
                }
                if !state.completed_today_collapsed {
                    ui.add_space(8.0);
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border_hairline))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| {
                            render_virtualized_task_rows(
                                ui,
                                p,
                                lang,
                                s,
                                &completed_today,
                                today,
                                content_top,
                                viewport,
                                &mut state.row_heights,
                                &mut actions,
                            );
                        });
                }
            }
        });

    actions
}

fn tab_pill(ui: &mut Ui, p: &ThemePalette, label: &str, active: bool, on_click: impl FnOnce()) {
    let fill = if active { p.accent_soft } else { p.bg_elevated };
    let border = if active { p.accent } else { p.border_hairline };
    let text_col = if active {
        p.accent_text
    } else {
        p.text_secondary
    };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(12.0), text_col);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - g.size().y * 0.5),
        g,
        text_col,
    );
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        on_click();
    }
}

fn prio_rank(p: Option<TaskPriority>) -> u8 {
    match p {
        Some(TaskPriority::High) => 0,
        Some(TaskPriority::Medium) => 1,
        Some(TaskPriority::Low) => 2,
        None => 3,
    }
}

fn filter_toggle_pill(ui: &mut Ui, p: &ThemePalette, label: &str, active: &mut bool) {
    let fill = if *active {
        p.accent_soft
    } else {
        p.bg_elevated
    };
    let border = if *active { p.accent } else { p.border_hairline };
    let text_col = if *active {
        p.accent_text
    } else {
        p.text_secondary
    };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(12.0), text_col);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 28.0), Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(rect.left() + 10.0, rect.center().y - g.size().y * 0.5),
        g,
        text_col,
    );
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        *active = !*active;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_task_section(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    s: &Strings,
    title: &str,
    accent: Color32,
    items: &[&VaultTaskRow],
    today: SimpleDate,
    content_top: f32,
    viewport: Rect,
    row_heights: &mut HashMap<(String, usize), f32>,
    actions: &mut Vec<UiAction>,
) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .font(font_semibold(14.5))
                .color(accent),
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!("{}", items.len()))
                .font(font_mono(12.0))
                .color(p.text_muted),
        );
    });
    ui.add_space(8.0);

    egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0_f32, p.border_hairline))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            render_virtualized_task_rows(
                ui,
                p,
                lang,
                s,
                items,
                today,
                content_top,
                viewport,
                row_heights,
                actions,
            );
        });
}

fn compute_visible_task_slice(
    heights: &[f32],
    vis_top: f32,
    vis_bot: f32,
) -> (usize, usize, f32, f32) {
    let mut y = 0.0_f32;
    let mut first = heights.len();
    let mut last = heights.len();
    let mut before_h = 0.0_f32;
    let mut after_h = 0.0_f32;
    for (idx, &h) in heights.iter().enumerate() {
        let next_y = y + h;
        if first == heights.len() && next_y >= vis_top {
            first = idx;
            before_h = y;
        }
        if first < heights.len() && y > vis_bot {
            last = idx;
            after_h = heights[idx..].iter().sum();
            break;
        }
        y = next_y;
    }
    if first == heights.len() {
        before_h = y;
    }
    (first, last, before_h, after_h)
}

#[allow(clippy::too_many_arguments)]
fn render_virtualized_task_rows(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    s: &Strings,
    items: &[&VaultTaskRow],
    today: SimpleDate,
    content_top: f32,
    viewport: Rect,
    row_heights: &mut HashMap<(String, usize), f32>,
    actions: &mut Vec<UiAction>,
) {
    const DEFAULT_ROW_H: f32 = 52.0;
    if items.len() <= 30 {
        for (idx, task) in items.iter().enumerate() {
            if idx > 0 {
                hairline_h(ui, p);
            }
            let h = render_task_row(ui, p, lang, s, task, today, actions);
            row_heights.insert((task.path.clone(), task.task_idx), h);
        }
        return;
    }

    let spacing_y = ui.spacing().item_spacing.y;
    let heights: Vec<f32> = items
        .iter()
        .enumerate()
        .map(|(idx, t)| {
            let base = row_heights
                .get(&(t.path.clone(), t.task_idx))
                .copied()
                .unwrap_or(DEFAULT_ROW_H);
            base + if idx > 0 { 1.0 + spacing_y * 2.0 } else { 0.0 }
        })
        .collect();

    let section_top = (ui.cursor().top() - content_top).max(0.0);
    let vis_top = (viewport.min.y - section_top - 64.0).max(0.0);
    let vis_bot = (viewport.max.y - section_top + 64.0).max(0.0);
    let (first, last, before_h, after_h) = compute_visible_task_slice(&heights, vis_top, vis_bot);

    if before_h > 0.0 {
        ui.add_space(before_h);
    }
    for (offset, task) in items[first..last].iter().enumerate() {
        if first + offset > 0 {
            hairline_h(ui, p);
        }
        let h = render_task_row(ui, p, lang, s, task, today, actions);
        row_heights.insert((task.path.clone(), task.task_idx), h);
    }
    if after_h > 0.0 {
        ui.add_space(after_h);
    }
}

fn render_task_row(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    s: &Strings,
    task: &VaultTaskRow,
    today: SimpleDate,
    actions: &mut Vec<UiAction>,
) -> f32 {
    let row_id = ui.make_persistent_id(("vault_task_row", &task.path, task.task_idx));
    let row_resp = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;

        // Checkbox
        let (cb_r, cb_resp) = ui.allocate_exact_size(vec2(20.0, 26.0), Sense::click());
        let box_r = Rect::from_center_size(cb_r.center(), vec2(16.0, 16.0));
        let hov = anim_bool_eased(ui.ctx(), row_id.with("cb"), cb_resp.hovered(), 0.10);
        let fill = if task.done {
            p.accent
        } else if hov > 0.01 {
            with_alpha(p.accent_soft, hov)
        } else {
            p.bg_input
        };
        let stroke_col = if task.done { p.accent } else { p.border_subtle };
        ui.painter().rect_filled(box_r, CornerRadius::same(4), fill);
        ui.painter().rect_stroke(
            box_r,
            CornerRadius::same(4),
            Stroke::new(1.2_f32, stroke_col),
            egui::StrokeKind::Inside,
        );
        if task.done {
            draw_icon(
                ui.painter(),
                Rect::from_center_size(box_r.center(), vec2(11.0, 11.0)),
                Icon::Check,
                Color32::WHITE,
            );
        }
        let cb_resp = cb_resp.on_hover_cursor(CursorIcon::PointingHand);
        let cb_resp = if task.done {
            cb_resp.on_hover_text(s.tasks_restore_hint)
        } else {
            cb_resp
        };
        if cb_resp.clicked() {
            actions.push(
                TaskAction::ToggleVaultTask {
                    path: task.path.clone(),
                    task_idx: task.task_idx,
                }
                .into(),
            );
        }

        // Main text + metadata
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_space(4.0);
            let mut rt = egui::RichText::new(if task.clean_text.is_empty() {
                &task.raw_text
            } else {
                &task.clean_text
            })
            .font(font_body(13.5))
            .color(if task.done {
                p.text_muted
            } else {
                p.text_primary
            });
            if task.done {
                rt = rt.strikethrough();
            }
            ui.add(egui::Label::new(rt).wrap());

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);

                if let Some(prio) = task.priority {
                    let (lbl, col) = match prio {
                        TaskPriority::High => ("!high", p.danger),
                        TaskPriority::Medium => ("!med", p.warning),
                        TaskPriority::Low => ("!low", p.text_muted),
                    };
                    mini_pill(ui, with_alpha(col, 0.14), col, lbl);
                }

                if let Some(due) = task.due_date {
                    let (bg, fg) = if !task.done && due < today {
                        (with_alpha(p.danger, 0.15), p.danger)
                    } else if due == today {
                        (p.accent_soft, p.accent_text)
                    } else {
                        (p.bg_hover, p.text_secondary)
                    };
                    mini_pill(ui, bg, fg, &due.format_iso());
                }

                if let Some(rec) = task.recurrence {
                    let lbl = match (lang, rec) {
                        (Lang::Ru, TaskRecurrence::Daily) => "↻ каждый день",
                        (Lang::Ru, TaskRecurrence::Weekly) => "↻ каждую неделю",
                        (Lang::Ru, TaskRecurrence::Monthly) => "↻ каждый месяц",
                        (Lang::En, TaskRecurrence::Daily) => "↻ daily",
                        (Lang::En, TaskRecurrence::Weekly) => "↻ weekly",
                        (Lang::En, TaskRecurrence::Monthly) => "↻ monthly",
                    };
                    mini_pill(ui, p.bg_hover, p.text_secondary, lbl);
                }

                for tag in task.tags.iter().take(3) {
                    let _ = tag_chip(ui, p, tag, false);
                }

                // Source note button
                let note_lbl = format!("↗ {}", task.note_title);
                let g = ui
                    .painter()
                    .layout_no_wrap(note_lbl, font_medium(11.5), p.text_muted);
                let (nr, nresp) =
                    ui.allocate_exact_size(vec2(g.size().x + 8.0, 18.0), Sense::click());
                ui.painter().galley(
                    pos2(nr.left() + 4.0, nr.center().y - g.size().y * 0.5),
                    g,
                    if nresp.hovered() {
                        p.accent_text
                    } else {
                        p.text_muted
                    },
                );
                if nresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    actions.push(NoteAction::OpenNote(task.path.clone()).into());
                    actions.push(ShellAction::SetViewMode(ViewMode::Editor).into());
                }
            });
            ui.add_space(4.0);
        });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, p, Icon::FilePlus, s.tasks_convert_to_note, false).clicked() {
                actions.push(
                    TaskAction::ConvertTaskToNote {
                        source_path: task.path.clone(),
                        task_idx: task.task_idx,
                    }
                    .into(),
                );
            }
        });
    });
    row_resp.response.rect.height()
}

fn mini_pill(ui: &mut Ui, bg: Color32, fg: Color32, text: &str) {
    let g = ui
        .painter()
        .layout_no_wrap(text.to_string(), font_mono(11.0), fg);
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 18.0), Sense::hover());
    ui.painter().rect_filled(r, CornerRadius::same(5), bg);
    ui.painter()
        .galley(pos2(r.left() + 6.0, r.center().y - g.size().y * 0.5), g, fg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_visible_task_slice_handles_variable_row_heights() {
        let heights = vec![44.0, 90.0, 50.0, 80.0, 44.0];
        let (first, last, before_h, after_h) = compute_visible_task_slice(&heights, 50.0, 180.0);
        assert_eq!(first, 1);
        assert_eq!(last, 3);
        assert_eq!(before_h, 44.0);
        assert_eq!(after_h, 124.0);
    }
}
