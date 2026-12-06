use crate::storage::index::{CollectionMeta, RawLinkEdge, VaultTaskRow};
use crate::storage::vault::CustomTemplateInfo;
use crate::ui::markdown_preview::EmbeddedNoteData;
use krono_core::collection::CollectionDoc;
use krono_core::daily::SimpleDate;
use krono_core::note::NoteMeta;
use std::collections::{HashMap, HashSet};

pub(crate) struct VaultCaches {
    pub(crate) notes: Vec<NoteMeta>,
    pub(crate) collections: Vec<CollectionMeta>,
    pub(crate) vault_tasks: Vec<VaultTaskRow>,
    pub(crate) all_links: Vec<RawLinkEdge>,
    pub(crate) tag_counts: Vec<(String, usize)>,
    pub(crate) cached_link_count: usize,
    pub(crate) resolved_titles: HashSet<String>,
    pub(crate) vault_revision: u64,
    pub(crate) vault_folders: Vec<String>,
    pub(crate) daily_dates: HashSet<SimpleDate>,
    pub(crate) embedded_notes_cache: HashMap<String, (i64, EmbeddedNoteData)>,
    pub(crate) embedded_boards: HashMap<String, CollectionDoc>,
    pub(crate) cached_custom_templates: Option<Vec<CustomTemplateInfo>>,
}

impl Default for VaultCaches {
    fn default() -> Self {
        Self {
            notes: Vec::new(),
            collections: Vec::new(),
            vault_tasks: Vec::new(),
            all_links: Vec::new(),
            tag_counts: Vec::new(),
            cached_link_count: 0,
            resolved_titles: HashSet::new(),
            vault_revision: 1,
            vault_folders: Vec::new(),
            daily_dates: HashSet::new(),
            embedded_notes_cache: HashMap::new(),
            embedded_boards: HashMap::new(),
            cached_custom_templates: None,
        }
    }
}
