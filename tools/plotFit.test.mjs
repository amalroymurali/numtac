import test from 'node:test'
import assert from 'node:assert/strict'
import { computePlotFit } from '../src/lib/plotFit.ts'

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
