import test from 'node:test'
import assert from 'node:assert/strict'
import { buildOutlineWithFigures, parseFigures, parseHeadings } from '../src/lib/outline.ts'

test('extracts Markdown plot and image figures, skipping fenced code', () => {
  const text = [
    '---',
    'title: Figures',
    '---',
    '# Results',
    'Intro',
    '![Velocity profile](plots/velocity-profile.html){#fig-velocity}',
    '![Mesh](plots/mesh-schematic.svg){width=560px}',
    '```md',
    '![Not a figure](plots/hidden.html)',
    '```',
    '<iframe src="plots/raw.html" title="Raw plot" width="900" height="500"></iframe>',
  ].join('\n')
  const figures = parseFigures(text)
  assert.deepEqual(
    figures.map((figure) => [figure.kind, figure.label, figure.source, figure.line]),
    [
      ['plot', 'Velocity profile', 'plots/velocity-profile.html', 6],
      ['image', 'Mesh', 'plots/mesh-schematic.svg', 7],
      ['plot', 'Raw plot', 'plots/raw.html', 11],
    ],
  )
})

test('places figures under the nearest preceding heading in document order', () => {
  const text = [
    '# One',
    '![First plot](plots/a.html)',
    '## Sub',
    '![Second image](plots/b.png)',
    '# Two',
    '![Third plot](plots/c.html)',
  ].join('\n')
  const nodes = buildOutlineWithFigures(parseHeadings(text), parseFigures(text))
  assert.equal(nodes.length, 2)
  assert.equal(nodes[0].text, 'One')
  assert.equal(nodes[0].children[0].kind, 'plot')
  assert.equal(nodes[0].children[0].text, 'First plot')
  assert.equal(nodes[0].children[1].text, 'Sub')
  assert.equal(nodes[0].children[1].children[0].kind, 'image')
  assert.equal(nodes[1].children[0].text, 'Third plot')
})

test('figures before any heading become root outline rows', () => {
  const text = '![Loose](plots/loose.png)\n# Later'
  const nodes = buildOutlineWithFigures(parseHeadings(text), parseFigures(text))
  assert.equal(nodes[0].kind, 'image')
  assert.equal(nodes[1].text, 'Later')
})
