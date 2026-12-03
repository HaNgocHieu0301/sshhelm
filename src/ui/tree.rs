//! Server tree for the left pane: groups by tag or by config file.
//!
//! Pure logic, no rendering. Rules:
//! - Two parallel views, toggled with `v`: by tag (default) and by file.
//! - **Pinned** is always the first group, in both views; pinned hosts also stay
//!   in their normal groups.
//! - By tag: a host appears in every tag group it has; hosts without tags go to
//!   **Untagged**, always last. Tag groups are sorted case-insensitively.
//! - By file: each host appears exactly once, under the file holding its `Host`
//!   block. Files keep load order (main config first). Read-only files are marked;
//!   unreadable include files are listed with their error even when empty.
//! - While searching, every group is expanded and groups without matches are hidden.
//! - Hosts keep the order of the (already sorted) server list inside each group.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::domain::{ConfigFileInfo, Server};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    #[default]
    Tag,
    File,
}

impl ViewMode {
    pub fn toggle(self) -> Self {
        match self {
            ViewMode::Tag => ViewMode::File,
            ViewMode::File => ViewMode::Tag,
        }
    }

    /// `by tag` / `by file`, as shown in the pane title.
    pub fn label(self) -> &'static str {
        match self {
            ViewMode::Tag => "by tag",
            ViewMode::File => "by file",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum GroupKey {
    Pinned,
    Tag(String),
    Untagged,
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub key: GroupKey,
    pub label: String,
    /// Indices into the server list.
    pub hosts: Vec<usize>,
    pub read_only: bool,
    /// Load error of a file group.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// Index into [`Tree::groups`].
    Group(usize),
    Host {
        group: usize,
        server: usize,
    },
}

impl Row {
    pub fn group(self) -> usize {
        match self {
            Row::Group(g) | Row::Host { group: g, .. } => g,
        }
    }
}

/// Builds the groups of one view. `files` is the load order from the repository.
pub fn build_groups(
    servers: &[Server],
    mode: ViewMode,
    files: &[ConfigFileInfo],
    home: Option<&Path>,
) -> Vec<Group> {
    let mut groups = Vec::new();
    let pinned: Vec<usize> = (0..servers.len())
        .filter(|&i| servers[i].pinned_at.is_some())
        .collect();
    if !pinned.is_empty() {
        groups.push(Group {
            key: GroupKey::Pinned,
            label: "★ Pinned".to_string(),
            hosts: pinned,
            read_only: false,
            error: None,
        });
    }
    match mode {
        ViewMode::Tag => groups.extend(tag_groups(servers)),
        ViewMode::File => groups.extend(file_groups(servers, files, home)),
    }
    groups
}

fn tag_groups(servers: &[Server]) -> Vec<Group> {
    let mut tags: Vec<&str> = Vec::new();
    for s in servers {
        for t in &s.tags {
            if !tags.contains(&t.as_str()) {
                tags.push(t);
            }
        }
    }
    tags.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then(a.cmp(b)));
    let mut groups: Vec<Group> = tags
        .into_iter()
        .map(|t| Group {
            key: GroupKey::Tag(t.to_string()),
            label: t.to_string(),
            hosts: (0..servers.len())
                .filter(|&i| servers[i].tags.iter().any(|x| x == t))
                .collect(),
            read_only: false,
            error: None,
        })
        .collect();
    let untagged: Vec<usize> = (0..servers.len())
        .filter(|&i| servers[i].tags.is_empty())
        .collect();
    if !untagged.is_empty() {
        groups.push(Group {
            key: GroupKey::Untagged,
            label: "Untagged".to_string(),
            hosts: untagged,
            read_only: false,
            error: None,
        });
    }
    groups
}

fn file_groups(servers: &[Server], files: &[ConfigFileInfo], home: Option<&Path>) -> Vec<Group> {
    let main = files.first().map(|f| f.path.as_path());
    let mut order: Vec<ConfigFileInfo> = Vec::new();
    for f in files {
        if !order.iter().any(|o| o.path == f.path) {
            order.push(f.clone());
        }
    }
    for s in servers {
        if !order.iter().any(|o| o.path == s.source.file) {
            order.push(ConfigFileInfo {
                path: s.source.file.clone(),
                read_only: s.source.read_only,
                error: None,
            });
        }
    }
    order
        .into_iter()
        .filter_map(|f| {
            let hosts: Vec<usize> = (0..servers.len())
                .filter(|&i| servers[i].source.file == f.path)
                .collect();
            if hosts.is_empty() && f.error.is_none() {
                return None;
            }
            Some(Group {
                label: file_label(&f.path, main, home),
                key: GroupKey::File(f.path),
                hosts,
                read_only: f.read_only,
                error: f.error,
            })
        })
        .collect()
}

/// Main config as `~/.ssh/config`; files under `~/.ssh` relative to it
/// (`conf.d/prod.conf`); others with `~` for home.
pub fn file_label(path: &Path, main: Option<&Path>, home: Option<&Path>) -> String {
    if path.as_os_str().is_empty() {
        return "(unknown file)".to_string();
    }
    let is_main = match main {
        Some(m) => m == path,
        None => home.is_some_and(|h| path == h.join(".ssh").join("config")),
    };
    if !is_main && let Some(rel) = home.and_then(|h| path.strip_prefix(h.join(".ssh")).ok()) {
        return rel.display().to_string();
    }
    match home.and_then(|h| path.strip_prefix(h).ok()) {
        Some(rel) => format!("~/{}", rel.display()),
        None => path.display().to_string(),
    }
}

/// Groups plus the flattened rows currently visible.
#[derive(Debug, Default)]
pub struct Tree {
    pub mode: ViewMode,
    pub groups: Vec<Group>,
    pub rows: Vec<Row>,
    /// True when the last rebuild was for an active search.
    pub searching: bool,
    collapsed: HashSet<GroupKey>,
}

impl Tree {
    pub fn rebuild(
        &mut self,
        servers: &[Server],
        files: &[ConfigFileInfo],
        home: Option<&Path>,
        searching: bool,
    ) {
        self.searching = searching;
        self.groups = build_groups(servers, self.mode, files, home);
        if searching {
            self.groups.retain(|g| !g.hosts.is_empty());
        }
        self.rows.clear();
        for (gi, g) in self.groups.iter().enumerate() {
            self.rows.push(Row::Group(gi));
            if self.is_expanded(gi) {
                self.rows.extend(g.hosts.iter().map(|&s| Row::Host {
                    group: gi,
                    server: s,
                }));
            }
        }
    }

    /// Searching forces every group open.
    pub fn is_expanded(&self, group: usize) -> bool {
        self.searching
            || self
                .groups
                .get(group)
                .is_some_and(|g| !self.collapsed.contains(&g.key))
    }

    /// Collapses or expands a group; takes effect on the next rebuild.
    pub fn set_expanded(&mut self, group: usize, expanded: bool) {
        if let Some(g) = self.groups.get(group) {
            if expanded {
                self.collapsed.remove(&g.key);
            } else {
                self.collapsed.insert(g.key.clone());
            }
        }
    }

    pub fn row_of_group(&self, group: usize) -> Option<usize> {
        self.rows.iter().position(|r| *r == Row::Group(group))
    }

    pub fn first_host_row(&self) -> Option<usize> {
        self.rows.iter().position(|r| matches!(r, Row::Host { .. }))
    }

    /// Row showing `server` inside the group with `key`, else anywhere.
    pub fn find_host_row(&self, key: Option<&GroupKey>, server: usize) -> Option<usize> {
        let in_group = key.and_then(|k| {
            self.rows.iter().position(|r| match r {
                Row::Host { group, server: s } => *s == server && &self.groups[*group].key == k,
                Row::Group(_) => false,
            })
        });
        in_group.or_else(|| {
            self.rows
                .iter()
                .position(|r| matches!(r, Row::Host { server: s, .. } if *s == server))
        })
    }

    pub fn find_group_row(&self, key: &GroupKey) -> Option<usize> {
        self.groups
            .iter()
            .position(|g| &g.key == key)
            .and_then(|gi| self.row_of_group(gi))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ServerSource;
    use chrono::DateTime;

    fn srv(alias: &str, tags: &[&str], file: &str, pinned: bool) -> Server {
        Server {
            alias: alias.into(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            pinned_at: pinned
                .then(|| DateTime::parse_from_rfc3339("2026-01-01T00:00:00Z").unwrap()),
            source: ServerSource {
                file: PathBuf::from(file),
                line: 1,
                read_only: file != "/h/.ssh/config",
            },
            ..Default::default()
        }
    }

    fn servers() -> Vec<Server> {
        vec![
            srv("bastion", &[], "/h/.ssh/config", true),
            srv("api-1", &["prod", "api"], "/h/.ssh/conf.d/prod.conf", false),
            srv(
                "db-1",
                &["Prod-DB", "prod"],
                "/h/.ssh/conf.d/prod.conf",
                false,
            ),
            srv("dev", &[], "/h/.ssh/config", false),
            srv("orb", &["local"], "/h/.orbstack/ssh/config", false),
        ]
    }

    fn files() -> Vec<ConfigFileInfo> {
        let f = |p: &str, ro, err: Option<&str>| ConfigFileInfo {
            path: PathBuf::from(p),
            read_only: ro,
            error: err.map(str::to_string),
        };
        vec![
            f("/h/.ssh/config", false, None),
            f("/h/.orbstack/ssh/config", true, None),
            f("/h/.ssh/conf.d/prod.conf", true, None),
            f("/h/.ssh/conf.d/empty.conf", true, None),
            f(
                "/h/.ssh/conf.d/locked.conf",
                true,
                Some("Permission denied"),
            ),
        ]
    }

    fn summary(groups: &[Group], s: &[Server]) -> Vec<String> {
        groups
            .iter()
            .map(|g| {
                let hosts: Vec<_> = g.hosts.iter().map(|&i| s[i].alias.as_str()).collect();
                format!("{} [{}]", g.label, hosts.join(","))
            })
            .collect()
    }

    #[test]
    fn tag_view_pinned_first_untagged_last_multi_tag_everywhere() {
        let s = servers();
        let g = build_groups(&s, ViewMode::Tag, &files(), Some(Path::new("/h")));
        assert_eq!(
            summary(&g, &s),
            [
                "★ Pinned [bastion]",
                "api [api-1]",
                "local [orb]",
                "prod [api-1,db-1]",
                "Prod-DB [db-1]",
                "Untagged [bastion,dev]",
            ]
        );
    }

    #[test]
    fn file_view_one_group_per_file_in_load_order() {
        let s = servers();
        let g = build_groups(&s, ViewMode::File, &files(), Some(Path::new("/h")));
        assert_eq!(
            summary(&g, &s),
            [
                "★ Pinned [bastion]",
                "~/.ssh/config [bastion,dev]",
                "~/.orbstack/ssh/config [orb]",
                "conf.d/prod.conf [api-1,db-1]",
                "conf.d/locked.conf []",
            ]
        );
        assert!(!g[1].read_only && g[2].read_only && g[3].read_only);
        assert_eq!(g[4].error.as_deref(), Some("Permission denied"));
        // Every host exactly once outside Pinned.
        let mut seen: Vec<usize> = g[1..].iter().flat_map(|g| g.hosts.clone()).collect();
        seen.sort();
        assert_eq!(seen, [0, 1, 2, 3, 4]);
    }

    #[test]
    fn rows_collapse_and_search_expands_and_hides_empty() {
        let s = servers();
        let home = Some(Path::new("/h"));
        let mut t = Tree {
            mode: ViewMode::File,
            ..Default::default()
        };
        t.rebuild(&s, &files(), home, false);
        assert_eq!(t.rows.len(), 5 + 6);
        let prod = t
            .groups
            .iter()
            .position(|g| g.label == "conf.d/prod.conf")
            .unwrap();
        t.set_expanded(prod, false);
        t.rebuild(&s, &files(), home, false);
        assert_eq!(t.rows.len(), 5 + 4);
        assert!(!t.is_expanded(prod));

        // Search: only matching hosts are passed in; collapsed groups open, empty ones hide.
        let matched: Vec<Server> = s
            .iter()
            .filter(|x| x.alias.contains("1"))
            .cloned()
            .collect();
        t.rebuild(&matched, &files(), home, true);
        let labels: Vec<_> = t.groups.iter().map(|g| g.label.as_str()).collect();
        assert_eq!(labels, ["conf.d/prod.conf"]);
        assert_eq!(t.rows.len(), 3);

        // After the search the collapse state is back.
        t.rebuild(&s, &files(), home, false);
        let prod = t
            .groups
            .iter()
            .position(|g| g.label == "conf.d/prod.conf")
            .unwrap();
        assert!(!t.is_expanded(prod));
    }

    #[test]
    fn selection_helpers() {
        let s = servers();
        let mut t = Tree::default();
        t.rebuild(&s, &files(), Some(Path::new("/h")), false);
        assert_eq!(t.first_host_row(), Some(1));
        let prod = GroupKey::Tag("prod".into());
        let row = t.find_host_row(Some(&prod), 2).unwrap();
        assert_eq!(
            t.rows[row],
            Row::Host {
                group: 3,
                server: 2
            }
        );
        // db-1 is also under Prod-DB; an unknown group falls back to its first row.
        let other = t
            .find_host_row(Some(&GroupKey::Tag("Prod-DB".into())), 2)
            .unwrap();
        assert_eq!(
            t.rows[other],
            Row::Host {
                group: 4,
                server: 2
            }
        );
        let any = t
            .find_host_row(Some(&GroupKey::Tag("nope".into())), 2)
            .unwrap();
        assert_eq!(any, row);
        assert_eq!(
            t.find_group_row(&GroupKey::Untagged),
            Some(t.rows.len() - 3)
        );
    }

    #[test]
    fn labels_and_mode() {
        let home = Some(Path::new("/h"));
        let main = Some(Path::new("/h/.ssh/config"));
        assert_eq!(
            file_label(Path::new("/h/.ssh/config"), main, home),
            "~/.ssh/config"
        );
        assert_eq!(
            file_label(Path::new("/h/.ssh/a/b.conf"), main, home),
            "a/b.conf"
        );
        assert_eq!(file_label(Path::new("/h/x/c"), main, home), "~/x/c");
        assert_eq!(
            file_label(Path::new("/etc/ssh/c"), main, home),
            "/etc/ssh/c"
        );
        assert_eq!(ViewMode::Tag.toggle(), ViewMode::File);
        assert_eq!(ViewMode::default(), ViewMode::Tag);
        assert_eq!(serde_json::to_string(&ViewMode::File).unwrap(), "\"file\"");
    }
}
