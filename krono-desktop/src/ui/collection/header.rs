use crate::i18n::{strings, Lang};
use crate::ui::collection_gallery::{
    collect_normalized_genres, has_media_columns, pick_random_watchlist_record,
    render_gallery_sort_picker,
};
use crate::ui::components::{
    icon_button, primary_button, secondary_button, segmented_control, styled_text_input, tag_chip,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::{CollectionAction, LayoutClass, UiAction, VaultAction};
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Layout, Margin, PopupCloseBehavior, Rect,
    Sense, Stroke, Ui,
};
use krono_core::{
    collection::{
        CollectionViewKind, ColumnType, DateFilterPreset, FieldValue, SavedCollectionView,
    },
    daily::SimpleDate,
};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{CollectionEditorState, CollectionSort, CollectionSortDir};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_collection_header(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    today: SimpleDate,
    rel_path: &str,
    state: &mut CollectionEditorState,
    actions: &mut Vec<UiAction>,
) {
    if has_media_columns(&state.doc) {
        render_media_collection_header(ui, p, lang, layout, today, rel_path, state, actions);
        return;
    }
    let s = strings(lang);
    let is_mobile = layout.is_mobile();

    ui.horizontal(|ui| {
        let title_id = egui::Id::unique(("krono_collection_title_input", rel_path));
        let title = crate::ui::components::doc_title_display_text(
            ui.ctx(),
            title_id,
            rel_path,
            &state.doc.title,
        );
        let title_font = font_semibold(if is_mobile { 18.0 } else { 22.0 });
        let measure_txt = if title.trim().is_empty() {
            s.untitled_hint
        } else {
            title.as_ref()
        };
        let measured_w = ui
            .painter()
            .layout_no_wrap(measure_txt.to_string(), title_font.clone(), p.text_primary)
            .size()
            .x;
        let edit_w = if is_mobile {
            (ui.available_width() - 120.0).max(110.0)
        } else {
            let max_w = (ui.available_width() * 0.45).clamp(140.0, 360.0);
            (measured_w + 18.0).clamp(96.0, max_w)
        };
        render_collection_title(
            ui,
            p,
            rel_path,
            &mut state.doc.title,
            title_font,
            s.untitled_hint,
            edit_w,
            actions,
        );

        if icon_button(
            ui,
            p,
            if state.doc.pinned {
                Icon::Pin
            } else {
                Icon::PinOff
            },
            s.tooltip_pin,
            state.doc.pinned,
        )
        .clicked()
        {
            actions.push(VaultAction::TogglePin(rel_path.to_string()).into());
        }

        ui.add_space(2.0);
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_hairline))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{} {}",
                        state.doc.records.len(),
                        s.col_items_unit
                    ))
                    .font(font_mono(11.0))
                    .color(p.text_secondary),
                );
            });
    });

    ui.add_space(8.0);
    let has_active_filters = state.date_filter != DateFilterPreset::All
        || state.tag_filter.is_some()
        || state.select_filter.is_some()
        || state.min_number_filter.is_some()
        || state.genre_filter.is_some()
        || !state.filter_query.trim().is_empty();
    let filter_sub_active = state.date_filter != DateFilterPreset::All
        || state.tag_filter.is_some()
        || state.select_filter.is_some()
        || state.min_number_filter.is_some()
        || state.genre_filter.is_some();

    let render_left_toolbar = |ui: &mut Ui, state: &mut CollectionEditorState| {
        let search_w = if is_mobile {
            (ui.available_width() - 150.0).max(110.0)
        } else {
            210.0
        };
        if styled_text_input(
            ui,
            p,
            &mut state.filter_query,
            s.col_search_hint,
            false,
            search_w,
        )
        .changed()
        {
            state.active_saved_view_id = None;
        }

        if smart_filter_pill(
            ui,
            p,
            Some(Icon::Filter),
            s.col_filters_btn,
            state.smart_filter_open || filter_sub_active,
        )
        .clicked()
        {
            state.smart_filter_open = !state.smart_filter_open;
        }

        if has_active_filters
            && smart_filter_pill(ui, p, Some(Icon::Close), s.col_clear_filters, false).clicked()
        {
            state.filter_query.clear();
            state.date_filter = DateFilterPreset::All;
            state.tag_filter = None;
            state.select_filter = None;
            state.min_number_filter = None;
            state.genre_filter = None;
            state.active_saved_view_id = None;
        }
    };

    let render_right_toolbar =
        |ui: &mut Ui, state: &mut CollectionEditorState, actions: &mut Vec<UiAction>| {
            if secondary_button(ui, p, Some(Icon::Plus), s.col_add_field).clicked() {
                state.adding_field_open = true;
                state.new_field_name.clear();
                state.new_field_type = ColumnType::Text;
            }

            let select_cols = state.doc.select_columns();
            if state.active_view == CollectionViewKind::Board && select_cols.len() > 1 {
                let current_gid = state
                    .doc
                    .effective_group_column_id()
                    .unwrap_or("")
                    .to_string();
                let cur_name = select_cols
                    .iter()
                    .find(|c| c.id == current_gid)
                    .map(|c| c.name.as_str())
                    .unwrap_or("");
                let gid_pop = ui.make_persistent_id("group_col_picker");
                let g_btn = secondary_button(
                    ui,
                    p,
                    Some(Icon::ChevronDown),
                    &format!("{}: {}", s.col_group_by, cur_name),
                );
                let mut chosen_gid: Option<String> = None;
                let opts: Vec<(String, String)> = select_cols
                    .iter()
                    .map(|c| (c.id.clone(), c.name.clone()))
                    .collect();
                egui::Popup::from_toggle_button_response(&g_btn)
                    .id(gid_pop)
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        ui.set_min_width(160.0);
                        for (cid, cname) in opts {
                            let sel = cid == current_gid;
                            if crate::ui::components::context_menu_row(
                                ui,
                                p,
                                if sel { Icon::Check } else { Icon::List },
                                &cname,
                                false,
                            )
                            .clicked()
                            {
                                chosen_gid = Some(cid);
                                ui.close();
                            }
                        }
                    });
                if let Some(cid) = chosen_gid {
                    state.doc.group_by_column = Some(cid);
                    actions.push(CollectionAction::MarkCollectionDirty.into());
                }
            }

            // Sort picker for both Board and Table views
            {
                let sort_pop = ui.make_persistent_id("collection_sort_picker");
                let sort_lbl = match &state.sort {
                    None => {
                        if lang == Lang::Ru {
                            "Сортировка".to_string()
                        } else {
                            "Sort".to_string()
                        }
                    }
                    Some(sr) => {
                        let col_name = if sr.column_key == "__title" {
                            s.table_col_name
                        } else {
                            state
                                .doc
                                .columns
                                .iter()
                                .find(|c| c.id == sr.column_key)
                                .map(|c| c.name.as_str())
                                .unwrap_or("")
                        };
                        let arrow = if sr.dir == CollectionSortDir::Asc {
                            "↑"
                        } else {
                            "↓"
                        };
                        format!("{col_name} {arrow}")
                    }
                };
                if let Some(ref mut sr) = state.sort {
                    if icon_button(ui, p, Icon::Close, s.col_clear_filters, false).clicked() {
                        state.sort = None;
                    } else {
                        let dir_lbl = if sr.dir == CollectionSortDir::Asc {
                            "↑"
                        } else {
                            "↓"
                        };
                        if secondary_button(ui, p, None, dir_lbl).clicked() {
                            sr.dir = match sr.dir {
                                CollectionSortDir::Asc => CollectionSortDir::Desc,
                                CollectionSortDir::Desc => CollectionSortDir::Asc,
                            };
                        }
                    }
                }
                let s_btn = secondary_button(ui, p, Some(Icon::ChevronDown), &sort_lbl);
                let mut chosen_sort: Option<Option<String>> = None;
                let cols_list: Vec<(String, String)> = state
                    .doc
                    .columns
                    .iter()
                    .map(|c| (c.id.clone(), c.name.clone()))
                    .collect();
                let cur_key = state.sort.as_ref().map(|sr| sr.column_key.clone());
                egui::Popup::from_toggle_button_response(&s_btn)
                    .id(sort_pop)
                    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                    .show(|ui| {
                        ui.set_min_width(170.0);
                        let manual_lbl = if lang == Lang::Ru {
                            "Ручной порядок"
                        } else {
                            "Manual order"
                        };
                        if crate::ui::components::context_menu_row(
                            ui,
                            p,
                            if cur_key.is_none() {
                                Icon::Check
                            } else {
                                Icon::List
                            },
                            manual_lbl,
                            false,
                        )
                        .clicked()
                        {
                            chosen_sort = Some(None);
                            ui.close();
                        }
                        if crate::ui::components::context_menu_row(
                            ui,
                            p,
                            if cur_key.as_deref() == Some("__title") {
                                Icon::Check
                            } else {
                                Icon::Document
                            },
                            s.table_col_name,
                            false,
                        )
                        .clicked()
                        {
                            chosen_sort = Some(Some("__title".to_string()));
                            ui.close();
                        }
                        for (cid, cname) in cols_list {
                            let sel = cur_key.as_deref() == Some(cid.as_str());
                            if crate::ui::components::context_menu_row(
                                ui,
                                p,
                                if sel { Icon::Check } else { Icon::List },
                                &cname,
                                false,
                            )
                            .clicked()
                            {
                                chosen_sort = Some(Some(cid));
                                ui.close();
                            }
                        }
                    });
                if let Some(pick) = chosen_sort {
                    state.sort = pick.map(|column_key| CollectionSort {
                        column_key,
                        dir: CollectionSortDir::Asc,
                    });
                }
            }
        };

    if !is_mobile && ui.available_width() >= 760.0 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            render_left_toolbar(ui, state);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                render_right_toolbar(ui, state, actions);
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            render_left_toolbar(ui, state);
            render_right_toolbar(ui, state, actions);
        });
    }
    ui.add_space(4.0);

    if !state.doc.saved_views.is_empty() {
        ui.add_space(6.0);
        let views_snap = state.doc.saved_views.clone();
        let mut remove_view_id: Option<String> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            ui.label(
                egui::RichText::new(s.col_saved_views)
                    .font(font_medium(11.5))
                    .color(p.text_muted),
            );
            for sv in &views_snap {
                let is_cur = state.active_saved_view_id.as_deref() == Some(sv.id.as_str());
                let (clicked, del_clicked) = saved_view_chip(ui, p, &sv.name, is_cur);
                if clicked {
                    state.filter_query = sv.query.clone();
                    state.date_filter = sv.date_preset;
                    state.tag_filter = sv.tag.clone();
                    state.select_filter = sv.select_col_id.clone().zip(sv.select_opt_id.clone());
                    state.min_number_filter = sv.min_number_col_id.clone().zip(sv.min_number);
                    state.active_view = sv.view_kind;
                    state.active_saved_view_id = Some(sv.id.clone());
                }
                if del_clicked {
                    remove_view_id = Some(sv.id.clone());
                }
            }
        });
        if let Some(rm_id) = remove_view_id {
            state.doc.saved_views.retain(|v| v.id != rm_id);
            if state.active_saved_view_id.as_deref() == Some(rm_id.as_str()) {
                state.active_saved_view_id = None;
            }
            actions.push(CollectionAction::MarkCollectionDirty.into());
        }
    }

    if state.smart_filter_open {
        ui.add_space(6.0);
        egui::Frame::NONE
            .fill(p.bg_sidebar)
            .stroke(Stroke::new(1.0_f32, p.border_hairline))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;

                    // Date preset row
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                        for (preset, lbl) in [
                            (DateFilterPreset::All, s.col_date_all),
                            (DateFilterPreset::Overdue, s.col_date_overdue),
                            (DateFilterPreset::Today, s.col_date_today),
                            (DateFilterPreset::DueTodayOrOverdue, s.col_date_due_today),
                            (DateFilterPreset::Next7Days, s.col_date_week),
                            (DateFilterPreset::NoDate, s.col_date_none),
                        ] {
                            let active = state.date_filter == preset;
                            if smart_filter_pill(ui, p, None, lbl, active).clicked() {
                                state.date_filter = preset;
                                state.active_saved_view_id = None;
                            }
                        }
                    });

                    // Tags & optional non-group select column filter row
                    let mut tag_freq: std::collections::HashMap<String, usize> =
                        std::collections::HashMap::new();
                    for rec in &state.doc.records {
                        for t in &rec.tags {
                            let tr = t.trim();
                            if !tr.is_empty() {
                                *tag_freq.entry(tr.to_string()).or_insert(0) += 1;
                            }
                        }
                    }
                    let all_tags_vec: Vec<(String, usize)> = tag_freq.into_iter().collect();
                    let group_cid = state
                        .doc
                        .effective_group_column_id()
                        .unwrap_or("")
                        .to_string();
                    let extra_select = state
                        .doc
                        .columns
                        .iter()
                        .find(|c| {
                            c.col_type == ColumnType::Select
                                && c.id != group_cid
                                && !c.options.is_empty()
                        })
                        .cloned();

                    if !all_tags_vec.is_empty() || extra_select.is_some() {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(5.0, 4.0);
                            if !all_tags_vec.is_empty() {
                                ui.add(
                                    egui::TextEdit::singleline(&mut state.tag_search_query)
                                        .hint_text(s.col_tags_filter_placeholder)
                                        .font(font_body(11.5))
                                        .desired_width(110.0),
                                );
                                for sug in krono_core::search::suggest_tags(
                                    &state.tag_search_query,
                                    &all_tags_vec,
                                    24,
                                ) {
                                    let tag = &sug.tag;
                                    let is_sel = state
                                        .tag_filter
                                        .as_deref()
                                        .is_some_and(|t| t.eq_ignore_ascii_case(tag));
                                    let (resp, _) = tag_chip(ui, p, tag, is_sel);
                                    if resp.clicked() {
                                        state.tag_filter =
                                            if is_sel { None } else { Some(tag.clone()) };
                                        state.active_saved_view_id = None;
                                    }
                                }
                            }
                            if let Some(ref sel_col) = extra_select {
                                ui.label(
                                    egui::RichText::new(format!("{}:", sel_col.name))
                                        .font(font_medium(11.0))
                                        .color(p.text_muted),
                                );
                                for opt in &sel_col.options {
                                    let active =
                                        state.select_filter.as_ref().is_some_and(|(cid, oid)| {
                                            cid == &sel_col.id && oid == &opt.id
                                        });
                                    if smart_filter_pill(ui, p, None, &opt.label, active).clicked()
                                    {
                                        state.select_filter = if active {
                                            None
                                        } else {
                                            Some((sel_col.id.clone(), opt.id.clone()))
                                        };
                                        state.active_saved_view_id = None;
                                    }
                                }
                            }
                        });
                    }

                    // Save as SavedView
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        styled_text_input(
                            ui,
                            p,
                            &mut state.new_view_name,
                            s.col_save_view_hint,
                            false,
                            if is_mobile { 150.0 } else { 200.0 },
                        );
                        if primary_button(ui, p, Some(Icon::Plus), s.col_save_view_btn, false)
                            .clicked()
                            && !state.new_view_name.trim().is_empty()
                        {
                            let ts = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .map(|d| d.as_millis())
                                .unwrap_or(0);
                            let vid = format!("sv_{}_{}", ts, state.doc.saved_views.len() + 1);
                            state.doc.saved_views.push(SavedCollectionView {
                                id: vid.clone(),
                                name: state.new_view_name.trim().to_string(),
                                view_kind: state.active_view,
                                query: state.filter_query.clone(),
                                date_preset: state.date_filter,
                                tag: state.tag_filter.clone(),
                                select_col_id: state.select_filter.as_ref().map(|(c, _)| c.clone()),
                                select_opt_id: state.select_filter.as_ref().map(|(_, o)| o.clone()),
                                min_number_col_id: state
                                    .min_number_filter
                                    .as_ref()
                                    .map(|(c, _)| c.clone()),
                                min_number: state.min_number_filter.as_ref().map(|(_, v)| *v),
                            });
                            state.active_saved_view_id = Some(vid);
                            state.new_view_name.clear();
                            actions.push(CollectionAction::MarkCollectionDirty.into());
                        }
                    });
                });
            });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_media_collection_header(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    today: SimpleDate,
    rel_path: &str,
    state: &mut CollectionEditorState,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let is_ru = lang == Lang::Ru;
    let is_mobile = layout.is_mobile();

    let mut has_books = state.media_category_filter.as_deref() == Some("book");
    let mut has_other = state.media_category_filter.as_deref() == Some("other");
    for rec in &state.doc.records {
        let mt = rec
            .values
            .get("media_type")
            .map(FieldValue::as_text)
            .unwrap_or_default()
            .trim()
            .to_lowercase();
        if mt == "book" {
            has_books = true;
        } else if !mt.is_empty() && mt != "movie" && mt != "tv" {
            has_other = true;
        }
    }

    let mut cat_tabs: Vec<(Option<&'static str>, &'static str)> = vec![
        (None, s.media_cat_all),
        (Some("movie"), s.media_cat_movies),
        (Some("tv"), s.media_cat_tv),
    ];
    if has_books {
        cat_tabs.push((Some("book"), s.media_cat_books));
    }
    if has_other {
        cat_tabs.push((Some("other"), s.media_cat_other));
    }

    // Row 1: Title + counter + category tabs (left) | + Add + Pick + View switcher (right)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

        let title_id = egui::Id::unique(("krono_collection_title_input", rel_path));
        let title = crate::ui::components::doc_title_display_text(
            ui.ctx(),
            title_id,
            rel_path,
            &state.doc.title,
        );
        let title_font = font_semibold(if is_mobile { 17.5 } else { 20.0 });
        let measure_txt = if title.trim().is_empty() {
            s.untitled_hint
        } else {
            title.as_ref()
        };
        let measured_w = ui
            .painter()
            .layout_no_wrap(measure_txt.to_string(), title_font.clone(), p.text_primary)
            .size()
            .x;
        let edit_w = (measured_w + 14.0).clamp(80.0, if is_mobile { 180.0 } else { 230.0 });
        render_collection_title(
            ui,
            p,
            rel_path,
            &mut state.doc.title,
            title_font,
            s.untitled_hint,
            edit_w,
            actions,
        );

        if icon_button(
            ui,
            p,
            if state.doc.pinned {
                Icon::Pin
            } else {
                Icon::PinOff
            },
            s.tooltip_pin,
            state.doc.pinned,
        )
        .clicked()
        {
            actions.push(VaultAction::TogglePin(rel_path.to_string()).into());
        }

        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_hairline))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(7, 2))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(state.doc.records.len().to_string())
                        .font(font_mono(11.0))
                        .color(p.text_secondary),
                );
            });

        let mut cur_cat = cat_tabs
            .iter()
            .position(|(id, _)| *id == state.media_category_filter.as_deref())
            .unwrap_or(0);
        let seg_items: Vec<(usize, Option<Icon>, &str)> = cat_tabs
            .iter()
            .enumerate()
            .map(|(i, (_, lbl))| (i, None, *lbl))
            .collect();
        if segmented_control(ui, p, "media_cat_tabs", &mut cur_cat, &seg_items) {
            state.media_category_filter = cat_tabs[cur_cat].0.map(str::to_string);
            state.kb_selected_record_id = None;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;

            if secondary_button(ui, p, Some(Icon::Sparkles), s.media_pick_btn).clicked() {
                if let Some(pick_id) = pick_random_watchlist_record(state, today, is_ru) {
                    state.last_random_pick_id = Some(pick_id.clone());
                    state.editing_record_id = Some(pick_id);
                    state.modal_editing_cover_url = false;
                } else {
                    actions.push(CollectionAction::RequestTmdbRecommendations.into());
                }
            }

            if primary_button(ui, p, Some(Icon::Plus), s.media_add_btn, false).clicked() {
                actions.push(CollectionAction::OpenTmdbSearch.into());
            }
        });
    });

    ui.add_space(8.0);

    // Row 2: Quick status pills (left) | Search + Genre dropdown + Sort dropdown (right)
    let cur_status = state
        .select_filter
        .as_ref()
        .filter(|(c, _)| c == "status")
        .map(|(_, o)| o.clone());
    let has_active_filters = !state.filter_query.trim().is_empty()
        || state.genre_filter.is_some()
        || cur_status.is_some()
        || state.media_category_filter.is_some();

    let render_status_pills = |ui: &mut Ui, state: &mut CollectionEditorState| {
        for (opt_id, lbl) in [
            (None, s.media_status_all),
            (Some("watchlist"), s.media_status_watchlist),
            (Some("watching"), s.media_status_watching),
            (Some("watched"), s.media_status_watched),
        ] {
            let active = cur_status.as_deref() == opt_id;
            if smart_filter_pill(ui, p, None, lbl, active).clicked() {
                state.select_filter = opt_id.map(|o| ("status".to_string(), o.to_string()));
                state.kb_selected_record_id = None;
            }
        }
    };

    let render_right_controls = |ui: &mut Ui, state: &mut CollectionEditorState| {
        if has_active_filters
            && icon_button(ui, p, Icon::Close, s.col_clear_filters, false).clicked()
        {
            state.filter_query.clear();
            state.genre_filter = None;
            state.select_filter = None;
            state.media_category_filter = None;
            state.kb_selected_record_id = None;
        }

        render_gallery_sort_picker(ui, p, lang, state);

        let all_genres = collect_normalized_genres(&state.doc, is_ru);
        if !all_genres.is_empty() {
            let genre_pop = ui.make_persistent_id("media_genre_dropdown");
            let g_lbl = state.genre_filter.as_deref().unwrap_or(s.media_genre_all);
            let g_btn = secondary_button(ui, p, Some(Icon::ChevronDown), g_lbl);
            egui::Popup::from_toggle_button_response(&g_btn)
                .id(genre_pop)
                .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    ui.set_min_width(160.0);
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            if crate::ui::components::context_menu_row(
                                ui,
                                p,
                                if state.genre_filter.is_none() {
                                    Icon::Check
                                } else {
                                    Icon::Filter
                                },
                                s.media_status_all,
                                false,
                            )
                            .clicked()
                            {
                                state.genre_filter = None;
                                ui.close();
                            }
                            for g in all_genres {
                                let sel = state
                                    .genre_filter
                                    .as_deref()
                                    .is_some_and(|f| f.eq_ignore_ascii_case(&g));
                                if crate::ui::components::context_menu_row(
                                    ui,
                                    p,
                                    if sel { Icon::Check } else { Icon::Filter },
                                    &g,
                                    false,
                                )
                                .clicked()
                                {
                                    state.genre_filter = if sel { None } else { Some(g) };
                                    ui.close();
                                }
                            }
                        });
                });
        }

        styled_text_input(
            ui,
            p,
            &mut state.filter_query,
            s.media_search_hint,
            false,
            if is_mobile { 130.0 } else { 170.0 },
        );
    };

    if !is_mobile && ui.available_width() >= 760.0 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            render_status_pills(ui, state);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                render_right_controls(ui, state);
            });
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            render_status_pills(ui, state);
            render_right_controls(ui, state);
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_collection_title(
    ui: &mut Ui,
    p: &ThemePalette,
    rel_path: &str,
    title: &mut String,
    font: egui::FontId,
    hint: &str,
    width: f32,
    actions: &mut Vec<UiAction>,
) {
    let (_, outcome) = crate::ui::components::render_doc_title_input(
        ui,
        p,
        egui::Id::unique(("krono_collection_title_input", rel_path)),
        rel_path,
        title,
        font,
        hint,
        width,
        false,
    );
    if outcome.committed {
        actions.push(CollectionAction::MarkCollectionDirty.into());
        actions.push(CollectionAction::SaveCurrentCollection.into());
    }
}

fn smart_filter_pill(
    ui: &mut Ui,
    p: &ThemePalette,
    icon: Option<Icon>,
    label: &str,
    active: bool,
) -> egui::Response {
    let icon_pad = if icon.is_some() { 18.0 } else { 0.0 };
    let text_col = if active {
        p.accent_text
    } else {
        p.text_secondary
    };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.5), text_col);
    let w = (g.size().x + icon_pad + 16.0).max(32.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 25.0), Sense::click());
    let fill = if active {
        p.accent_soft
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_card
    };
    let border = if active { p.accent } else { p.border_hairline };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    if let Some(ic) = icon {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), vec2(12.0, 12.0)),
            ic,
            text_col,
        );
    }
    ui.painter().galley(
        pos2(
            rect.left() + 8.0 + icon_pad,
            rect.center().y - g.size().y * 0.5,
        ),
        g,
        text_col,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn saved_view_chip(ui: &mut Ui, p: &ThemePalette, name: &str, active: bool) -> (bool, bool) {
    let fg = if active {
        p.accent_text
    } else {
        p.text_primary
    };
    let g = ui
        .painter()
        .layout_no_wrap(name.to_string(), font_medium(11.5), fg);
    let w = g.size().x + 30.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 24.0), Sense::click());
    let del_rect =
        Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(14.0, 14.0));
    let ptr = ui.ctx().pointer_interact_pos();
    let del_hov = resp.hovered() && ptr.is_some_and(|pt| del_rect.contains(pt));
    let fill = if active {
        p.accent_soft
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_card
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, if active { p.accent } else { p.border_hairline }),
        egui::StrokeKind::Inside,
    );
    ui.painter().galley(
        pos2(rect.left() + 8.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    draw_icon(
        ui.painter(),
        Rect::from_center_size(del_rect.center(), vec2(10.0, 10.0)),
        Icon::Close,
        if del_hov { p.danger } else { p.text_muted },
    );
    let clicked = resp.clicked();
    resp.on_hover_cursor(CursorIcon::PointingHand);
    if clicked && del_hov {
        (false, true)
    } else if clicked {
        (true, false)
    } else {
        (false, false)
    }
}
