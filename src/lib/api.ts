// Typed bridge to the Rust backend.
//
// Every command name and payload shape here is mirrored by a `#[tauri::command]`
// in src-tauri/src/commands.rs. Keep the two in lockstep — see
// docs/commands.md for the contract.

import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'

/** Reasons a chapter folder can fail the closed-schema check. */
export type ViolationKind =
  | 'missingFile'
  | 'missingDir'
  | 'unexpectedEntry'
  | 'wrongType'
  | 'unreadable'

export interface Violation {
  /** Path relative to the chapter root. */
  path: string
  kind: ViolationKind
  detail: string
}

export type ChapterStatus =
  | { state: 'valid' }
  | { state: 'invalid'; violations: Violation[] }

export interface ChapterEntry {
  /** Folder name, e.g. `chapter-01`. */
  id: string
  /** 1-based sort position derived from the folder name when possible. */
  ordinal: number
  path: string
  /** `title:` from the instruct.qmd YAML frontmatter, when present. */
  title: string | null
  status: ChapterStatus
}

export interface StudyIndex {
  root: string
  name: string
  chapters: ChapterEntry[]
  /** Non-fatal observations about the study root itself. */
  warnings: string[]
  scannedAtMs: number
}

export interface StudyError {
  code: string
  message: string
}

export interface AppInfo {
  name: string
  version: string
  /** Closed-schema revision this build enforces. */
  schemaVersion: string
}

export function isStudyError(value: unknown): value is StudyError {
  return (
    typeof value === 'object' &&
    value !== null &&
    'code' in value &&
    'message' in value
  )
}

/** Opens the native macOS folder picker. Returns null when cancelled. */
export async function pickStudyRoot(): Promise<string | null> {
  const selected = await open({
    directory: true,
    multiple: false,
    title: 'Choose a NumTacStudio study root',
  })
  return typeof selected === 'string' ? selected : null
}

/** Validates the study root and indexes its chapters. */
export async function openStudy(path: string): Promise<StudyIndex> {
  return invoke<StudyIndex>('open_study', { path })
}

export async function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info')
}
