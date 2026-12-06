use crate::i18n::Lang;
use crate::sync::github::{apply_headers, build_agent, format_ureq_err, parse_owner_repo};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use krono_core::path::encode_url_path;
use serde::Deserialize;

#[derive(Clone, Debug)]
pub struct FileCommit {
    pub sha: String,
    pub short_sha: String,
    pub message: String,
    pub author: String,
    pub date_iso: String,
}

#[derive(Deserialize)]
struct GhCommitListItem {
    sha: String,
    commit: GhCommitDetail,
}

#[derive(Deserialize)]
struct GhCommitDetail {
    message: String,
    author: Option<GhCommitAuthor>,
}

#[derive(Deserialize)]
struct GhCommitAuthor {
    name: Option<String>,
    date: Option<String>,
}

#[derive(Deserialize)]
struct GhContentsResp {
    content: Option<String>,
    encoding: Option<String>,
}

pub fn fetch_file_commits(
    repo_input: &str,
    token: &str,
    rel_path: &str,
    limit: usize,
    lang: Lang,
) -> Result<Vec<FileCommit>, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err(match lang {
            Lang::Ru => "Укажите GitHub Token в настройках синхронизации.".into(),
            Lang::En => "Configure a GitHub Token in Sync settings.".into(),
        });
    }
    let (owner, repo) = parse_owner_repo(repo_input, lang)?;
    let url = build_commits_url(&owner, &repo, rel_path, limit);

    let agent = build_agent();
    let resp = apply_headers(agent.get(&url), token)
        .call()
        .map_err(|e| format_ureq_err(e, lang))?;

    let items: Vec<GhCommitListItem> = resp.into_json().map_err(|e| match lang {
        Lang::Ru => format!("Ошибка разбора ответа GitHub: {e}"),
        Lang::En => format!("Failed to parse GitHub commits response: {e}"),
    })?;

    Ok(parse_gh_commits(items))
}

fn build_commits_url(owner: &str, repo: &str, rel_path: &str, limit: usize) -> String {
    let encoded_path = super::percent_encode_query_component(rel_path);
    let per_page = limit.clamp(1, 50);
    format!(
        "https://api.github.com/repos/{owner}/{repo}/commits?path={encoded_path}&per_page={per_page}"
    )
}

fn parse_gh_commits(items: Vec<GhCommitListItem>) -> Vec<FileCommit> {
    items
        .into_iter()
        .map(|item| {
            let short_sha = item.sha.chars().take(7).collect();
            let first_line = item
                .commit
                .message
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            let author = item
                .commit
                .author
                .as_ref()
                .and_then(|a| a.name.clone())
                .unwrap_or_default();
            let date_iso = item
                .commit
                .author
                .as_ref()
                .and_then(|a| a.date.clone())
                .unwrap_or_default();
            FileCommit {
                sha: item.sha,
                short_sha,
                message: first_line,
                author,
                date_iso,
            }
        })
        .collect()
}

pub fn fetch_file_at_ref(
    repo_input: &str,
    token: &str,
    rel_path: &str,
    commit_sha: &str,
    lang: Lang,
) -> Result<Vec<u8>, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err(match lang {
            Lang::Ru => "Укажите GitHub Token в настройках синхронизации.".into(),
            Lang::En => "Configure a GitHub Token in Sync settings.".into(),
        });
    }
    let (owner, repo) = parse_owner_repo(repo_input, lang)?;
    let url = build_contents_url(&owner, &repo, rel_path, commit_sha);

    let agent = build_agent();
    let resp = apply_headers(agent.get(&url), token)
        .call()
        .map_err(|e| format_ureq_err(e, lang))?;

    let body: GhContentsResp = resp.into_json().map_err(|e| match lang {
        Lang::Ru => format!("Ошибка разбора содержимого файла GitHub: {e}"),
        Lang::En => format!("Failed to parse GitHub contents response: {e}"),
    })?;

    decode_gh_contents_response(body, lang)
}

fn build_contents_url(owner: &str, repo: &str, rel_path: &str, commit_sha: &str) -> String {
    let encoded_path = encode_url_path(rel_path);
    let encoded_ref = super::percent_encode_query_component(commit_sha);
    format!("https://api.github.com/repos/{owner}/{repo}/contents/{encoded_path}?ref={encoded_ref}")
}

fn decode_gh_contents_response(body: GhContentsResp, lang: Lang) -> Result<Vec<u8>, String> {
    match body.encoding.as_deref() {
        Some("base64") => {}
        Some(enc) => {
            return Err(match lang {
                Lang::Ru => format!("Неподдерживаемая кодировка GitHub: {enc}"),
                Lang::En => format!("Unsupported GitHub encoding: {enc}"),
            });
        }
        None => {
            return Err(match lang {
                Lang::Ru => "Отсутствует кодировка содержимого файла GitHub.".into(),
                Lang::En => "Missing GitHub file content encoding.".into(),
            });
        }
    }

    let raw_b64 = body.content.ok_or_else(|| match lang {
        Lang::Ru => {
            "Содержимое файла GitHub отсутствует (возможно, файл превышает 1 МБ).".to_string()
        }
        Lang::En => "GitHub file content is missing (file may exceed 1 MiB).".to_string(),
    })?;
    let clean_b64 = raw_b64.replace(['\n', '\r'], "");
    BASE64.decode(clean_b64.as_bytes()).map_err(|e| match lang {
        Lang::Ru => format!("Ошибка декодирования base64: {e}"),
        Lang::En => format!("Base64 decode failed: {e}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_gh_contents_rejects_null_content_and_missing_encoding() {
        let null_body: GhContentsResp =
            serde_json::from_str(r#"{"encoding": null, "content": null}"#).unwrap();
        assert!(decode_gh_contents_response(null_body, Lang::En).is_err());

        let none_enc: GhContentsResp =
            serde_json::from_str(r#"{"encoding": "none", "content": ""}"#).unwrap();
        assert!(decode_gh_contents_response(none_enc, Lang::En).is_err());

        let valid: GhContentsResp =
            serde_json::from_str(r#"{"encoding": "base64", "content": "aGVsbG8=\n"}"#).unwrap();
        assert_eq!(
            decode_gh_contents_response(valid, Lang::En).unwrap(),
            b"hello"
        );
    }

    #[test]
    fn fetch_file_commits_validates_token_and_repo() {
        for token in ["", "   \t\n "] {
            let err_ru =
                fetch_file_commits("owner/repo", token, "note.md", 10, Lang::Ru).unwrap_err();
            assert!(!err_ru.is_empty());
            let err_en =
                fetch_file_commits("owner/repo", token, "note.md", 10, Lang::En).unwrap_err();
            assert!(!err_en.is_empty());
        }
        assert!(fetch_file_commits("not-a-repo", "ghp_test", "note.md", 10, Lang::En).is_err());
        assert!(fetch_file_commits("not-a-repo", "ghp_test", "note.md", 10, Lang::Ru).is_err());
    }

    #[test]
    fn fetch_file_at_ref_validates_token_and_repo() {
        for token in ["", "  \n"] {
            assert!(
                fetch_file_at_ref("owner/repo", token, "note.md", "abc1234", Lang::Ru).is_err()
            );
            assert!(
                fetch_file_at_ref("owner/repo", token, "note.md", "abc1234", Lang::En).is_err()
            );
        }
        assert!(fetch_file_at_ref("bad", "ghp_test", "note.md", "abc1234", Lang::En).is_err());
        assert!(fetch_file_at_ref("bad", "ghp_test", "note.md", "abc1234", Lang::Ru).is_err());
    }

    #[test]
    fn build_commits_url_encodes_path_and_clamps_limit() {
        let low = build_commits_url("alice", "vault", "папка/note #1&a=b?c.md", 0);
        assert!(low.ends_with("&per_page=1"));
        assert!(low.starts_with("https://api.github.com/repos/alice/vault/commits?path="));
        assert!(!low.contains(' '));
        assert!(!low.contains('#'));
        assert!(low.contains("%2F"));
        assert!(low.contains("%23"));
        assert!(low.contains("%26"));
        assert!(low.contains("%3F"));

        let high = build_commits_url("alice", "vault", "a.md", 100);
        assert_eq!(
            high,
            "https://api.github.com/repos/alice/vault/commits?path=a.md&per_page=50"
        );

        let mid = build_commits_url("alice", "vault", "a.md", 20);
        assert_eq!(
            mid,
            "https://api.github.com/repos/alice/vault/commits?path=a.md&per_page=20"
        );
    }

    #[test]
    fn build_contents_url_preserves_slashes_and_encodes_ref() {
        let url = build_contents_url("alice", "vault", "папка/my note.md", "feat/a+b#1");
        assert!(url.starts_with("https://api.github.com/repos/alice/vault/contents/"));
        assert!(url.contains("/my%20note.md?ref="));
        assert!(url.ends_with("feat%2Fa%2Bb%231"));
        assert!(!url.contains(' '));
    }

    #[test]
    fn parse_gh_commits_maps_fields_and_handles_missing_author_and_multiline_message() {
        let json = r#"[
            {
                "sha": "1234567890abcdef1234567890abcdef12345678",
                "commit": {
                    "message": "  First line  \n\nSecond line",
                    "author": { "name": "Alice", "date": "2026-12-01T10:00:00Z" }
                }
            },
            {
                "sha": "abc",
                "commit": {
                    "message": "",
                    "author": null
                }
            },
            {
                "sha": "fedcba987",
                "commit": {
                    "message": "Only line",
                    "author": { "name": null, "date": null }
                }
            }
        ]"#;
        let items: Vec<GhCommitListItem> = serde_json::from_str(json).unwrap();
        let commits = parse_gh_commits(items);
        assert_eq!(commits.len(), 3);

        assert_eq!(commits[0].sha, "1234567890abcdef1234567890abcdef12345678");
        assert_eq!(commits[0].short_sha, "1234567");
        assert_eq!(commits[0].message, "First line");
        assert_eq!(commits[0].author, "Alice");
        assert_eq!(commits[0].date_iso, "2026-12-01T10:00:00Z");

        assert_eq!(commits[1].short_sha, "abc");
        assert_eq!(commits[1].message, "");
        assert_eq!(commits[1].author, "");
        assert_eq!(commits[1].date_iso, "");

        assert_eq!(commits[2].short_sha, "fedcba9");
        assert_eq!(commits[2].message, "Only line");
        assert_eq!(commits[2].author, "");
        assert_eq!(commits[2].date_iso, "");
    }

    #[test]
    fn decode_gh_contents_handles_multiline_base64_binary_and_errors() {
        let bin_b64 = BASE64.encode([0x00, 0x7f, 0x80, 0xff]);
        let wrapped = format!("{}\r\n{}\n", &bin_b64[..4], &bin_b64[4..]);
        let valid = GhContentsResp {
            content: Some(wrapped),
            encoding: Some("base64".into()),
        };
        assert_eq!(
            decode_gh_contents_response(valid, Lang::Ru).unwrap(),
            vec![0x00, 0x7f, 0x80, 0xff]
        );

        for lang in [Lang::Ru, Lang::En] {
            let missing_content = GhContentsResp {
                content: None,
                encoding: Some("base64".into()),
            };
            assert!(decode_gh_contents_response(missing_content, lang).is_err());

            let unsupported_enc = GhContentsResp {
                content: Some("abc".into()),
                encoding: Some("utf-8".into()),
            };
            assert!(decode_gh_contents_response(unsupported_enc, lang).is_err());

            let missing_enc = GhContentsResp {
                content: Some("abc".into()),
                encoding: None,
            };
            assert!(decode_gh_contents_response(missing_enc, lang).is_err());

            let bad_b64 = GhContentsResp {
                content: Some("!!!not-base64!!!".into()),
                encoding: Some("base64".into()),
            };
            assert!(decode_gh_contents_response(bad_b64, lang).is_err());
        }
    }
}
