/** The six fixed stages of a chapter, in canonical order. */

export const STAGES = [
  'instruct',
  'workbench',
  'results',
  'draft',
  'publish',
  'present',
] as const

export type Stage = (typeof STAGES)[number]

export const STAGE_LABELS: Record<Stage, string> = {
  instruct: 'Instruct',
  workbench: 'Workbench',
  results: 'Results',
  draft: 'Draft',
  publish: 'Publish',
  present: 'Present',
}

export function isStage(value: string): value is Stage {
  return (STAGES as readonly string[]).includes(value)
}
