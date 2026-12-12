# Design

`bsg` turns Brightspace downloads into small, task-sized pieces of evidence that
a coding agent grades, then prints the grade table a TA types into Brightspace.
This file is the contract between the binary, the course repo and the agent;
change it in the same commit as the code it describes.

## Priorities

1. Grading efficiency: runtime, agent tokens, and the time a human spends
   reading.
2. Disk: one copy of every file, nothing written outside the course clone except
   `~/.local/bin/bsg` and the macOS Trash.

## Places

| Place                             | Holds                                             | Lifetime                       |
| --------------------------------- | ------------------------------------------------- | ------------------------------ |
| `~/.local/bin/bsg`                | the binary                                        | `rm` to uninstall              |
| course repo (`bsg-<course>`, git) | `course.toml`, specs, sources, rulings            | forever                        |
| clone's ignored files             | `term.toml`, `inbox/`, `submissions/`, `grading/` | one semester; delete the clone |

bsg finds the course by walking up from the current folder to the first one
holding `course.toml`. There is no global config and no cache outside the clone.

## Course repo (committed)

```text
AGENTS.md                 the only agent instructions; read by Claude Code and Antigravity
course.toml               course name, late policy, ordered assignment list
rulings.toml              course-wide rulings (written by `bsg record`)
.claude/settings.json     Read deny rules for raw submissions
.gitignore                /term.toml /inbox/ /submissions/ /grading/
assignments/<id>/
  source/                 professor material: prompt.pdf, solution.ipynb, starter.ipynb, data/…
  spec.toml               tasks, points, criteria, anchors, checks
  rulings.toml            this assignment's rulings (written by `bsg record`)
```

Assignment ids are lowercase and zero-padded: `hw01`…`hw11`, `exam01`.

### `course.toml`

```toml
name = "TAC 459"

[late]
grace = "1h"       # lateness up to this costs nothing; applies at the deadline only
pass = "3d"        # one late pass covers this much lateness, and is spent whole
passes = 4         # passes per student per term
penalty = 0.25     # fraction of the total lost per uncovered `pass` period
max_penalty = 1.0  # cap on that fraction

[[assignment]]
id = "hw10"
names = ["Assignment 10", "HW10", "Homework 10"]  # Brightspace names, case-insensitive

[[assignment]]
id = "exam02"
names = ["Exam 2"]
late = false       # default true; false skips late passes and penalties
```

Durations are `<integer><m|h|d>`.

### `spec.toml`

```toml
title = "Assignment 10"
total = 100            # must equal the sum of task points
# warnings = false     # optional; default true; false omits 0-point warnings

[[task]]
id = "T1.1"            # the label used in notes; any scheme the assignment uses (T1.1, P1.3, Q4)
title = "Dataset and Preprocessing"
points = 10
find = "Dataset and Preprocessing"   # text of the markdown cell that starts this task
criteria = """
Loads task_1_data_demo8.csv (5). Lowercases, strips punctuation, hashtags,
mentions and URLs (5). Partial credit: …
"""
solution = """
df = pd.read_csv("task_1_data_demo8.csv")
"""                    # optional excerpt shown to the grader

[[task.check]]          # optional; ALL checks passing awards full credit with no agent
code = 'read_csv\(.*task_1_data_demo8'   # regex over the task's code
[[task.check]]
output = 'Accuracy'                      # regex over the task's outputs
```

- `find` is matched case-insensitively against markdown cells, whitespace
  collapsed, as a substring; `|` separates alternatives
  (`"Named Entity Recognition | Part 1"`), since students relabel headings.
  Tasks are located in order; see Slicing.
- One task per heading the notebooks share. Rubric items stay in `criteria`, and
  a mark's `item` labels its note (`-5: (T1.2) …`).
- Checks only ever award full credit. A task with no checks always goes to the
  agent.
- `bsg spec <id> --check` fails unless: points sum to `total`, task ids are
  unique, every `find` is located in the starter or the solution, and the
  solution passes every check.

### `rulings.toml` (machine-written, committed)

```toml
[[ruling]]
task = "T1.2"          # omitted in the course-wide file
points = 0             # deduction applied (0 = full credit)
text = "Used a different pre-trained model than BERT with the same layer setup: full credit."
```

Rulings never contain student names, slugs or ids; `bsg record` rejects one that
mentions anything in the roster.

## Workspace (ignored)

```text
term.toml                 hand-edited: due dates, activity ids, groups, exceptions
inbox/                    drop Brightspace downloads here; bsg empties it
submissions/<id>/         the human view: <slug>.<ext>, or <slug>/ for several files
grading/roster.json       user id → name, built from downloads only
grading/<id>/manifest.json
grading/<id>/evidence/<slug>.json   cache: reduced, sliced submission
grading/<id>/grades.json
review/<id>/<slug>.md     one student's open tasks: the only student data agents read
```

### `term.toml`

```toml
[due]
hw10 = 2026-12-05T23:59:00        # local time

[activity]                         # Brightspace activity ids for one-at-a-time downloads
exam02 = 7275930

[groups]                           # optional TA split by last name, inclusive
G1 = "A..L"
G2 = "M..Z"

[[exception]]
student = "doe_jane"
assignment = "hw10"
due = 2026-12-08T23:59:00          # an extension; or `excused = true` for no lateness at all
note = "medical"
```

## Ingest

Each entry in `inbox/` is one of:

| Entry                                    | Recognized by                                                                   |
| ---------------------------------------- | ------------------------------------------------------------------------------- |
| bulk zip, `<Name> Download <date>.zip`   | `index.html` plus `<uid>-<fid> - <Name> - <date>/` folders                      |
| bulk folder (Safari unzipped the zip)    | the same layout on disk                                                         |
| single file saved from a submission page | `kMDItemWhereFroms` xattr with a `viewFile` URL and `user_<id>` in the referrer |
| course content saved by mistake          | `kMDItemWhereFroms` URL under `/content/enforced/`                              |

- The assignment of a bulk download is its name before `Download`, matched
  against `course.toml` `names`. A single file's assignment is its activity id
  (`/activities/iterator/<id>` in the referrer) looked up in `term.toml`
  `[activity]`.
- Each student keeps only their latest attempt; copy suffixes like ` (1)` are
  dropped; student zips are unpacked; OS junk is dropped.
- Files are moved (`rename`) when the input is a folder or a single file, and
  extracted when it is a zip. An emptied input goes to `~/.Trash`, numbered
  (`name 2`) when the name is taken.
- One file lands at `submissions/<id>/<slug>.<ext>`; several land under
  `submissions/<id>/<slug>/` with their relative paths. A newer download
  replaces a student's older files: the old file, or the whole `<slug>/` folder,
  goes to Trash.
- A single file from a student no bulk download has introduced yet is tried
  again once the rest of `inbox/` is filed, so drop order does not matter.
- Anything bsg cannot place stays in `inbox/`; `bsg` reports why.
- The roster (`grading/roster.json`) comes from bulk downloads: folder names
  give the user id, `index.html` gives `Last, First`. Slugs are `last_first`,
  lowercase ASCII alphanumerics and `_`; a collision appends `_<uid>`.

## Evidence

For every submission bsg builds `grading/<id>/evidence/<slug>.json` once, and
rebuilds it only when the files, the spec or the reference notebooks in
`source/` change (by size and modification time).

- Notebooks are parsed (nbformat 4). `.py` files become one code cell, `.md` and
  `.txt` one markdown cell. Other files are listed by name only.
- Boilerplate is dropped: cells whose whitespace-collapsed source equals a
  starter cell, or a solution markdown cell.
- Outputs keep text only: the first 8 and last 2 lines of each output, lines cut
  at 200 characters, ANSI codes removed. Images become `[image]`, errors become
  `Error: <name>: <value>`, and outputs of `!pip`/`%pip` cells are dropped.
- Secrets are masked everywhere (`sk-…`, `sk-ant-…`, `sk-proj-…`, `hf_…`,
  `AIza…`, `ghp_…`, `AKIA…`) as `[redacted <kind> key]`, and each kind of key
  adds one `-0` warning, on the first task that shows it.
- Cells most of the class submitted unchanged for a task are collapsed to one
  `[shared]` line in review files.

### Slicing

Task anchors are located in order: each task's `find` is searched from the
previous located anchor onward, then anywhere. A located task owns the cells
from its anchor up to the next located anchor. A task that is not located shares
the range between its neighbours' anchors and is marked unlocated, so the agent
knows to look harder. If nothing is located, every task gets the whole notebook.

## Grading

Each (student, task) is decided by exactly one source; a higher one wins:

1. **user**: the TA, through the agent.
2. **agent**: from a review file, through a subagent.
3. **check**: all of a task's checks pass on a located slice. Full credit only.

A student's grade is `total − deductions − late penalty`, never stored.

### The driver: `bsg`

Run with no subcommand, bsg does everything it can by itself (create the
workspace, ingest, build evidence, run checks, write review files) and then
prints, in this order:

1. One line per download filed, per assignment.
2. Questions for the user: unplaced inbox entries grouped by reason, missing due
   dates.
3. Open escalations (`ask`), one line each, until the user answers.
4. The first that applies:
   - the students left to grade, as groups of review files of up to ~120k
     characters (~30k tokens) each, with the prompt for the subagent that grades
     a group. The main agent runs 4 subagents at a time and reruns `bsg` when
     all have finished;
   - a spec to write, for an assignment with submissions but no valid spec;
   - "run `bsg show <id>` and post its table" when everything is decided;
   - "ask the user to drop Brightspace downloads into inbox/".

### Review files

`review/<id>/<slug>.md` holds one student's open tasks, those no check, agent or
user has decided: each task's criteria, solution excerpt and rulings, the
student's reduced slice, then one prefilled record line per task. Every `bsg`
run rewrites changed files and removes those of students with nothing open, so
the folder is the work queue. A subagent reads its group's files once and
records every decision in one `bsg record`, so the main agent's context grows by
its questions only. Files are read with the agent's file tool, so no harness
truncates command output.

`-g <group>` limits the driver and `show` to one TA group.

### `bsg record`

Reads JSON Lines on stdin, one object per student per task, and saves the whole
input or nothing:

```json
{"assignment":"hw10","student":"park_ana","task":"T2","marks":[{"points":-5,"item":"T2.2","text":"…"}]}
{"assignment":"hw10","student":"roe_max","task":"T2","marks":[]}
{"assignment":"hw10","student":"lee_ann","task":"T2","ask":"Used GPT-4o-mini instead of BERT; the rubric is silent. Full credit?"}
{"assignment":"hw10","student":"lee_ann","task":"T2","marks":[],"by":"user","ruling":"Another transformer model in place of BERT: full credit."}
```

- `marks: []` is full credit. `points` is ≤ 0 in steps of 0.5; `0` is a warning.
  `item` (optional) labels the note, warnings included, with a rubric item
  instead of the task. A task's deductions never exceed its points.
- `by` is `agent` (default) or `user`. An agent line may decide or ask about a
  task nobody has decided yet; on a decided or escalated task it may only add
  warnings. A `user` line may decide anything.
- `ask` escalates; the task stays undecided until a `user` line.
- `ruling` appends to the assignment's `rulings.toml` (or the course-wide file
  with `"scope":"course"`) after the roster check.
- `assignment` is required; review files prefill it.
- A line for an assignment with no `spec.toml`, or an invalid one, is rejected
  with that reason. An unreadable `grading/` file is not a line problem: the
  record aborts with the I/O error, so corrupt state is never overwritten.

### `bsg show [<id>] [<student>] [--open] [--no-warnings]`

Without an id: one line per assignment with counts. With an id: the final table,
in Brightspace order (last name, then first name), every roster student
included:

```markdown
| Student   | Grade | Notes                                                                                                    |
| --------- | ----: | -------------------------------------------------------------------------------------------------------- |
| Park, Ana |    95 | -5: (T2.2) … `all_embeddings` …<br>-0: (T1.1) Please don't …<br>-0: (Late) Used 1 late pass; 2 remaining |
```

Notes: deductions in task order, then warnings, then late lines. Lines are
joined with `<br>`; `|` is escaped. Undecided students show `—` and the pending
tasks; students without a submission show `0` and `No submission`.
`--no-warnings` omits `0`-point warnings. With a student: their decisions and
the path of their files; `--open` opens the files with macOS `open`.

### Late passes

Lateness is measured from the due date (or the student's extension). Up to
`grace` costs nothing. Beyond it, passes needed is the lateness divided by
`pass`, rounded up. Assignments are charged in due-date order; when a student
runs out, each uncovered period costs `penalty × total`, capped at
`max_penalty × total`. Notes get `-0: (Late) Used N late pass(es); R remaining`
and, with a penalty,
`-<points>: (Late) <lateness> late with no late passes left`. Single-file
downloads have no submission time and are never late.

### `bsg spec <id> [--check]`

Without `--check`: prints what an agent needs to write `spec.toml`: the files in
`source/`, the starter's markdown headings, the solution reduced like evidence,
and the spec format. With no `source/`, the instructions are taken from markdown
cells shared by most submissions. With `--check`: the validation above.

## Crates

| Path                 | Package               | Owns                                                                                                      |
| -------------------- | --------------------- | --------------------------------------------------------------------------------------------------------- |
| `src/`               | `bsg-cli` (bin `bsg`) | Commands: arguments, the text agents and humans read, exit codes                                          |
| `crates/bsg`         | `bsg`                 | `config/` (TOML people edit), `state/` (JSON bsg owns), ingest, evidence, record, summary, spec authoring |
| `crates/brightspace` | `bsg-brightspace`     | Reading downloads: zips, folders, single files, `index.html`; no writes                                   |
| `crates/notebook`    | `bsg-notebook`        | Parsing notebooks, reducing outputs, slicing, masking secrets                                             |

Schemas for `course.toml`, `spec.toml` and `term.toml` are generated by
`bsg schema` into `schemas/`; CI fails when they are stale.
