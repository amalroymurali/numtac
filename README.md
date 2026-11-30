# numtac — a notebook for a long computational study

A chapter here is not a document. It is a pipeline of six stage files in one
folder, plus three folders that hold what the study actually produced:

```
chapter01/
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

Every stage file ships with one sentence stating its purpose. That sentence is
a placeholder: the stage is empty until it is replaced by real material.

**If you are an agent, read [`AGENTS.md`](AGENTS.md) instead of this file.** It
carries the rules, the stage definitions and the recipes. This file is the
human introduction.

## Getting started

```sh
cp -R numtac my-study
cd my-study
quarto render
```

That builds `_site/chapter01/chapter01-instruct.html`. Then set the title: it
appears as `title:` in the YAML block of every chapter file.

To add a chapter, copy the folder and rename its six files:

```sh
cp -R chapter01 chapter02
cd chapter02
for f in chapter01-*.qmd; do mv "$f" "chapter02-${f#chapter01-}"; done
```

`project.render` is `chapter*/*.qmd`, so any `chapterNN/` folder is picked up
automatically.

## The six stages

| suffix | stage | holds |
|---|---|---|
| `-instruct` | instruction | what must be done: data, figures, conventions, what is out of scope |
| `-workbench` | log | decisions, edit log, current status, surprises, schedule |
| `-results` | results | figures, tables, measured numbers, each with its provenance |
| `-draft` | draft | interpretation, argument, caveats |
| `-publish` | publish | draft + results in reading order |
| `-present` | present | the same content reduced to slides or a handout |

```
instruct ──► workbench ──► results ──► draft ──► publish ──► present
                            └───────────┴────────┘
                              (publish = results + draft)
```

The split that matters is `results` versus `draft`: what came out of the runs,
and what you say about it. Keeping them apart is what lets the prose be
rewritten without touching a number, and a number be corrected without
rewriting the prose.

## The three folders

| folder | holds | who writes it |
|---|---|---|
| `code/` | the script that turns `data/` into `plots/` | the agent, regenerated on demand |
| `data/` | the reduced dump (`npz`, `csv`, …) the figure was drawn from | the extraction step |
| `plots/` | the figures: PNG, interactive HTML, `.pvsm` | the plotting step |

`data/` is the number that must survive: if a figure is questioned, the answer
is re-derived from the dump. `code/` is ammunition, kept so a figure can be
traced back to the transform, never hand-edited as a deliverable. `plots/` is
what a reader sees, one folder per chapter, never a second one anywhere.

## What the notebook does not carry

- **No theme.** The documents declare only `title` and `format: html`, so the
  notebook renders anywhere. A house style is added by whoever adopts it, by
  pointing `theme:`/`css:` at it in the document YAML or in a shared
  `_quarto.yml`.
- **No build output.** Everything renders into `_site/`, which is ignored by
  git. No `_files` folder ever sits beside a `.qmd`.
- **No study content.** `code/`, `data/` and `plots/` hold only a `.gitkeep`
  so the empty folders survive a clone.

## Sharing it

The folder is self-contained: `cp -R numtac anywhere/` and it renders, at any
depth, on any machine with Quarto. Nothing outside the folder is referenced.

What travels with it:

| file | for |
|---|---|
| `README.md` | a person |
| `AGENTS.md` | an agent: rules, stage definitions, recipes |
| `CLAUDE.md` | a pointer, for agents that look for that filename first |
| `_quarto.yml` | the build: `_site/`, `chapter*/*.qmd` |
| `.gitignore` | `_site/`, `.DS_Store`, stray `*_files/` |
| `chapter01/` | the worked example: six stage files, three empty folders |

The conventions that make it work — one `plots/` per chapter, append-only
workbench, every figure naming its dump, nothing beside the six stages — are
stated in `AGENTS.md` as rules an agent can follow and a reviewer can check.
