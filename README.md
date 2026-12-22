# gitdata

Reads a git repo and gives plain data: the changed files, the newest commits, the
files of a commit, and the diff of one file as
[filediff](https://github.com/hilen/filediff) types. It also takes a part of a
change back out of the working tree.

It starts no process. The program that uses it runs git behind the `Git` trait, on
its own disk, over ssh or in a container. All types go through serde, so a server
can read a repo and send the result to an app as JSON.

```toml
gitdata = { git = "https://github.com/hilen/gitdata", rev = "<full sha>" }
```

Every crate that names `filediff` must pin the same rev, this one and
[hilen](https://github.com/hilen/test-engine) included.
