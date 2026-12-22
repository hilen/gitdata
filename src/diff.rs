use super::{Blob, DiffHunk, DiffLine, DiffTarget, FileDiff, FileDiffBody, Git, read_text, run_text};

fn is_image_ext(file: &str) -> bool {
    let ext = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    matches!(
        ext.as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico")
    )
}

fn commit_blob(git: &dyn Git, rev: &str, file: &str) -> Option<Blob> {
    git.run(&["cat-file", "-p", &format!("{rev}:{file}")])
        .ok()
        .map(|bytes| Blob::new(file, bytes))
}

fn working_tree_blob(git: &dyn Git, file: &str) -> Option<Blob> {
    git.read_file(file).ok().map(|bytes| Blob::new(file, bytes))
}

fn parse_range(s: &str) -> Option<(u32, u32)> {
    let mut it = s.split(',');
    let start = it.next()?.parse().ok()?;
    let count = it.next().and_then(|n| n.parse().ok()).unwrap_or(1);
    Some((start, count))
}

fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let rest = line.strip_prefix("@@")?;
    let end = rest.find("@@")?;
    let range = rest[..end].trim();
    let mut it = range.split_whitespace();
    let old = it.next()?.strip_prefix('-')?;
    let new = it.next()?.strip_prefix('+')?;
    let (old_start, old_lines) = parse_range(old)?;
    let (new_start, new_lines) = parse_range(new)?;
    Some((old_start, old_lines, new_start, new_lines))
}

fn parse_unified(out: &str) -> Vec<DiffHunk> {
    let mut hunks: Vec<DiffHunk> = Vec::new();
    let mut cur: Option<DiffHunk> = None;
    let mut old_no = 0u32;
    let mut new_no = 0u32;
    for line in out.split('\n') {
        if line.starts_with("@@") {
            if let Some(h) = cur.take() {
                hunks.push(h);
            }
            if let Some((old_start, old_lines, new_start, new_lines)) = parse_hunk_header(line) {
                old_no = old_start;
                new_no = new_start;
                cur = Some(DiffHunk {
                    old_start,
                    old_lines,
                    new_start,
                    new_lines,
                    lines: Vec::new(),
                });
            }
            continue;
        }
        let Some(h) = cur.as_mut() else {
            continue;
        };
        if let Some(text) = line.strip_prefix('+') {
            if text.starts_with("++ ") {
                continue;
            }
            h.lines.push(DiffLine {
                kind:   "add".into(),
                text:   text.to_string(),
                old_no: None,
                new_no: Some(new_no),
            });
            new_no += 1;
        } else if let Some(text) = line.strip_prefix('-') {
            if text.starts_with("-- ") {
                continue;
            }
            h.lines.push(DiffLine {
                kind:   "rem".into(),
                text:   text.to_string(),
                old_no: Some(old_no),
                new_no: None,
            });
            old_no += 1;
        } else if let Some(text) = line.strip_prefix(' ') {
            h.lines.push(DiffLine {
                kind:   "ctx".into(),
                text:   text.to_string(),
                old_no: Some(old_no),
                new_no: Some(new_no),
            });
            old_no += 1;
            new_no += 1;
        }
    }
    if let Some(h) = cur.take() {
        hunks.push(h);
    }
    hunks
}

// A staged rename shows up as a brand new file when the diff is scoped to just
// the new path, because the pathspec hides the old path that -M needs to pair
// with. When a scoped diff looks like a new file we look up the rename source
// and retry with the old path included so git reports it as a rename.
fn rename_source(git: &dyn Git, name_status_args: &[&str], new_path: &str) -> Option<String> {
    let out = run_text(git, name_status_args).ok()?;
    for line in out.lines() {
        let mut cols = line.split('\t');
        let Some(status) = cols.next() else {
            continue;
        };
        if !(status.starts_with('R') || status.starts_with('C')) {
            continue;
        }
        let old = cols.next();
        let new = cols.next();
        if new == Some(new_path) {
            return old.map(str::to_string);
        }
    }
    None
}

fn working_tree_diff(git: &dyn Git, file: &str) -> Result<String, String> {
    let base = ["diff", "HEAD", "--no-color", "--no-ext-diff", "-M", "-C", "--"];
    let mut args = base.to_vec();
    args.push(file);
    let scoped = run_text(git, &args)?;
    if !scoped.lines().any(|l| l.starts_with("new file mode")) {
        return Ok(scoped);
    }
    let status_args = ["diff", "HEAD", "--name-status", "-M", "-C", "--no-color"];
    let Some(old) = rename_source(git, &status_args, file) else {
        return Ok(scoped);
    };
    let mut args = base.to_vec();
    args.push(old.as_str());
    args.push(file);
    run_text(git, &args)
}

fn commit_file_diff(git: &dyn Git, sha: &str, file: &str) -> Result<String, String> {
    let base = [
        "show",
        "-m",
        "--first-parent",
        "--format=",
        "--no-color",
        "--no-ext-diff",
        "-M",
        "-C",
    ];
    let mut args = base.to_vec();
    args.push(sha);
    args.push("--");
    args.push(file);
    let scoped = run_text(git, &args)?;
    if !scoped.lines().any(|l| l.starts_with("new file mode")) {
        return Ok(scoped);
    }
    let status_args = [
        "show",
        "-m",
        "--first-parent",
        "--format=",
        "--no-color",
        "--name-status",
        "-M",
        "-C",
        sha,
    ];
    let Some(old) = rename_source(git, &status_args, file) else {
        return Ok(scoped);
    };
    let mut args = base.to_vec();
    args.push(sha);
    args.push("--");
    args.push(old.as_str());
    args.push(file);
    run_text(git, &args)
}

// `git diff from [to]` scoped to one file, the working tree when `to` is
// None. The rename retry is the same as for the working tree diff.
fn range_file_diff(git: &dyn Git, from: &str, to: Option<&str>, file: &str) -> Result<String, String> {
    let mut base = vec!["diff", "--no-color", "--no-ext-diff", "-M", "-C", from];
    base.extend(to);
    let mut args = base.clone();
    args.push("--");
    args.push(file);
    let scoped = run_text(git, &args)?;
    if !scoped.lines().any(|l| l.starts_with("new file mode")) {
        return Ok(scoped);
    }
    let mut status_args = vec!["diff", "--name-status", "-M", "-C", "--no-color", from];
    status_args.extend(to);
    let Some(old) = rename_source(git, &status_args, file) else {
        return Ok(scoped);
    };
    let mut args = base;
    args.push("--");
    args.push(old.as_str());
    args.push(file);
    run_text(git, &args)
}

/// The revision the old side of an image diff is read from.
fn old_rev(target: &DiffTarget) -> String {
    match target {
        DiffTarget::WorkingTree => "HEAD".to_string(),
        DiffTarget::Commit { sha } => format!("{sha}^"),
        DiffTarget::Range { from, .. } => from.clone(),
        // A stash diff is run as a commit diff, see `file_diff`.
        DiffTarget::Stash { index } => format!("stash@{{{index}}}^"),
    }
}

/// The revision the new side of an image diff is read from, None for the
/// working tree.
fn new_rev(target: &DiffTarget) -> Option<&str> {
    match target {
        DiffTarget::WorkingTree | DiffTarget::Range { to: None, .. } | DiffTarget::Stash { .. } => None,
        DiffTarget::Commit { sha } | DiffTarget::Range { to: Some(sha), .. } => Some(sha),
    }
}

pub fn file_diff(git: &dyn Git, target: &DiffTarget, file: &str) -> Result<FileDiff, String> {
    let out = match target {
        DiffTarget::WorkingTree => working_tree_diff(git, file),
        DiffTarget::Commit { sha } => commit_file_diff(git, sha, file),
        DiffTarget::Stash { index } => return stash_file_diff(git, *index, file),
        DiffTarget::Range { from, to } => range_file_diff(git, from, to.as_deref(), file),
    };
    let against_tree = target.against_working_tree();

    let out = match out {
        Ok(s) => s,
        Err(e) => {
            if against_tree && is_untracked(git, file) {
                return untracked_as_new(git, file);
            }
            return Err(e);
        }
    };

    let mut old_path: Option<String> = None;
    let mut is_new = false;
    let mut is_deleted = false;
    let mut is_binary = false;
    for line in out.lines() {
        if line.starts_with("new file mode") {
            is_new = true;
        } else if line.starts_with("deleted file mode") {
            is_deleted = true;
        } else if let Some(from) = line.strip_prefix("rename from ") {
            old_path = Some(from.to_string());
        } else if let Some(from) = line.strip_prefix("copy from ") {
            old_path = Some(from.to_string());
        } else if line.starts_with("Binary files ") {
            is_binary = true;
        }
    }

    if against_tree && out.trim().is_empty() && is_untracked(git, file) {
        return untracked_as_new(git, file);
    }

    let image_check_path = old_path.as_deref().unwrap_or(file);
    let treat_as_image = is_binary && (is_image_ext(file) || is_image_ext(image_check_path));

    let body = if treat_as_image {
        let new = if is_deleted {
            None
        } else {
            match new_rev(target) {
                None => working_tree_blob(git, file),
                Some(rev) => commit_blob(git, rev, file),
            }
        };
        let old = if is_new {
            None
        } else {
            commit_blob(git, &old_rev(target), old_path.as_deref().unwrap_or(file))
        };
        FileDiffBody::Image { old, new }
    } else if is_binary {
        FileDiffBody::Binary
    } else {
        let hunks = parse_unified(&out);
        if hunks.is_empty() {
            FileDiffBody::Empty
        } else {
            FileDiffBody::Text { hunks }
        }
    };

    Ok(FileDiff {
        path: file.to_string(),
        old_path,
        is_new,
        is_deleted,
        body,
    })
}

fn stash_file_diff(git: &dyn Git, index: usize, file: &str) -> Result<FileDiff, String> {
    // A stash made with --include-untracked keeps untracked files in its third
    // parent, not in the stash commit itself. Tracked changes diff against the
    // stash commit (vs its base, first parent); untracked files diff against
    // stash@{N}^3 so they render as new files.
    let stash = format!("stash@{{{index}}}");
    let untracked_ref = format!("{stash}^3");
    let is_untracked = git.run(&["cat-file", "-e", &format!("{untracked_ref}:{file}")]).is_ok();
    let rev = if is_untracked { untracked_ref } else { stash };
    file_diff(git, &DiffTarget::commit(rev), file)
}

fn is_untracked(git: &dyn Git, file: &str) -> bool {
    read_text(git, &["ls-files", "--others", "--exclude-standard", "--", file])
        .is_ok_and(|s| !s.trim().is_empty())
}

fn untracked_as_new(git: &dyn Git, file: &str) -> Result<FileDiff, String> {
    let bytes = git.read_file(file)?;

    if is_image_ext(file) {
        return Ok(FileDiff {
            path:       file.to_string(),
            old_path:   None,
            is_new:     true,
            is_deleted: false,
            body:       FileDiffBody::Image {
                old: None,
                new: Some(Blob::new(file, bytes)),
            },
        });
    }

    if bytes.iter().take(8000).any(|&b| b == 0) {
        return Ok(FileDiff {
            path:       file.to_string(),
            old_path:   None,
            is_new:     true,
            is_deleted: false,
            body:       FileDiffBody::Binary,
        });
    }

    let text = String::from_utf8_lossy(&bytes);
    let mut parts: Vec<&str> = text.split('\n').collect();
    // a trailing newline yields a final empty element, drop it so we do not
    // render a phantom blank last line
    if parts.last() == Some(&"") {
        parts.pop();
    }
    let lines: Vec<DiffLine> = parts
        .iter()
        .zip(1u32..)
        .map(|(l, no)| DiffLine {
            kind:   "add".into(),
            text:   (*l).to_string(),
            old_no: None,
            new_no: Some(no),
        })
        .collect();
    let new_lines = u32::try_from(lines.len()).unwrap_or(u32::MAX);
    let body = if lines.is_empty() {
        FileDiffBody::Empty
    } else {
        FileDiffBody::Text {
            hunks: vec![DiffHunk {
                old_start: 0,
                old_lines: 0,
                new_start: 1,
                new_lines,
                lines,
            }],
        }
    };
    Ok(FileDiff {
        path: file.to_string(),
        old_path: None,
        is_new: true,
        is_deleted: false,
        body,
    })
}
