pub(super) fn clean_markdown_preview(raw: &str, max_chars: usize) -> String {
    let mut parts = Vec::new();
    for raw_line in raw.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let is_table_sep = trimmed.contains('|')
            && trimmed
                .chars()
                .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'));
        if is_table_sep {
            continue;
        }
        let no_prefix = trimmed
            .trim_start_matches('#')
            .trim_start()
            .trim_start_matches(['-', '*', '>'])
            .trim_start();
        let cleaned = no_prefix
            .replace('|', " · ")
            .replace("**", "")
            .replace("__", "")
            .replace('`', "");
        let collapsed: Vec<&str> = cleaned
            .split_whitespace()
            .filter(|w| *w != "·" || !parts.is_empty())
            .collect();
        let line_str = collapsed.join(" ").trim_matches(['·', ' ']).to_string();
        if !line_str.is_empty() {
            parts.push(line_str);
        }
    }
    let joined = parts.join(" · ");
    let mut out: String = joined.chars().take(max_chars).collect();
    if joined.chars().count() > max_chars {
        out = out.trim_end().to_string();
        out.push('…');
    }
    out
}

pub(super) fn format_epoch_ymd(secs: i64) -> String {
    if secs <= 0 {
        return String::new();
    }
    let z = secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_markdown_preview_strips_tables_headings_and_emphasis() {
        let md = "# Урок 1\n| Word | Meaning |\n| --- | --- |\n| **focus** | `фокус` |\n- Practice daily";
        let got = clean_markdown_preview(md, 140);
        assert!(!got.contains('#'));
        assert!(!got.contains("---"));
        assert!(!got.contains("**"));
        assert!(got.contains("Урок 1"));
        assert!(got.contains("focus"));
        assert!(got.contains("Practice daily"));
    }
}
