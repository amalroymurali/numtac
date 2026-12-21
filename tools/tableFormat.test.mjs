import test from 'node:test'
import assert from 'node:assert/strict'
import { formatTableAt, formatTables } from '../src/lib/editor/tableFormat.ts'

test('pads a simple pipe table so every pipe lines up and is idempotent', () => {
  const input = [
    '| Name | Value |',
    '| --- | --- |',
    '| alpha | 1 |',
    '| b | 22 |',
  ].join('\n')
  const expected = [
    '| Name  | Value |',
    '| ----- | ----- |',
    '| alpha | 1     |',
    '| b     | 22    |',
  ].join('\n')
  assert.equal(formatTables(input), expected)
  assert.equal(formatTables(expected), expected)
})

test('preserves alignment colons and fills the separator to the column width', () => {
  const input = [
    '| left | right | center |',
    '| :--- | ---: | :---: |',
    '| a | b | c |',
  ].join('\n')
  const expected = [
    '| left | right | center |',
    '| :--- | ----: | :----: |',
    '| a    | b     | c      |',
  ].join('\n')
  assert.equal(formatTables(input), expected)
})

test('does not split escaped pipes or inline code pipes', () => {
  const input = [
    '| Expr | Note |',
    '| --- | --- |',
    '| a \\| b | x |',
    '| `a|b` | y |',
  ].join('\n')
  const expected = [
    '| Expr   | Note |',
    '| ------ | ---- |',
    '| a \\| b | x    |',
    '| `a|b`  | y    |',
  ].join('\n')
  assert.equal(formatTables(input), expected)
})

test('leaves frontmatter and fenced code blocks untouched', () => {
  const input = [
    '---',
    'title: "a | b"',
    '---',
    '',
    '```',
    '| A | B |',
    '| --- | --- |',
    '| x | y |',
    '```',
    '',
    '~~~markdown',
    '| A | B |',
    '| --- | --- |',
    '~~~',
    '',
  ].join('\n')
  assert.equal(formatTables(input), input)
})

test('returns a document without tables unchanged', () => {
  const input = '# Heading\n\nJust prose with a | pipe.\n'
  assert.equal(formatTables(input), input)
})

test('keeps leading indentation on an indented table', () => {
  const input = [
    '  | A | B |',
    '  | --- | --- |',
    '  | x | y |',
  ].join('\n')
  const expected = [
    '  | A   | B   |',
    '  | --- | --- |',
    '  | x   | y   |',
  ].join('\n')
  assert.equal(formatTables(input), expected)
})

test('formatTableAt returns the edit for the table under the cursor only', () => {
  const doc = [
    'intro | text',
    '',
    '| Name | Value |',
    '| --- | --- |',
    '| alpha | 1 |',
    '| b | 22 |',
    '',
    'outro',
  ].join('\n')
  const edit = formatTableAt(doc, doc.indexOf('alpha'))
  assert.ok(edit, 'expected an edit for the table under the cursor')
  assert.equal(edit.from, doc.indexOf('| Name | Value |'))
  assert.equal(
    edit.insert,
    ['| Name  | Value |', '| ----- | ----- |', '| alpha | 1     |', '| b     | 22    |'].join('\n'),
  )
  assert.equal(formatTableAt(doc, 2), null, 'cursor outside a table must not edit')
  const aligned = formatTables(doc)
  assert.equal(formatTableAt(aligned, aligned.indexOf('alpha')), null, 'aligned table needs no edit')
})

test('keeps the blockquote prefix on a quoted table', () => {
  const input = [
    '> | A | B |',
    '> | --- | --- |',
    '> | x | y |',
  ].join('\n')
  const expected = [
    '> | A   | B   |',
    '> | --- | --- |',
    '> | x   | y   |',
  ].join('\n')
  assert.equal(formatTables(input), expected)
})

test('aligns a borderless pipe table without adding outer pipes', () => {
  const input = [
    'a | b',
    '--- | ---',
    'long | c',
  ].join('\n')
  const expected = [
    'a    | b',
    '---- | ---',
    'long | c',
  ].join('\n')
  assert.equal(formatTables(input), expected)
})
