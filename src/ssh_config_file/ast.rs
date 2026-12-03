use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    pub str: String,
    pub negated: bool,
}

impl Pattern {
    pub fn new(s: impl Into<String>) -> Self {
        let s = s.into();
        let negated = s.starts_with('!');
        Self { str: s, negated }
    }

    pub fn as_str(&self) -> &str {
        &self.str
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.str)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    KV(KV),
    Empty(Empty),
    Include(Include),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KV {
    pub key: String,
    pub value: String,
    pub comment: String,
    pub space_before_comment: String,
    pub has_equals: bool,
    pub leading_space: usize,
    pub raw_line: Option<String>,
}

impl KV {
    pub fn new(key: impl Into<String>, value: impl Into<String>, leading_space: usize) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            comment: String::new(),
            space_before_comment: String::new(),
            has_equals: false,
            leading_space,
            raw_line: None,
        }
    }

    pub fn set_value(&mut self, value: impl Into<String>) {
        let new_val = value.into();
        if self.value != new_val {
            self.value = new_val;
            self.raw_line = None;
        }
    }
}

impl fmt::Display for KV {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(raw) = &self.raw_line {
            return f.write_str(raw);
        }
        for _ in 0..self.leading_space {
            f.write_str(" ")?;
        }
        f.write_str(&self.key)?;
        if self.has_equals {
            f.write_str(" = ")?;
        } else {
            f.write_str(" ")?;
        }
        f.write_str(&self.value)?;
        if !self.comment.is_empty() {
            if self.space_before_comment.is_empty() {
                f.write_str(" # ")?;
            } else {
                f.write_str(&self.space_before_comment)?;
                f.write_str("#")?;
            }
            f.write_str(&self.comment)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Empty {
    pub comment: String,
    pub leading_space: usize,
    pub raw_line: String,
}

impl fmt::Display for Empty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw_line)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Include {
    pub raw_line: String,
    /// File patterns after the keyword (quotes removed); may hold `~`, globs, `${VAR}`.
    pub paths: Vec<String>,
}

impl fmt::Display for Include {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw_line)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub patterns: Vec<Pattern>,
    pub nodes: Vec<Node>,
    pub eol_comment: String,
    pub space_before_comment: String,
    pub implicit: bool,
    pub raw_header: Option<String>,
    /// 1-based line of the `Host` header in its file; 0 for hosts built in memory.
    pub line: usize,
}

impl Host {
    pub fn new(patterns: Vec<Pattern>) -> Self {
        Self {
            patterns,
            nodes: Vec::new(),
            eol_comment: String::new(),
            space_before_comment: String::new(),
            implicit: false,
            raw_header: None,
            line: 0,
        }
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.implicit {
            if let Some(raw) = &self.raw_header {
                writeln!(f, "{raw}")?;
            } else {
                f.write_str("Host ")?;
                for (i, pat) in self.patterns.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" ")?;
                    }
                    f.write_str(pat.as_str())?;
                }
                if !self.eol_comment.is_empty() {
                    if self.space_before_comment.is_empty() {
                        f.write_str(" ")?;
                    } else {
                        f.write_str(&self.space_before_comment)?;
                    }
                    f.write_str("# ")?;
                    f.write_str(&self.eol_comment)?;
                }
                writeln!(f)?;
            }
        }
        for node in &self.nodes {
            match node {
                Node::KV(kv) => writeln!(f, "{kv}")?,
                Node::Empty(e) => writeln!(f, "{e}")?,
                Node::Include(inc) => writeln!(f, "{inc}")?,
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Config {
    pub hosts: Vec<Host>,
    pub had_trailing_newline: bool,
}

impl Config {
    pub fn decode(input: &str) -> Result<Self, String> {
        let mut hosts: Vec<Host> = Vec::new();
        let mut current: Option<Host> = None;
        let had_trailing_newline = input.ends_with('\n');

        for (line_idx, raw_line) in input.lines().enumerate() {
            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
            let leading_space = line.len() - line.trim_start_matches([' ', '\t']).len();
            let trimmed = line.trim();

            if trimmed.is_empty() || trimmed.starts_with('#') {
                let comment = trimmed.strip_prefix('#').unwrap_or("").to_string();
                let node = Node::Empty(Empty {
                    comment,
                    leading_space,
                    raw_line: line.to_string(),
                });
                if let Some(ref mut h) = current {
                    h.nodes.push(node);
                } else {
                    let mut h = Host::new(Vec::new());
                    h.implicit = true;
                    h.nodes.push(node);
                    current = Some(h);
                }
                continue;
            }

            let (content, eol_comment, space_before_comment) = split_eol_comment(trimmed);
            let mut parts = content.splitn(2, |c: char| c.is_whitespace() || c == '=');
            let key = parts.next().unwrap_or("").trim();
            let rest = parts.next().unwrap_or("").trim_start();
            let has_equals = content
                .get(key.len()..)
                .map(|s| s.trim_start().starts_with('='))
                .unwrap_or(false);
            let value = if has_equals {
                rest.strip_prefix('=').unwrap_or(rest).trim()
            } else {
                rest.trim()
            };

            if key.eq_ignore_ascii_case("Host") {
                if let Some(h) = current.take() {
                    hosts.push(h);
                }
                let patterns = value
                    .split_whitespace()
                    .map(Pattern::new)
                    .collect::<Vec<_>>();
                let mut h = Host::new(patterns);
                h.eol_comment = eol_comment.trim().to_string();
                h.space_before_comment = space_before_comment;
                h.raw_header = Some(line.to_string());
                h.line = line_idx + 1;
                current = Some(h);
            } else if key.eq_ignore_ascii_case("Include") {
                let node = Node::Include(Include {
                    raw_line: line.to_string(),
                    paths: split_include_args(value),
                });
                if let Some(ref mut h) = current {
                    h.nodes.push(node);
                } else {
                    let mut h = Host::new(Vec::new());
                    h.implicit = true;
                    h.nodes.push(node);
                    current = Some(h);
                }
            } else {
                let node = Node::KV(KV {
                    key: key.to_string(),
                    value: value.to_string(),
                    comment: eol_comment,
                    space_before_comment,
                    has_equals,
                    leading_space,
                    raw_line: Some(line.to_string()),
                });
                if let Some(ref mut h) = current {
                    h.nodes.push(node);
                } else {
                    let mut h = Host::new(Vec::new());
                    h.implicit = true;
                    h.nodes.push(node);
                    current = Some(h);
                }
            }
        }

        if let Some(h) = current {
            hosts.push(h);
        }

        Ok(Self {
            hosts,
            had_trailing_newline,
        })
    }
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for host in &self.hosts {
            write!(f, "{host}")?;
        }
        Ok(())
    }
}

fn split_eol_comment(s: &str) -> (&str, String, String) {
    let mut in_quotes = false;
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        match bytes[i] {
            b'"' => in_quotes = !in_quotes,
            b'#' if !in_quotes => {
                let before = &s[..i];
                let trimmed_before = before.trim_end();
                let spaces = &before[trimmed_before.len()..];
                let comment = &s[i + 1..];
                return (trimmed_before, comment.to_string(), spaces.to_string());
            }
            _ => {}
        }
    }
    (s, String::new(), String::new())
}

/// Splits the arguments of an `Include` line on whitespace, honouring double quotes.
fn split_include_args(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for c in value.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
