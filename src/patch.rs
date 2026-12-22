use super::Git;

// The patches of a discard are built by `filediff`, this applies one.

/// Takes a patch back out of the working tree.
pub fn discard_patch(git: &dyn Git, patch: &str) -> Result<(), String> {
    git.run_with_stdin(
        &["apply", "-R", "--recount", "--unidiff-zero", "-p1", "-"],
        patch.as_bytes(),
    )
}
