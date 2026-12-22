//! Reads a git repo and gives plain data: the types, the parsers of what git
//! prints, and the reads that build them. It starts no process, git runs behind
//! the `Git` trait, so a program can run it on its own disk, over ssh or
//! anywhere else.

mod diff;
mod log;
mod names;
mod patch;
mod status;

pub use diff::*;
/// The data of a file diff and the patches of a discard live in
/// `filediff`, which the diff view of hilen draws.
pub use filediff::{Blob, DiffHunk, DiffLine, DiffTarget, FileDiff, FileDiffBody, hunk_patch, line_patch};
pub use log::*;
pub use names::*;
pub use patch::*;
use serde::{Deserialize, Serialize};
pub use status::*;

/// Runs git in one repository.
pub trait Git {
    /// Runs git with these arguments, the output on success, the reason
    /// on failure.
    fn run(&self, args: &[&str]) -> Result<Vec<u8>, String>;

    /// The same for a command that only reads. It runs with the optional
    /// locks of git off, so a `git status` never writes the index.
    fn read(&self, args: &[&str]) -> Result<Vec<u8>, String>;

    /// The bytes of a file of the working tree, by its path in the repo.
    fn read_file(&self, file: &str) -> Result<Vec<u8>, String>;

    /// Runs git with `stdin` as its input, for `git apply`.
    fn run_with_stdin(&self, args: &[&str], stdin: &[u8]) -> Result<(), String>;
}

fn text(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|e| format!("non-utf8 git output: {e}"))
}

pub fn run_text(git: &dyn Git, args: &[&str]) -> Result<String, String> {
    text(git.run(args)?)
}

pub fn read_text(git: &dyn Git, args: &[&str]) -> Result<String, String> {
    text(git.read(args)?)
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Commit {
    pub sha:       String,
    pub parents:   Vec<String>,
    pub author:    String,
    pub email:     String,
    pub timestamp: i64,
    pub refs:      Vec<String>,
    pub subject:   String,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path:     String,
    pub old_path: Option<String>,
    pub status:   String,
    pub staged:   bool,
}
