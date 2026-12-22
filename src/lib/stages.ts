/** The nine chapter panels, in canonical order. */

export const STAGES = [
  'instruct',
  'decisions',
  'scratchpad',
  'billboard',
  'dashboard',
  'results',
  'draft',
  'publish',
  'present',
] as const

export type Stage = (typeof STAGES)[number]

/** The seven panels backed by a `.qmd` file (Dashboard is HTML). */
export const TEXT_STAGES = [
  'instruct',
  'decisions',
  'scratchpad',
  'results',
  'draft',
  'publish',
  'present',
] as const

export type TextStage = (typeof TEXT_STAGES)[number]

export const STAGE_LABELS: Record<Stage, string> = {
  instruct: 'Instructions',
  decisions: 'Decisions',
  scratchpad: 'ScratchPad',
  billboard: 'BillBoard',
  dashboard: 'Dashboard',
  results: 'Results',
  draft: 'Draft',
  publish: 'Publish',
  present: 'Present',
}

export function isStage(value: string): value is Stage {
  return (STAGES as readonly string[]).includes(value)
}

export function isTextStage(value: Stage): value is TextStage {
  return (TEXT_STAGES as readonly string[]).includes(value)
}

/** The prose stages that carry a shared OpenCode pin. */
export const PINNED_STAGES = [
  'scratchpad',
  'results',
  'draft',
  'publish',
  'present',
] as const

export function isPinnedStage(stage: Stage): boolean {
  return (PINNED_STAGES as readonly Stage[]).includes(stage)
}

/** Stable per-chapter, per-stage key for an OpenCode pin. */
export function agentPinKey(chapterPath: string, stage: Stage): string {
  return `${chapterPath}::${stage}`
}

/** The prose stages the shared pane may write, and therefore must audit. */
export const AUDITED_STAGES = [
  'scratchpad',
  'results',
  'draft',
  'publish',
  'present',
] as const

export type AuditedStage = (typeof AUDITED_STAGES)[number]

export function isAuditedStage(value: Stage): value is AuditedStage {
  return (AUDITED_STAGES as readonly string[]).includes(value)
}

/**
 * The stages that share the OpenCode pane. Decisions is deliberately absent:
 * it keeps its own console and signed log.
 */
export function isProseStage(value: Stage): value is TextStage {
  return isTextStage(value) && value !== 'decisions'
}
