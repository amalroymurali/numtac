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

/** Shape of every error a command can reject with. */
export interface AppError {
  code: string
  message: string
}

export interface AppInfo {
  name: string
  version: string
  /** Closed-schema revision this build enforces. */
  schemaVersion: string
}

/** One of the six stage files, read verbatim from disk. */
export interface StageFile {
  path: string
  stage: string
  text: string
  bytes: number
  modifiedAtMs: number
}

export interface PreviewInfo {
  port: number
  baseUrl: string
}

/** A file under a chapter's `plots/` folder. */
export interface PlotEntry {
  /** Path relative to `plots/`, forward slashes. */
  name: string
  bytes: number
  modifiedAtMs: number
}

export function isAppError(value: unknown): value is AppError {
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

/** Reads one stage file of a chapter. Read-only. */
export async function readStageFile(
  chapterPath: string,
  stage: string,
): Promise<StageFile> {
  return invoke<StageFile>('read_stage_file', { chapterPath, stage })
}

/** Starts the loopback plot server for a study root. Idempotent per root. */
export async function startPreviewServer(root: string): Promise<PreviewInfo> {
  return invoke<PreviewInfo>('start_preview_server', { root })
}

export async function stopPreviewServer(): Promise<void> {
  return invoke<void>('stop_preview_server')
}

/** Lists the files under a chapter's `plots/` folder. */
export async function listPlots(chapterPath: string): Promise<PlotEntry[]> {
  if (!hasTauri()) {
    // Browser harness only: the Vite dev server mirrors the Rust plot routes.
    const chapter = chapterPath.split('/').filter(Boolean).pop() ?? ''
    const response = await fetch(`/plots/${encodeURIComponent(chapter)}/_index.json`)
    if (!response.ok) {
      throw { code: 'plotIndexUnavailable', message: 'plot index is not being served' }
    }
    return (await response.json()) as PlotEntry[]
  }
  return invoke<PlotEntry[]>('list_plots', { chapterPath })
}

function hasTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

/** Study root given on the command line, if any. */
export async function initialStudy(): Promise<string | null> {
  return invoke<string | null>('initial_study')
}

export async function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info')
}
