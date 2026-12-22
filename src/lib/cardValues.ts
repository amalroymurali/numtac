// Values-only validation shared by the card composer, the BillBoard view and
// the demo harness. The Rust backend mirrors these rules in `billboard.rs`.

import type { CardRow } from './api'

const LATEX_MARKERS = [
  '\\frac',
  '\\sqrt',
  '\\sum',
  '\\int',
  '\\prod',
  '\\log',
  '\\exp',
  '\\sin',
  '\\cos',
  '\\tan',
  '\\cdot',
  '\\times',
  '\\left',
  '\\right',
]

const RELATION_OPERATORS = [
  '=',
  ':=',
  '→',
  '->',
  '=>',
  '⇒',
  '≈',
  '≡',
  '≠',
  '≤',
  '≥',
  '<=',
  '>=',
  '!=',
]

const FUNCTION_NAMES = [
  'log10',
  'log',
  'ln',
  'sqrt',
  'exp',
  'sin',
  'cos',
  'tan',
  'mean',
  'sum',
  'min',
  'max',
  'abs',
  'median',
  'std',
]

function stripParentheticalNotes(value: string): string | null {
  const chars = [...value]
  let out = ''
  let index = 0
  while (index < chars.length) {
    const ch = chars[index]
    if (ch === '(') {
      const isNote = out.length === 0 || /\s/.test(out[out.length - 1] ?? '')
      let depth = 0
      let close = -1
      for (let offset = 0; index + offset < chars.length; offset += 1) {
        const candidate = chars[index + offset]
        if (candidate === '(') depth += 1
        else if (candidate === ')') {
          depth -= 1
          if (depth === 0) {
            close = index + offset
            break
          }
        }
      }
      if (close < 0) return null
      if (isNote) {
        out += ' '
      } else {
        out += chars.slice(index, close + 1).join('')
      }
      index = close + 1
    } else if (ch === ')') {
      return null
    } else {
      out += ch
      index += 1
    }
  }
  return out
}

function hasFormulaFunction(text: string): boolean {
  const lower = text.toLowerCase()
  if (lower.includes('np.')) return true
  for (const name of FUNCTION_NAMES) {
    let from = 0
    while (true) {
      const at = lower.indexOf(name, from)
      if (at < 0) break
      from = at + name.length
      const before = at === 0 ? '' : lower[at - 1]
      if (before && /[a-z0-9_.]/.test(before)) continue
      let after = from
      while (after < lower.length && /\s/.test(lower[after])) after += 1
      if (after < lower.length && lower[after] === '(') return true
    }
  }
  return false
}

function hasArithmetic(text: string): boolean {
  const chars = [...text]
  let start = 0
  while (start < chars.length && /\s/.test(chars[start])) start += 1
  if (chars[start] === '+' || chars[start] === '-') start += 1
  let masked = ''
  for (let index = start; index < chars.length; index += 1) {
    const ch = chars[index]
    if (
      (ch === '+' || ch === '-') &&
      index >= 2 &&
      (chars[index - 1] === 'e' || chars[index - 1] === 'E') &&
      /[0-9]/.test(chars[index - 2] ?? '')
    ) {
      continue
    }
    masked += ch
  }
  if (masked.includes('+')) return true
  if (masked.includes('*')) return true
  const spaced = masked.split(/\s+/).join(' ')
  if (spaced.includes(' - ') || spaced.includes(' − ')) return true
  if (spaced.includes(' / ')) return true
  if (spaced.includes(' % ')) return true
  if (/\d\/\d/.test(masked)) return true
  return false
}

/** Why a card value is not a concrete value, or null when it is acceptable. */
export function valueFormulaError(value: string): string | null {
  const trimmed = value.trim()
  if (!trimmed) return null
  const withoutNotes = stripParentheticalNotes(trimmed)
  if (withoutNotes === null) {
    return 'has unbalanced parentheses that look like an expression'
  }
  const text = withoutNotes.trim()
  if (!text) return null
  if (text.includes('^{') || LATEX_MARKERS.some((marker) => text.includes(marker))) {
    return 'uses LaTeX formula notation'
  }
  if (RELATION_OPERATORS.some((operator) => text.includes(operator))) {
    return 'contains an equation or assignment'
  }
  if (
    text.includes('//') ||
    text.includes('**') ||
    text.includes('×') ||
    text.includes('÷')
  ) {
    return 'contains arithmetic or code operators'
  }
  if (hasFormulaFunction(text)) return 'contains a function or calculation'
  if (hasArithmetic(text)) return 'contains an arithmetic expression'
  return null
}

/** One message per offending row, suitable for the card and composer. */
export function cardValueErrors(rows: CardRow[]): string[] {
  const errors: string[] = []
  for (const row of rows) {
    const reason = valueFormulaError(row.value)
    if (reason) {
      errors.push(`values only: "${row.variable}" = "${row.value}" ${reason}`)
    }
  }
  return errors
}
