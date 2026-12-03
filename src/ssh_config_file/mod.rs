pub mod ast;
pub mod backup;
pub mod config_io;
pub mod crud;
pub mod include;
pub mod mapper;
pub mod metadata_manager;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::domain::{ConfigFileInfo, Server};
use crate::ports::{AppResult, ServerRepository};
use crate::ssh_config_file::ast::{Empty, Node, Pattern};
use crate::ssh_config_file::config_io::{load_config, save_config};
use crate::ssh_config_file::crud::{
    config_indent, create_host_from_server_indented, filter_servers, find_host_by_alias_index,
    remove_host_by_alias, server_exists, update_host_nodes,
};
use crate::ssh_config_file::include::{ResolvedConfig, resolve};
use crate::ssh_config_file::mapper::merge_metadata;
use crate::ssh_config_file::metadata_manager::MetadataManager;

/// `~/.ssh/config` (read-write) plus every file it `Include`s (read-only in the MVP),
/// merged with the metadata file.
#[derive(Debug, Clone)]
pub struct SshConfigRepository {
    config_path: PathBuf,
    /// Home used for `~` and relative `Include` paths (`<home>/.ssh/...`).
    home: Option<PathBuf>,
    metadata_manager: MetadataManager,
    /// Problems found by the last load (unreadable include, loop...).
    warnings: Arc<Mutex<Vec<String>>>,
    /// Files met by the last load.
    files: Arc<Mutex<Vec<ConfigFileInfo>>>,
}

impl SshConfigRepository {
    /// Uses `$HOME` for `Include` resolution.
    pub fn new(config_path: PathBuf, metadata_path: PathBuf) -> Self {
        let home = std::env::var_os("HOME")
            .filter(|h| !h.is_empty())
            .map(PathBuf::from);
        Self::with_home(config_path, metadata_path, home)
    }

    pub fn with_home(config_path: PathBuf, metadata_path: PathBuf, home: Option<PathBuf>) -> Self {
        Self {
            config_path,
            home,
            metadata_manager: MetadataManager::new(metadata_path),
            warnings: Arc::new(Mutex::new(Vec::new())),
            files: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn resolve_all(&self) -> AppResult<ResolvedConfig> {
        resolve(&self.config_path, self.home.as_deref())
    }

    /// Error for a write aimed at a host that lives in a read-only file.
    fn read_only_error(&self, server: &Server) -> String {
        format!(
            "'{}' is defined in {} which is read-only here; press o to edit it in your editor",
            server.alias,
            server.source.label(self.home.as_deref())
        )
    }
}

/// True when `a` and `b` would produce the same `Host` block, i.e. they differ
/// only in sshhelm metadata (tags, pin, history) or load-time info.
fn same_config(a: &Server, b: &Server) -> bool {
    let strip = |s: &Server| Server {
        tags: Vec::new(),
        pinned_at: None,
        last_seen: None,
        ssh_count: 0,
        source: Default::default(),
        ..s.clone()
    };
    strip(a) == strip(b)
}

impl ServerRepository for SshConfigRepository {
    fn list_servers(&self, query: &str) -> AppResult<Vec<Server>> {
        let resolved = self.resolve_all()?;
        for w in &resolved.warnings {
            tracing::warn!("{w}");
        }
        *self.warnings.lock().unwrap_or_else(|e| e.into_inner()) = resolved.warnings;
        *self.files.lock().unwrap_or_else(|e| e.into_inner()) = resolved.files;
        let servers = resolved.servers;
        let metadata = self.metadata_manager.load_all().unwrap_or_else(|e| {
            tracing::warn!("Failed to load metadata: {e}");
            HashMap::new()
        });
        let servers = merge_metadata(servers, &metadata);
        if query.is_empty() {
            Ok(servers)
        } else {
            Ok(filter_servers(&servers, query))
        }
    }

    fn add_server(&self, server: &Server) -> AppResult<()> {
        let mut cfg =
            load_config(&self.config_path).map_err(|e| format!("failed to load config: {e}"))?;
        if server_exists(&cfg, &server.alias) || self.resolve_all()?.find(&server.alias).is_some() {
            return Err(format!(
                "server with alias '{}' already exists",
                server.alias
            ));
        }
        let host = create_host_from_server_indented(server, config_indent(&cfg));
        // One blank line between the last block and the new one.
        if let Some(last) = cfg.hosts.last_mut() {
            let ends_blank = matches!(
                last.nodes.last(),
                Some(Node::Empty(e)) if e.raw_line.trim().is_empty()
            );
            let empty_file = last.implicit && last.nodes.is_empty();
            if !ends_blank && !empty_file {
                last.nodes.push(Node::Empty(Empty {
                    comment: String::new(),
                    leading_space: 0,
                    raw_line: String::new(),
                }));
            }
        }
        cfg.hosts.push(host);
        save_config(&self.config_path, &cfg).map_err(|e| format!("failed to save config: {e}"))?;
        self.metadata_manager.update_server(server, &server.alias)
    }

    fn update_server(&self, server: &Server, new_server: &Server) -> AppResult<()> {
        if server.alias == new_server.alias && same_config(server, new_server) {
            // Only tags / pin / history changed: metadata only, so the config
            // file is not rewritten and no backup is made.
            return self
                .metadata_manager
                .update_server(new_server, &server.alias);
        }
        let mut cfg =
            load_config(&self.config_path).map_err(|e| format!("failed to load config: {e}"))?;
        let Some(host_idx) = find_host_by_alias_index(&cfg, &server.alias) else {
            // Not in the main file: it may come from an included (read-only) file.
            let resolved = self.resolve_all()?;
            let found = resolved
                .find(&server.alias)
                .ok_or_else(|| format!("server with alias '{}' not found", server.alias))?;
            if same_config(found, new_server) {
                // Only tags / pin / history changed: metadata, never the include file.
                return self
                    .metadata_manager
                    .update_server(new_server, &server.alias);
            }
            return Err(self.read_only_error(found));
        };

        if server.alias != new_server.alias
            && (server_exists(&cfg, &new_server.alias)
                || self.resolve_all()?.find(&new_server.alias).is_some())
        {
            return Err(format!(
                "server with alias '{}' already exists",
                new_server.alias
            ));
        }

        let host = &mut cfg.hosts[host_idx];
        if server.alias != new_server.alias {
            let mut new_patterns = Vec::with_capacity(host.patterns.len());
            for pat in &host.patterns {
                if pat.as_str() == server.alias {
                    new_patterns.push(Pattern::new(&new_server.alias));
                } else {
                    new_patterns.push(pat.clone());
                }
            }
            host.patterns = new_patterns;
            host.raw_header = None;
        }

        update_host_nodes(host, server, new_server);
        save_config(&self.config_path, &cfg).map_err(|e| format!("failed to save config: {e}"))?;
        self.metadata_manager
            .update_server(new_server, &server.alias)
    }

    fn delete_server(&self, server: &Server) -> AppResult<()> {
        let mut cfg =
            load_config(&self.config_path).map_err(|e| format!("failed to load config: {e}"))?;
        if !remove_host_by_alias(&mut cfg.hosts, &server.alias) {
            if let Some(found) = self.resolve_all()?.find(&server.alias) {
                return Err(self.read_only_error(found));
            }
            return Err(format!("server with alias '{}' not found", server.alias));
        }
        save_config(&self.config_path, &cfg).map_err(|e| format!("failed to save config: {e}"))?;
        self.metadata_manager.delete_server(&server.alias)
    }

    fn set_pinned(&self, alias: &str, pinned: bool) -> AppResult<()> {
        self.metadata_manager.set_pinned(alias, pinned)
    }

    fn record_ssh(&self, alias: &str) -> AppResult<()> {
        self.metadata_manager.record_ssh(alias)
    }

    fn config_warnings(&self) -> Vec<String> {
        self.warnings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn custom_config_path(&self) -> Option<PathBuf> {
        let default = self.home.as_ref().map(|h| h.join(".ssh").join("config"));
        if default.as_ref() == Some(&self.config_path) {
            None
        } else {
            Some(self.config_path.clone())
        }
    }

    fn config_indent(&self) -> usize {
        load_config(&self.config_path)
            .map(|cfg| config_indent(&cfg))
            .unwrap_or(crud::DEFAULT_INDENT)
    }

    fn config_files(&self) -> Vec<ConfigFileInfo> {
        if let Ok(files) = self.files.lock()
            && !files.is_empty()
        {
            return files.clone();
        }
        // Nothing loaded yet: at least report the main config.
        vec![ConfigFileInfo {
            path: self.config_path.clone(),
            read_only: false,
            error: None,
        }]
    }
}
