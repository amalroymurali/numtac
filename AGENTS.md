# AGENTS.md — how a numtac notebook works

This is a notebook for one long computational study. A chapter is not a
document: it is a pipeline of six stage files inside one folder, plus three
folders that hold what the study actually produced.

Read this file before touching anything. The rules here are what make a figure
traceable a year later by someone who was not there when it was made.

## Layout

```
<notebook>/
├── _quarto.yml               project config: every page builds into _site/
├── AGENTS.md                 this file
├── README.md                 the same scheme, written for a person
└── chapter01/
    ├── chapter01-instruct.qmd    the specification
    ├── chapter01-workbench.qmd   the working log
    ├── chapter01-results.qmd     what came out of the runs
    ├── chapter01-draft.qmd       the prose around the results
    ├── chapter01-publish.qmd     results + draft, assembled
    ├── chapter01-present.qmd     the presentation version
    ├── code/                     the script that turns data/ into plots/
    ├── data/                     the reduced dump a figure was drawn from
    └── plots/                    the figures
```

Chapter folders are `chapterNN/` with two digits. Files inside are
`chapterNN-<stage>.qmd`. The chapter number in the folder and in the filename
must match.

## The six stages

The stages run in this order. A chapter is worked left to right, but a later
stage can send you back: a figure that will not plot is a problem in
`instruct` or in `data/`, not in `draft`.

```
instruct ──► workbench ──► results ──► draft ──► publish ──► present
                            └───────────┴────────┘
                              (publish = results + draft)
```

| stage | file | holds | done when |
|---|---|---|---|
| instruction | `-instruct.qmd` | what must be done: data, figures, conventions, what is out of scope | another agent could do the work from this file alone |
| log | `-workbench.qmd` | decisions, edits, current status, surprises, schedule | it reflects the state of the work as of today |
| results | `-results.qmd` | figures, tables, measured numbers, each with its provenance | every claim points at a file in `plots/` and a dump in `data/` |
| draft | `-draft.qmd` | interpretation, argument, caveats | it reads as prose and cites the results rather than restating them |
| publish | `-publish.qmd` | draft + results in reading order | a reader can read it start to finish with no other file open |
| present | `-present.qmd` | the same content reduced to slides or a handout | it fits the slot and every figure earns its place |

Each stage file ships containing one sentence stating its purpose. **That
sentence is a placeholder, not content**: the stage is empty until it is
replaced by real material.

The `instruct` file is a contract, not a diary. It is written before the work
and does not absorb results — those go to `results`.

## The three folders

| folder | holds | who writes it |
|---|---|---|
| `code/` | the script that turns `data/` into `plots/` | the agent, regenerated on demand |
| `data/` | the reduced dump (`npz`, `csv`, …) the figure was drawn from | the extraction step |
| `plots/` | the figures: PNG, interactive HTML, `.pvsm` | the plotting step |

The chapter is a sealed cartridge: the specification aims it, and these three
folders hold what was fired.

- `data/` is the number that must survive. If a figure is questioned, the
  answer is re-derived from the dump, not from memory.
- `code/` is ammunition, not a deliverable. Keep it so a figure can be traced
  back to the transform that produced it; never hand-edit it as if it were
  maintained.
- `plots/` is what a reader sees. One `plots/` per chapter, never a second
  figure folder anywhere.

## Hard rules

1. **Everything builds into `_site/`.** No `_files` directory and no `.html`
   may ever sit beside a `.qmd`. Run `quarto render` at the notebook root,
   never inside a chapter folder.
2. **Figures are referenced as `plots/<name>`** and dumps as `data/<name>`,
   relative to the chapter folder. No absolute paths, no paths outside the
   chapter.
3. **Every figure in `results` names two things**: the file in `plots/` it is
   shown as, and the dump in `data/` it was drawn from.
4. **One `plots/` per chapter.** If a figure belongs to two chapters, it is
   copied, not shared by path.
5. **`-workbench.qmd` is append-only.** A row is added when a change is
   actually made, never when it is planned, and an existing row is not
   rewritten.
6. **Nothing is created empty** except the six stage files, which carry their
   purpose sentence until they have content.
7. **No file outside the six stages is added at chapter level.** No
   `notes.md`, no `figures_v2/`, no `scratch.py` at the top of a chapter. If
   it is a script it goes in `code/`, if it is a number it goes in `data/`,
   if it is a picture it goes in `plots/`.
8. **A stage is not skipped silently.** If a chapter goes straight to
   `publish`, the workbench says why.

## Recipes

**Adopt the notebook.**

```sh
cp -R numtac my-study
cd my-study
quarto render
```

Then set the title: it appears in all six files of every chapter, as
`title:` in the YAML block.

**Add a chapter.** Copy the folder, then rename its six files:

```sh
cp -R chapter01 chapter03
cd chapter03
for f in chapter01-*.qmd; do mv "$f" "chapter03-${f#chapter01-}"; done
```

Nothing else is needed: `project.render` is `chapter*/*.qmd`, so a new
`chapterNN/` is picked up automatically.

**Add a figure.** Three steps, in this order:

1. the extraction writes `data/<name>.npz` (or `.csv`);
2. the plotting script in `code/` reads that dump and writes
   `plots/<name>.png`;
3. `results` gets a heading, the figure, and a line naming both files.

**Assemble `publish`.** Take the draft in reading order, insert the results
where the draft refers to them, and read it through once as a stranger would.

**Make `present`.** Reduce, do not summarise: the figures that carry the
argument, and the sentence that says why each matters.

## Building

```sh
quarto render                              # every chapter page
quarto render chapter02/chapter02-results.qmd   # one page
```

Output lands in `_site/<chapter>/<file>.html`, with its `_files` beside it
inside the build directory. Figures in `plots/` are copied to
`_site/<chapter>/plots/` automatically, so the source tree holds the only copy
anyone edits.

## Where the truth is

- The **specification** is `-instruct.qmd`.
- The **record of what was done** is `-workbench.qmd`.
- The **number** is `data/`.
- The **picture** is `plots/`.
- The **prose** is `-draft.qmd`, assembled into `-publish.qmd`.

If those five disagree, the disagreement is the finding, and it belongs in the
workbench.
