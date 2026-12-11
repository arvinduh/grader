# bsg

`bsg` lets a coding agent grade Brightspace notebook submissions: it files
downloads, cuts each submission down to what a grader needs, and turns the
agent's decisions into the table a TA types into Brightspace. macOS only.

## Install

```bash
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/arvinduh/grader/releases/latest/download/bsg-cli-installer.sh | sh
```

This puts one binary in `~/.local/bin`. `bsg update` replaces it with the latest
release; deleting it removes bsg.

## Use

1. Clone your course repository: a private repo holding `AGENTS.md`,
   `course.toml` and `assignments/<id>/{source/,spec.toml}`.
2. Drop Brightspace downloads into its `inbox/`: bulk zips, the folders Safari
   unzips them into, or files saved one at a time.
3. Tell your agent (Claude Code, Antigravity) to grade. It runs `bsg`, hands
   groups of students to subagents, asks you about the cases they cannot
   settle, and posts one table per assignment:

```markdown
| Student (Last, First) | Grade | Notes                                                               |
| --------------------- | ----: | ------------------------------------------------------------------- |
| Doe, Jane             |    95 | -5: (T2.2) `embeddings` is undefined<br>-0: (Late) Used 1 late pass |
```

`bsg --help` lists the commands the agent uses. Semester files (`term.toml`,
`inbox/`, `submissions/`, `review/`, `grading/`) are git-ignored; delete the
clone when the semester ends.

## Develop

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo run -- schema   # regenerate schemas/ after changing a config type
```

[`docs/design.md`](docs/design.md) is the contract: file formats, ingest,
evidence, grading and the crate layout.
