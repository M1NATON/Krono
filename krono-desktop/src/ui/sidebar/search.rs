use super::tree::TreeEntry;
use crate::i18n::{strings, Lang};
use crate::ui::components::shortcut_label;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, lerp_color};
use crate::ui::theme::{font_body, font_mono, ThemePalette};
use crate::ui::{PagesKindFilter, ShellAction, SidebarModulesState, UiAction};
use eframe::egui;
use eframe::egui::{pos2, vec2, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};
use krono_core::path::VaultFileKind;

pub(crate) fn render_search_trigger(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    show_shortcut: bool,
    actions: &mut Vec<UiAction>,
) {
    render_search_trigger_with_width(ctx, ui, p, lang, show_shortcut, None, actions);
}

pub(super) fn render_search_trigger_with_width(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    show_shortcut: bool,
    desired_w: Option<f32>,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let search_w = desired_w.unwrap_or_else(|| ui.available_width()).max(60.0);
    let row_h = if show_shortcut { 30.0 } else { 34.0 };
    let (srect, sresp) = ui.allocate_exact_size(vec2(search_w, row_h), Sense::click());
    let s_hov = anim_bool_eased(ctx, sresp.id.with("hov"), sresp.hovered(), 0.11);
    ui.painter().rect_filled(
        srect,
        CornerRadius::same(
            (if show_shortcut { 6.0_f32 } else { 8.0_f32 })
                .round()
                .clamp(0.0, 255.0) as u8,
        ),
        lerp_color(p.bg_elevated, p.bg_hover, s_hov),
    );
    ui.painter().rect_stroke(
        srect,
        CornerRadius::same(
            (if show_shortcut { 6.0_f32 } else { 8.0_f32 })
                .round()
                .clamp(0.0, 255.0) as u8,
        ),
        Stroke::new(
            1.0_f32,
            lerp_color(p.border_hairline, p.border_subtle, s_hov),
        ),
        egui::StrokeKind::Inside,
    );
    let ir = Rect::from_center_size(
        pos2(srect.left() + 13.0, srect.center().y),
        vec2(13.0, 13.0),
    );
    draw_icon(ui.painter(), ir, Icon::Search, p.text_muted);
    let show_sc = show_shortcut && search_w >= 132.0;
    let sc_g = if show_sc {
        Some(
            ui.painter()
                .layout_no_wrap(shortcut_label("K"), font_mono(10.5), p.text_muted),
        )
    } else {
        None
    };
    let sc_reserved = sc_g.as_ref().map_or(8.0, |g| g.size().x + 16.0);
    let mut sjob = egui::text::LayoutJob::single_section(
        s.search_placeholder.to_string(),
        egui::TextFormat {
            font_id: font_body(if show_shortcut { 12.5 } else { 13.5 }),
            color: p.text_muted,
            ..Default::default()
        },
    );
    sjob.wrap = egui::text::TextWrapping {
        max_width: (search_w - 25.0 - sc_reserved).max(16.0),
        max_rows: 1,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let sg = ui.fonts_mut(|f| f.layout_job(sjob));
    ui.painter().galley(
        pos2(srect.left() + 25.0, srect.center().y - sg.size().y * 0.5),
        sg,
        p.text_muted,
    );
    if let Some(sc_g) = sc_g {
        ui.painter().galley(
            pos2(
                srect.right() - 10.0 - sc_g.size().x,
                srect.center().y - sc_g.size().y * 0.5,
            ),
            sc_g,
            p.text_muted,
        );
    }
    if sresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        actions.push(ShellAction::OpenPalette.into());
    }
}

pub(super) fn entry_matches_filter(entry: TreeEntry<'_>, filter: PagesKindFilter) -> bool {
    match filter {
        PagesKindFilter::All => true,
        PagesKindFilter::Notes => matches!(entry, TreeEntry::Note(_)),
        PagesKindFilter::Boards => {
            matches!(entry, TreeEntry::Collection(c) if c.kind == VaultFileKind::Board)
        }
        PagesKindFilter::Tables => {
            matches!(entry, TreeEntry::Collection(c) if c.kind == VaultFileKind::Table)
        }
        PagesKindFilter::Canvases => {
            matches!(entry, TreeEntry::Collection(c) if c.kind == VaultFileKind::Canvas)
        }
    }
}

pub(super) fn is_system_root_folder(top_seg: &str, modules: &SidebarModulesState) -> bool {
    use super::tree::normalize_folder_key;
    let root = normalize_folder_key(top_seg);
    let root = root.as_str();
    if matches!(root, "daily" | "дневник" | "ежедневник") {
        return true;
    }
    if !modules.show_block || root.is_empty() {
        return false;
    }
    if modules.show_media_library
        && matches!(root, "кинотека" | "media" | "media library" | "медиатека")
        || modules.show_storyboard
            && matches!(
                root,
                "сценарии" | "сценарий" | "storyboard" | "storyboards" | "scripts"
            )
    {
        return true;
    }
    if !modules.show_english {
        return false;
    }
    let language = normalize_folder_key(&modules.study_language);
    if language.is_empty() || matches!(language.as_str(), "english" | "английский" | "angliiskii")
    {
        return matches!(root, "английский" | "english" | "angliiskii");
    }
    root == language
        || crate::config::STUDY_LANGUAGE_PRESETS
            .iter()
            .any(|&(id, ru, en)| {
                let aliases = [id, ru, en];
                aliases.iter().any(|alias| {
                    alias.eq_ignore_ascii_case(root) || normalize_folder_key(alias) == root
                }) && aliases
                    .iter()
                    .any(|alias| normalize_folder_key(alias) == language)
            })
}
