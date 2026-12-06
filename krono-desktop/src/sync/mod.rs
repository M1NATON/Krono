pub mod github;
pub mod history;
pub mod secrets;
pub mod tmdb;
pub mod updater;
pub mod worker;

pub(crate) fn percent_encode_query_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for &b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            other => out.push_str(&format!("%{:02X}", other)),
        }
    }
    out
}
