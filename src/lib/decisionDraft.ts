import type { ValuePair } from './api'

/** Decision drafts written in the ScratchPad.
 *
 * A draft is a `## Decision draft` section with a `### What` and a `### Why`
 * subsection. What becomes the one line the Decisions table lists; Why is the
 * reasoning the viewer shows. Pushing a draft creates an unsigned PROPOSED
 * decision — signing is always the scientist's own click.
 */

export interface DecisionDraft {
  /** Offset of the `## Decision draft` heading. */
  start: number
  /** Offset just past the block. */
  end: number
  what: string
  why: string
  /** The optional `### Details` section. */
  details: string
  /** The quantities the draft chooses values for. */
  values: ValuePair[]
}

const HEADING = /^##\s+Decision draft\b/

/**
 * The block a new draft starts with; the caret goes under `### What`.
 *
 * The heading carries no time on purpose: a draft is not a decision, so it has
 * no decision time. The time that matters is stamped when the scientist signs,
 * rejects or postpones it.
 */
export function decisionTemplate(): string {
  return `\n\n## Decision draft\n\n### What\n\n### Why\n\n### Details\n\n### Values\n\n`
}

/** Offset in `template` just after `### What`, where typing should begin. */
export function whatOffset(template: string): number {
  const marker = '### What'
  const at = template.indexOf(marker)
  if (at < 0) return template.length
  const after = at + marker.length
  return after + (template.slice(after).match(/^\n\n/) ? 2 : 1)
}

function section(block: string, name: string): string {
  // The heading may carry its text on the same line — `### What Rerun …` is a
  // normal way to write it — so the remainder of that line is part of the
  // section, not a missing section.
  const heading = new RegExp(`^###\\s+${name}[ \\t]*(.*)$`, 'm')
  const match = block.match(heading)
  if (!match || match.index === undefined) return ''
  const inline = (match[1] ?? '').trim()
  const rest = block.slice(match.index + match[0].length)
  const next = rest.search(/^#{2,3}\s/m)
  const body = (next >= 0 ? rest.slice(0, next) : rest).trim()
  return [inline, body].filter((part) => part.length > 0).join('\n')
}

/** `- mesh.dx = 1.6 mm` lines, first `=` splits. */
export function valuesOf(text: string): ValuePair[] {
  const values: ValuePair[] = []
  for (const line of text.split('\n')) {
    const match = line.trim().match(/^-\s*(.+?)\s*=\s*(.+)$/)
    if (!match) continue
    const name = match[1].trim()
    const value = match[2].trim()
    if (!name || !value) continue
    values.push({ name, value })
  }
  return values
}

export function findDrafts(text: string): DecisionDraft[] {
  const drafts: DecisionDraft[] = []
  const lines = text.split('\n')
  let offset = 0
  let open: number | null = null

  const close = (end: number): void => {
    if (open === null) return
    const block = text.slice(open, end)
    drafts.push({
      start: open,
      end,
      what: section(block, 'What'),
      why: section(block, 'Why'),
      details: section(block, 'Details'),
      values: valuesOf(section(block, 'Values')),
    })
  }

  for (const line of lines) {
    if (HEADING.test(line)) {
      close(offset)
      open = offset
    } else if (/^##\s+/.test(line) && open !== null) {
      close(offset)
      open = null
    }
    offset += line.length + 1
  }
  close(text.length)
  return drafts
}

/** The draft the cursor sits in, or null. */
export function draftAt(text: string, cursor: number): DecisionDraft | null {
  return (
    findDrafts(text).find((draft) => cursor >= draft.start && cursor <= draft.end) ??
    null
  )
}

/** The first non-empty line of the What section. */
export function whatLine(what: string): string {
  return (
    what
      .split('\n')
      .map((line) => line.trim())
      .find((line) => line.length > 0) ?? ''
  )
}
