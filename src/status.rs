use super::{FileChange, Git, read_text};

/// The changes of the working tree and of the index.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub unstaged: Vec<FileChange>,
    pub staged:   Vec<FileChange>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.unstaged.is_empty() && self.staged.is_empty()
    }

    /// Every changed path once, the index first, the way the diff of the
    /// working tree against HEAD shows them together.
    pub fn files(&self) -> Vec<FileChange> {
        let mut files = self.staged.clone();
        for file in &self.unstaged {
            if !files.iter().any(|f| f.path == file.path) {
                files.push(file.clone());
            }
        }
        files
    }
}

pub fn changes(git: &dyn Git) -> Result<Changes, String> {
    let out = read_text(git, &["status", "--porcelain=v2", "-z", "--untracked-files=all"])?;
    Ok(parse_status(&out))
}

fn normalize_status(c: char) -> String {
    match c {
        'M' | 'A' | 'D' | 'R' | 'C' | 'U' => c.to_string(),
        _ => "M".to_string(),
    }
}

/// What `git status --porcelain=v2 -z` printed.
pub fn parse_status(out: &str) -> Changes {
    let mut changes = Changes::default();
    let mut iter = out.split('\0');
    while let Some(tok) = iter.next() {
        let Some(first) = tok.chars().next() else {
            continue;
        };
        match first {
            '1' | '2' => {
                let fields = if first == '1' { 8 } else { 9 };
                let parts: Vec<&str> = tok[2..].splitn(fields, ' ').collect();
                if parts.len() < fields {
                    continue;
                }
                let path = parts[fields - 1].to_string();
                let old_path = (first == '2').then(|| iter.next().unwrap_or("").to_string());
                let mut xy = parts[0].chars();
                let x = xy.next().unwrap_or('.');
                let y = xy.next().unwrap_or('.');
                if x != '.' && x != ' ' {
                    changes.staged.push(FileChange {
                        path:     path.clone(),
                        old_path: old_path.clone(),
                        status:   normalize_status(x),
                        staged:   true,
                    });
                }
                if y != '.' && y != ' ' {
                    changes.unstaged.push(FileChange {
                        path,
                        old_path,
                        status: normalize_status(y),
                        staged: false,
                    });
                }
            }
            'u' => {
                let parts: Vec<&str> = tok[2..].splitn(10, ' ').collect();
                if parts.len() < 10 {
                    continue;
                }
                changes.unstaged.push(FileChange {
                    path:     parts[9].to_string(),
                    old_path: None,
                    status:   parts[0].to_string(),
                    staged:   false,
                });
            }
            '?' => changes.unstaged.push(FileChange {
                path:     tok[2..].to_string(),
                old_path: None,
                status:   "?".to_string(),
                staged:   false,
            }),
            _ => {}
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::parse_status;

    #[test]
    fn reads_staged_unstaged_renamed_and_untracked_files() {
        let out = "1 MM N... 100644 100644 100644 a b src/a.rs\u{0}2 R. N... 100644 100644 100644 a b R100 new.rs\u{0}old.rs\u{0}? notes.txt\u{0}";
        let changes = parse_status(out);
        assert_eq!(changes.staged.len(), 2);
        assert_eq!(changes.unstaged.len(), 2);
        assert_eq!(changes.staged[1].path, "new.rs");
        assert_eq!(changes.staged[1].old_path.as_deref(), Some("old.rs"));
        assert_eq!(changes.unstaged[1].status, "?");
        // src/a.rs is in both lists, the diff shows it once.
        assert_eq!(changes.files().len(), 3);
    }
}
