use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_WPM: u32 = 130;

fn default_wpm() -> u32 {
    DEFAULT_WPM
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotKind {
    #[default]
    ARoll,
    BRoll,
    Sfx,
    OnScreen,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shot {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: ShotKind,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub image_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub duration_sec: u32,
    #[serde(default = "default_true")]
    pub auto_duration: bool,
    #[serde(default)]
    pub shots: Vec<Shot>,
    #[serde(default)]
    pub speech: String,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            duration_sec: 0,
            auto_duration: true,
            shots: Vec::new(),
            speech: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryboardDoc {
    #[serde(default)]
    pub title: String,
    #[serde(default = "default_wpm")]
    pub wpm: u32,
    #[serde(default)]
    pub scenes: Vec<Scene>,
}

impl Default for StoryboardDoc {
    fn default() -> Self {
        Self {
            title: String::new(),
            wpm: DEFAULT_WPM,
            scenes: Vec::new(),
        }
    }
}

impl StoryboardDoc {
    pub fn new(title: &str, is_ru: bool) -> Self {
        let scene_title = if is_ru { "Сцена 1" } else { "Scene 1" };
        Self {
            title: title.trim().to_string(),
            wpm: DEFAULT_WPM,
            scenes: vec![Scene {
                id: "sc_1".to_string(),
                title: scene_title.to_string(),
                duration_sec: 0,
                auto_duration: true,
                shots: vec![Shot {
                    id: "sh_1".to_string(),
                    kind: ShotKind::ARoll,
                    note: String::new(),
                    image_path: None,
                }],
                speech: String::new(),
            }],
        }
    }

    pub fn parse(raw: &str, fallback_title: &str) -> Result<Self, String> {
        let mut doc: Self =
            serde_json::from_str(raw).map_err(|e| format!("invalid storyboard json: {e}"))?;
        if doc.title.trim().is_empty() {
            doc.title = fallback_title.trim().to_string();
        }
        if doc.wpm == 0 {
            doc.wpm = DEFAULT_WPM;
        }
        let mut used_scene_ids: std::collections::HashSet<String> = doc
            .scenes
            .iter()
            .map(|s| s.id.trim())
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect();
        let mut used_shot_ids: std::collections::HashSet<String> = doc
            .scenes
            .iter()
            .flat_map(|s| s.shots.iter().map(|sh| sh.id.trim()))
            .filter(|id| !id.is_empty())
            .map(str::to_string)
            .collect();

        let mut scene_counter = doc.scenes.len();
        let mut shot_counter = 0usize;
        for scene in &mut doc.scenes {
            if scene.id.trim().is_empty() {
                loop {
                    scene_counter += 1;
                    let cand = format!("sc_{scene_counter}");
                    if used_scene_ids.insert(cand.clone()) {
                        scene.id = cand;
                        break;
                    }
                }
            }
            for shot in &mut scene.shots {
                if shot.id.trim().is_empty() {
                    loop {
                        shot_counter += 1;
                        let cand = format!("sh_{shot_counter}");
                        if used_shot_ids.insert(cand.clone()) {
                            shot.id = cand;
                            break;
                        }
                    }
                }
            }
        }
        Ok(doc)
    }

    pub fn serialize_pretty(&self) -> Result<String, String> {
        let mut s =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize storyboard: {e}"))?;
        if s.contains('\r') {
            s = s.replace("\r\n", "\n");
        }
        if !s.ends_with('\n') {
            s.push('\n');
        }
        Ok(s)
    }

    pub fn search_text(&self) -> String {
        let mut parts = Vec::with_capacity(1 + self.scenes.len() * 3);
        if !self.title.trim().is_empty() {
            parts.push(self.title.trim().to_string());
        }
        for sc in &self.scenes {
            if !sc.title.trim().is_empty() {
                parts.push(sc.title.trim().to_string());
            }
            for sh in &sc.shots {
                if !sh.note.trim().is_empty() {
                    parts.push(sh.note.trim().to_string());
                }
            }
            if !sc.speech.trim().is_empty() {
                parts.push(sc.speech.trim().to_string());
            }
        }
        parts.join("\n")
    }

    pub fn next_scene_id(&self) -> String {
        let existing: Vec<&str> = self.scenes.iter().map(|s| s.id.as_str()).collect();
        next_id("sc", &existing)
    }

    pub fn next_shot_id(&self) -> String {
        let existing: Vec<&str> = self
            .scenes
            .iter()
            .flat_map(|s| s.shots.iter().map(|sh| sh.id.as_str()))
            .collect();
        next_id("sh", &existing)
    }
}

pub fn next_id(prefix: &str, existing: &[&str]) -> String {
    let mut n = existing.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !existing.contains(&cand.as_str()) {
            return cand;
        }
        n += 1;
    }
}

/// Estimates spoken duration in seconds from word count; falls back to `DEFAULT_WPM` when `wpm == 0`.
pub fn estimate_duration_sec(speech: &str, wpm: u32) -> u32 {
    let words = speech.split_whitespace().count() as u64;
    if words == 0 {
        return 0;
    }
    let rate = u64::from(if wpm == 0 { DEFAULT_WPM } else { wpm });
    (words * 60).div_ceil(rate).max(1) as u32
}

pub fn effective_scene_duration(scene: &Scene, wpm: u32) -> u32 {
    if scene.auto_duration {
        estimate_duration_sec(&scene.speech, wpm)
    } else {
        scene.duration_sec
    }
}

pub fn compute_timecodes(doc: &StoryboardDoc) -> Vec<(u32, u32)> {
    let mut out = Vec::with_capacity(doc.scenes.len());
    let mut cursor = 0u32;
    for sc in &doc.scenes {
        let dur = effective_scene_duration(sc, doc.wpm);
        let end = cursor.saturating_add(dur);
        out.push((cursor, end));
        cursor = end;
    }
    out
}

pub fn total_duration_sec(doc: &StoryboardDoc) -> u32 {
    doc.scenes
        .iter()
        .map(|sc| effective_scene_duration(sc, doc.wpm))
        .fold(0u32, u32::saturating_add)
}

pub fn format_duration_mmss(sec: u32) -> String {
    format!("{:02}:{:02}", sec / 60, sec % 60)
}

pub fn format_timecode_compact(sec: u32) -> String {
    format!("{}:{:02}", sec / 60, sec % 60)
}

pub fn dominant_shot_kind(scene: &Scene) -> ShotKind {
    if scene.shots.is_empty() {
        return ShotKind::ARoll;
    }
    let mut counts: BTreeMap<u8, (usize, usize, ShotKind)> = BTreeMap::new();
    for (idx, sh) in scene.shots.iter().enumerate() {
        let key = match sh.kind {
            ShotKind::ARoll => 0,
            ShotKind::BRoll => 1,
            ShotKind::Sfx => 2,
            ShotKind::OnScreen => 3,
        };
        counts
            .entry(key)
            .and_modify(|(c, _, _)| *c += 1)
            .or_insert((1, idx, sh.kind));
    }
    counts
        .into_values()
        .max_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)))
        .map(|(_, _, k)| k)
        .unwrap_or(ShotKind::ARoll)
}

fn shot_kind_tag(kind: ShotKind) -> &'static str {
    match kind {
        ShotKind::ARoll => "A-roll",
        ShotKind::BRoll => "B-roll",
        ShotKind::Sfx => "SFX",
        ShotKind::OnScreen => "On-screen",
    }
}

pub fn export_to_markdown(doc: &StoryboardDoc) -> String {
    let mut out = String::new();
    let title = if doc.title.trim().is_empty() {
        "Untitled Script"
    } else {
        doc.title.trim()
    };
    let total = total_duration_sec(doc);
    out.push_str(&format!("# {title}\n\n"));
    out.push_str(&format!(
        "Total: {} · {} scenes · {} WPM\n\n",
        format_duration_mmss(total),
        doc.scenes.len(),
        if doc.wpm == 0 { DEFAULT_WPM } else { doc.wpm }
    ));

    let timecodes = compute_timecodes(doc);
    for (idx, (sc, (start, end))) in doc.scenes.iter().zip(timecodes).enumerate() {
        let sc_title = if sc.title.trim().is_empty() {
            format!("Scene {}", idx + 1)
        } else {
            sc.title.trim().to_string()
        };
        out.push_str(&format!(
            "## {} – {} · {sc_title}\n\n",
            format_timecode_compact(start),
            format_timecode_compact(end),
        ));
        for sh in &sc.shots {
            let tag = shot_kind_tag(sh.kind);
            let note = sh.note.trim();
            if note.is_empty() {
                out.push_str(&format!("- **[{tag}]**\n"));
            } else {
                out.push_str(&format!("- **[{tag}]** {note}\n"));
            }
        }
        if !sc.shots.is_empty() {
            out.push('\n');
        }
        let speech = sc.speech.trim();
        if !speech.is_empty() {
            out.push_str(speech);
            out.push_str("\n\n");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_duration_handles_empty_cyrillic_latin_and_zero_wpm() {
        assert_eq!(estimate_duration_sec("", 130), 0);
        assert_eq!(estimate_duration_sec("   \n\t ", 130), 0);

        // 13 words at 130 WPM -> 6 seconds
        let ru =
            "Привет это тестовый сценарий для проверки расчёта времени речи по словам сейчас тут";
        assert_eq!(ru.split_whitespace().count(), 13);
        assert_eq!(estimate_duration_sec(ru, 130), 6);

        let en = "Hello this is a sample script line to check word timing calculation now here";
        assert_eq!(en.split_whitespace().count(), 14);
        assert_eq!(estimate_duration_sec(en, 130), 7);

        // wpm == 0 must not panic and must fallback to DEFAULT_WPM (130)
        assert_eq!(estimate_duration_sec(ru, 0), 6);
    }

    #[test]
    fn compute_timecodes_and_total_duration_mix_auto_and_manual() {
        let doc = StoryboardDoc {
            title: "Test".into(),
            wpm: 120, // 2 words per second
            scenes: vec![
                Scene {
                    id: "sc_1".into(),
                    title: "Hook".into(),
                    duration_sec: 99,
                    auto_duration: true,
                    shots: vec![],
                    speech: "one two three four".into(), // 4 words @ 120 wpm = 2s
                },
                Scene {
                    id: "sc_2".into(),
                    title: "Pause".into(),
                    duration_sec: 15,
                    auto_duration: false,
                    shots: vec![],
                    speech: "ignored".into(),
                },
            ],
        };
        assert_eq!(compute_timecodes(&doc), vec![(0, 2), (2, 17)]);
        assert_eq!(total_duration_sec(&doc), 17);
    }

    #[test]
    fn export_to_markdown_includes_timecodes_shots_and_speech() {
        let doc = StoryboardDoc {
            title: "Ролик 1".into(),
            wpm: 120,
            scenes: vec![Scene {
                id: "sc_1".into(),
                title: "Интро".into(),
                duration_sec: 10,
                auto_duration: false,
                shots: vec![
                    Shot {
                        id: "sh_1".into(),
                        kind: ShotKind::ARoll,
                        note: "Ведущий в кадре".into(),
                        image_path: None,
                    },
                    Shot {
                        id: "sh_2".into(),
                        kind: ShotKind::Sfx,
                        note: "Свист".into(),
                        image_path: None,
                    },
                ],
                speech: "Всем привет!".into(),
            }],
        };
        let md = export_to_markdown(&doc);
        assert!(md.contains("# Ролик 1"));
        assert!(md.contains("## 0:00 – 0:10 · Интро"));
        assert!(md.contains("- **[A-roll]** Ведущий в кадре"));
        assert!(md.contains("- **[SFX]** Свист"));
        assert!(md.contains("Всем привет!"));
    }

    #[test]
    fn json_round_trip_and_backward_compatibility() {
        let doc = StoryboardDoc::new("Выпуск 5", true);
        let raw = doc.serialize_pretty().unwrap();
        let parsed = StoryboardDoc::parse(&raw, "fallback").unwrap();
        assert_eq!(parsed, doc);

        // Minimal legacy payload missing optional fields
        let minimal = r#"{
            "scenes": [
                { "title": "Intro" }
            ]
        }"#;
        let compat = StoryboardDoc::parse(minimal, "Fallback Title").unwrap();
        assert_eq!(compat.title, "Fallback Title");
        assert_eq!(compat.wpm, DEFAULT_WPM);
        assert_eq!(compat.scenes.len(), 1);
        assert!(compat.scenes[0].auto_duration);
        assert_eq!(compat.scenes[0].id, "sc_2");
        assert!(compat.scenes[0].shots.is_empty());
        assert!(compat.scenes[0].speech.is_empty());
    }

    #[test]
    fn parse_assigns_unique_scene_and_shot_ids_without_collisions() {
        let raw = r#"{
            "scenes": [
                { "id": "sc_2", "title": "First", "shots": [{ "id": "sh_1", "kind": "a_roll" }, { "kind": "b_roll" }] },
                { "title": "Second", "shots": [{ "kind": "b_roll" }] }
            ]
        }"#;
        let doc = StoryboardDoc::parse(raw, "SB").unwrap();
        let sc_ids: std::collections::HashSet<_> =
            doc.scenes.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(sc_ids.len(), 2, "duplicate scene ids: {:?}", doc.scenes);
        let sh_ids: std::collections::HashSet<_> = doc
            .scenes
            .iter()
            .flat_map(|s| s.shots.iter().map(|sh| sh.id.as_str()))
            .collect();
        assert_eq!(sh_ids.len(), 3, "duplicate shot ids: {:?}", doc.scenes);
    }
}
