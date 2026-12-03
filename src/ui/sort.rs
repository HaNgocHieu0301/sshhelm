use std::cmp::Ordering;

use crate::domain::Server;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortMode {
    #[default]
    ByAliasAsc,
    ByAliasDesc,
    ByLastSeenDesc,
    ByLastSeenAsc,
}

impl SortMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SortMode::ByAliasAsc => "Alias ↑",
            SortMode::ByAliasDesc => "Alias ↓",
            SortMode::ByLastSeenAsc => "Last SSH ↑",
            SortMode::ByLastSeenDesc => "Last SSH ↓",
        }
    }

    pub fn toggle_field(self) -> Self {
        match self {
            SortMode::ByAliasAsc => SortMode::ByLastSeenAsc,
            SortMode::ByAliasDesc => SortMode::ByLastSeenDesc,
            SortMode::ByLastSeenAsc => SortMode::ByAliasAsc,
            SortMode::ByLastSeenDesc => SortMode::ByAliasDesc,
        }
    }

    pub fn reverse(self) -> Self {
        match self {
            SortMode::ByAliasAsc => SortMode::ByAliasDesc,
            SortMode::ByAliasDesc => SortMode::ByAliasAsc,
            SortMode::ByLastSeenAsc => SortMode::ByLastSeenDesc,
            SortMode::ByLastSeenDesc => SortMode::ByLastSeenAsc,
        }
    }
}

pub fn sort_servers_for_ui(servers: &mut [Server], mode: SortMode) {
    servers.sort_by(|si, sj| {
        let pi = si.pinned_at.is_some();
        let pj = sj.pinned_at.is_some();
        if pi != pj {
            return if pi {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        if pi && pj {
            if si.pinned_at != sj.pinned_at {
                return sj.pinned_at.cmp(&si.pinned_at);
            }
            return si.alias.to_lowercase().cmp(&sj.alias.to_lowercase());
        }

        match mode {
            SortMode::ByLastSeenDesc | SortMode::ByLastSeenAsc => {
                let zi = si.last_seen.is_none();
                let zj = sj.last_seen.is_none();
                if zi != zj {
                    return if !zi {
                        Ordering::Less
                    } else {
                        Ordering::Greater
                    };
                }
                if !zi && !zj && si.last_seen != sj.last_seen {
                    return if mode == SortMode::ByLastSeenDesc {
                        sj.last_seen.cmp(&si.last_seen)
                    } else {
                        si.last_seen.cmp(&sj.last_seen)
                    };
                }
                si.alias.to_lowercase().cmp(&sj.alias.to_lowercase())
            }
            SortMode::ByAliasAsc => si.alias.to_lowercase().cmp(&sj.alias.to_lowercase()),
            SortMode::ByAliasDesc => {
                let ai = si.alias.to_lowercase();
                let aj = sj.alias.to_lowercase();
                if ai != aj {
                    aj.cmp(&ai)
                } else {
                    Ordering::Equal
                }
            }
        }
    });
}
