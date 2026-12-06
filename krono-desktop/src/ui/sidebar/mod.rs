mod contents;
mod folder;
mod pages;
mod rows;
mod search;
mod shell;
mod tags;
pub(crate) mod tree;

pub(crate) use search::render_search_trigger;
pub use shell::render_sidebar;
pub use shell::render_sidebar_drawer;
pub(crate) use tags::render_pages_and_tags_tree;

const SIDEBAR_MIN_W: f32 = 150.0;
const SIDEBAR_MAX_W: f32 = 380.0;

#[cfg(test)]
mod tests;
