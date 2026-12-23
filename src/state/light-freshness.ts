import { isPreciseLight } from '../sim/pipeline'
import type { GardenPlot } from '../types/garden'
import type { AppState } from './slices'

/**
 * Whether the light on screen was computed for the garden that is on screen.
 *
 * The daily light integral painted on the ground, the per-bed light the crop ranking reads and the
 * compliance checks are all outputs of a bake over one particular arrangement of panels and beds.
 * Nothing about them updates when that arrangement changes: dragging a panel two meters left moves
 * the panel and leaves every one of those figures describing where it used to be. Without this, the
 * editor would say `Simulation: ready` throughout, which is the one thing a tool built on "every
 * figure traces to something" must not do.
 *
 * DERIVED from the plot. The obvious alternative is a `lightStale` flag set by each action that
 * edits geometry, and this project has now been bitten twice by exactly that shape: a one-shot
 * flag that whoever adds the next edit path forgets to set, failing silently and looking like
 * something else entirely. A key computed from the plot can't be forgotten, because a new field
 * on an array joins it without anybody remembering to do anything
 */

/**
 * What the bake reads out of the plot, as one comparable string.
 *
 * A bed is its outline and nothing else: its name, its soil, its water and what is growing in it
 * are downstream of the light that falls on it, so an edit to one of them leaves a light standing
 * that can have taken minutes, and `autoRunKey` ranks again off the bed itself. An array or an
 * obstruction is included by spreading the object, with no field named individually, so a geometry
 * field added later is covered without a second edit here. An array's name and its power stay in
 * with it, because the compliance checks read both and are worked out when a bake lands.
 *
 * Key order decides the string, so an object rebuilt in a different order reads as a change that
 * didn't happen. That's the safe direction to be wrong in: it costs a re-bake nobody needed,
 * where the other direction costs a grower a figure that is quietly about a different garden
 */
export const lightGeometryKey = (plot: GardenPlot): string =>
  JSON.stringify({
    boundary: plot.boundary,
    northOffsetDeg: plot.northOffsetDeg,
    originOffsetM: plot.originOffsetM,
    groundCover: plot.groundCover,
    arrays: plot.arrays,
    obstructions: plot.obstructions,
    beds: plot.beds.map(({ id, footprint }) => ({ id, footprint })),
  })

/**
 * True when there's a light field to show AND the garden has moved out from under it.
 *
 * False while there's no field at all: that is "not computed yet", which the steps already
 * say for themselves and which is a different sentence from "computed, for something else"
 */
export const lightIsStale = (state: AppState): boolean => {
  if (state.raster.status !== 'ready' || state.plot === null) return false
  if (state.lightGeometry === null) return false
  return lightGeometryKey(state.plot) !== state.lightGeometry
}

/**
 * Whether the place is in, which every light run needs. A run asked for sooner puts an error in
 * place of the light on screen, and nothing starts another one once the place lands
 */
export const placeIsIn = (s: AppState): boolean =>
  s.site.status === 'ready' && s.weather.status === 'ready'

/**
 * Whether the garden is waiting for its first light: a place looked up, a bed to read the light
 * in, and no run yet. `error` is deliberately not `idle`, so a failed run isn't retried on a
 * timer. A guided apply, which carries the search's own per-bed light across without a
 * raster, counts as waiting, so the ranking it lands on is soon read off the full check.
 *
 * A canceled run stamps `lightGeometry` with the garden it was over (see `cancel`), and that
 * arrangement is then left alone until it changes: a cancel is an answer.
 *
 * Beside `lightIsStale`, separate from `useAutoLight`, because the store asks the same question
 * before it plants: a guided planting waits for the full check when either of these is true
 */
export const lightIsMissing = (s: AppState): boolean =>
  s.raster.status === 'idle' &&
  placeIsIn(s) &&
  s.plot !== null &&
  s.plot.beds.length > 0 &&
  (s.lightGeometry === null || s.lightGeometry !== lightGeometryKey(s.plot))

/**
 * Whether the precise check can start: over a current light from the light check, with the site
 * and the weather in, on a backend other than the CPU reference, which would take hours, and with
 * no precise check or layout search at work. The panel's button and `runPrecise` both ask it
 */
export const preciseIsOffered = (s: AppState): boolean =>
  s.raster.status === 'ready' &&
  !lightIsStale(s) &&
  !isPreciseLight(s.raster.value.quality) &&
  placeIsIn(s) &&
  s.options.backend !== 'cpu-reference' &&
  s.precise.status !== 'running' &&
  s.onboarding.designs.status !== 'loading'
