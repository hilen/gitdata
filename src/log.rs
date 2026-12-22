use super::{Commit, Git, read_text};

pub const LOG_FORMAT: &str = "%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s";

/// The newest commits of the checked out branch, newest first. An unborn
/// HEAD has none.
pub fn recent_log(git: &dyn Git, limit: usize) -> Result<Vec<Commit>, String> {
    if read_text(git, &["rev-parse", "--quiet", "--verify", "HEAD"]).is_err() {
        return Ok(Vec::new());
    }
    let format = format!("--format={LOG_FORMAT}");
    let count = format!("-n{limit}");
    let out = read_text(git, &["log", "HEAD", "--date-order", &format, &count])?;
    parse_log(&out)
}

pub fn parse_log(out: &str) -> Result<Vec<Commit>, String> {
    let mut commits = Vec::new();
    for chunk in out.split('\x1e') {
        if chunk.is_empty() {
            continue;
        }
        let head_line = chunk.trim_end_matches('\n');
        let parts: Vec<&str> = head_line.splitn(7, '\x1f').collect();
        if parts.len() < 7 {
            return Err(format!("malformed log line: {head_line}"));
        }
        let parents: Vec<String> = if parts[1].is_empty() {
            Vec::new()
        } else {
            parts[1].split(' ').map(ToString::to_string).collect()
        };
        let timestamp = parts[4]
            .parse::<i64>()
            .map_err(|e| format!("parse timestamp {}: {e}", parts[4]))?;
        let refs: Vec<String> = if parts[5].is_empty() {
            Vec::new()
        } else {
            parts[5].split(", ").map(ToString::to_string).collect()
        };
        commits.push(Commit {
            sha: parts[0].to_string(),
            parents,
            author: parts[2].to_string(),
            email: parts[3].to_string(),
            timestamp,
            refs,
            subject: parts[6].to_string(),
            additions: None,
            deletions: None,
        });
    }
    Ok(commits)
}
