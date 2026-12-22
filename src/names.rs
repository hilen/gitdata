use super::{FileChange, Git, run_text};

/// The files of one commit against its first parent.
pub fn commit_files(git: &dyn Git, sha: &str) -> Result<Vec<FileChange>, String> {
    let out = run_text(
        git,
        &[
            "log",
            "-1",
            "-m",
            "--first-parent",
            "--name-status",
            "-z",
            "--format=",
            sha,
        ],
    )?;
    Ok(parse_name_status_z(&out))
}

pub fn parse_name_status_z(out: &str) -> Vec<FileChange> {
    let mut files: Vec<FileChange> = Vec::new();
    let mut iter = out.split('\0');
    while let Some(tok) = iter.next() {
        let Some(ch) = tok.chars().next() else {
            continue;
        };
        match ch {
            'R' | 'C' => {
                let old_path = iter.next().unwrap_or("").to_string();
                let new_path = iter.next().unwrap_or("").to_string();
                if new_path.is_empty() {
                    continue;
                }
                files.push(FileChange {
                    path:     new_path,
                    old_path: Some(old_path),
                    status:   ch.to_string(),
                    staged:   true,
                });
            }
            'M' | 'A' | 'D' | 'T' => {
                let new_path = iter.next().unwrap_or("").to_string();
                if new_path.is_empty() {
                    continue;
                }
                let status = if ch == 'T' {
                    "M".to_string()
                } else {
                    ch.to_string()
                };
                files.push(FileChange {
                    path: new_path,
                    old_path: None,
                    status,
                    staged: true,
                });
            }
            _ => {}
        }
    }
    files
}

pub fn parse_shortstat(rest: &str) -> (Option<u32>, Option<u32>) {
    for line in rest.lines() {
        let line = line.trim();
        if !line.contains(" changed") {
            continue;
        }
        let mut add: u32 = 0;
        let mut del: u32 = 0;
        for part in line.split(',') {
            let part = part.trim();
            if let Some(n) = part.strip_suffix(" insertions(+)").or(part.strip_suffix(" insertion(+)")) {
                add = n.parse().unwrap_or(0);
            } else if let Some(n) = part.strip_suffix(" deletions(-)").or(part.strip_suffix(" deletion(-)")) {
                del = n.parse().unwrap_or(0);
            }
        }
        return (Some(add), Some(del));
    }
    (None, None)
}

pub fn count_lines_if_text(bytes: &[u8]) -> u32 {
    let probe_end = bytes.len().min(8192);
    if bytes[..probe_end].contains(&0) {
        return 0;
    }
    if bytes.is_empty() {
        return 0;
    }
    let mut n: u32 = 0;
    for &b in bytes {
        if b == b'\n' {
            n = n.saturating_add(1);
        }
    }
    if !bytes.ends_with(b"\n") {
        n = n.saturating_add(1);
    }
    n
}
