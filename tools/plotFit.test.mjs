import test from 'node:test'
import assert from 'node:assert/strict'
import { computePlotFit, parseFigureSize } from '../src/lib/plotFit.ts'

test('fits a landscape plot inside the screen without stretching', () => {
  const fit = computePlotFit(1000, 500, 1600, 1000)
  assert.deepEqual(fit, { width: 1000, height: 500, scale: 1.6 })
})

test('caps the magnification at 2x by default', () => {
  const fit = computePlotFit(600, 400, 1600, 1000)
  assert.equal(fit.scale, 2)
})

test('respects a per-figure data-fs-max cap', () => {
  const fit = computePlotFit(600, 400, 1600, 1000, 1.5)
  assert.equal(fit.scale, 1.5)
})

test('height constrains a tall plot', () => {
  const fit = computePlotFit(1000, 1000, 1600, 700)
  assert.equal(fit.scale, 0.7)
})

test('invalid caps and degenerate boxes fall back safely', () => {
  assert.equal(computePlotFit(600, 400, 1600, 1000, Number.NaN).scale, 2)
  assert.equal(computePlotFit(600, 400, 0, 0).scale, 1)
})

test('parses Quarto figure width, height and max-scale attributes', () => {
  assert.deepEqual(parseFigureSize('width=1100px height=1612px data-fs-max=1.5'), {
    width: 1100,
    height: 1612,
    max: 1.5,
  })
  assert.deepEqual(parseFigureSize('#fig-profile width="900"'), { width: 900 })
  assert.deepEqual(parseFigureSize('width=50%'), { width: undefined })
})

test('a tall Bokeh page is fitted by height', () => {
  const fit = computePlotFit(1100, 1612, 1920, 1080)
  assert.ok(Math.abs(fit.scale - 1080 / 1612) < 1e-9)
})
