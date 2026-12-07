/** Turns an unknown thrown value (Tauri rejects with plain objects) into text. */

export interface ErrorLike {
  code?: string
  message?: string
}

export function isErrorLike(value: unknown): value is ErrorLike {
  return typeof value === 'object' && value !== null && 'message' in value
}

export function describeError(cause: unknown): string {
  if (typeof cause === 'string') return cause
  if (isErrorLike(cause)) {
    return cause.code ? `${cause.message} (${cause.code})` : String(cause.message)
  }
  if (cause instanceof Error) return cause.message
  return String(cause)
}

/** The backend error code, when the rejection came from a Tauri command. */
export function errorCode(cause: unknown): string | null {
  return isErrorLike(cause) ? (cause.code ?? null) : null
}
