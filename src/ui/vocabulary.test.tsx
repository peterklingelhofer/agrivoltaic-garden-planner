import { act } from 'react'
import { beforeEach, describe, expect, it } from 'bun:test'
import { loadCitations } from '../data/citations'
import type { OverlayChannel } from '../state/slices'
import { getAppState, resetAppStore, useAppStore } from '../state/store'
import type { CropFavoringTracking } from '../types/pv'
import { degrees, degreesLatitude } from '../types/units'
import { ArrayPanel } from './ArrayPanel'
import { GroundPanel } from './BedPanel'
import { OverlayPanel } from './OverlayPanel'
import { SimPanel } from './SimPanel'
import { mount, type Harness } from './testkit'

/**
 * Why this file exists.
 *
 * DLI, mol/m²/d, RSR, sky view factor, Tregenza and Reinhart mean nothing to a beginner unless
 * something on screen says what they are. What is asserted here isn't the wording, which is free
 * to improve, but that the term and the words for it are on screen together, in the panel where the
 * term appears
 */

beforeEach(async () => {
  resetAppStore()
  // loaded before any mount, so the registry reaches the crop-favoring help's SourceLink inside
  // the mount's act and its label is there by the time a test reads it
  await loadCitations()
})

const GLOSSED: readonly (readonly [OverlayChannel, readonly string[]])[] = [
  ['dli', ['DLI', 'mol/m²/d']],
  ['rsr', ['RSR', 'open sky']],
  ['sky-view-factor', ['Sky view factor', 'sky']],
  ['rain', ['Rain reaching the ground', 'open ground']],
]

describe('the editor explains its own vocabulary where the vocabulary appears', () => {
  /**
   * The gloss sits in the info tip beside the channel control: it's a definition of a term, which
   * is the one kind of thing that may stay hidden until asked for. What must hold is that it is
   * THERE and says the same words, so this opens the tip and asserts them
   */
  it('says what the selected overlay channel measures, in words, when asked', async () => {
    for (const [channel, terms] of GLOSSED) {
      useAppStore.getState().setOverlay({ channel })
      const harness = await mount(<OverlayPanel />)
      expect(harness.find('info-overlay-channel-bubble')).toBeNull()
      await harness.click('info-overlay-channel')
      const help = harness.get('info-overlay-channel-bubble').textContent ?? ''
      for (const term of terms) expect(help, `${channel}: ${term}`).toContain(term)
      // the acronym is kept: an expert is entitled to recognize it
      expect(harness.get('control-overlay-channel').textContent).toContain('Daily light integral')
      await harness.unmount()
    }
  })

  /**
   * Every bake sets the sky subdivision, the substep count and the frame budget from a hardcoded
   * table, so the panel has no controls for them and says in a sentence what the run does. This
   * asserts the sentence is there and that the controls aren't.
   *
   * The quick check went the same way, and for the same reason one rung up: it was
   * a second answer offered beside the one to trust, and a grower had to choose between them
   * without being told the choice could move a crop in or out of their plan. So the button is
   * gone and the panel offers one light check, which is asserted here
   */
  it("offers one light check, and no setting it won't honor", async () => {
    const harness = await mount(<SimPanel />)
    expect(harness.find('control-sim-subdivision')).toBeNull()
    expect(harness.find('control-sim-substeps')).toBeNull()
    expect(harness.find('control-sim-frame-budget')).toBeNull()
    expect(harness.find('action-sim-preview')).toBeNull()
    expect(harness.find('action-sim-final')).not.toBeNull()

    const quality = harness.get('readout-sim-quality').textContent ?? ''
    expect(quality).toMatch(/squares/i)
    expect(quality).toMatch(/sun's path/i)
    // and the sun-direction gloss waits for a raster, because until then no count is on screen
    expect(harness.find('readout-sim-sun-directions-help')).toBeNull()
    await harness.unmount()
  })
})

/**
 * The editor speaks the same language as the questions that lead into it.
 *
 * The guided questions read "What would you like to grow?" and "A rough rectangle is enough".
 * Two inches to the right the same app said "Load catalog", "Load evidence", "Gizmo", "Row
 * pitch", "Close polygon" and "Backend: WebGL2 shadow maps (baseline)". One product, two voices,
 * and the second one is the half a beginner is left alone with.
 *
 * This asserts the rule. It doesn't assert the wording, the way the tests above do: a control's LABEL is
 * in the reader's words, and the trade term it replaced is still somewhere on the panel for
 * whoever came with specs to copy from. Deleting the terms would have been the other failure
 */
describe('the editor speaks the same language as the questions that led into it', () => {
  const labelsOf = (harness: { readonly container: HTMLElement }): string =>
    [...harness.container.querySelectorAll('.field-label, .action, .panel-head h2, .panel-head h3')]
      .map((el) => el.textContent ?? '')
      .join(' | ')

  it('asks for the panels in words, and keeps the trade terms in the tip', async () => {
    const harness = await mount(<ArrayPanel />)
    const labels = labelsOf(harness)
    for (const jargon of [
      'Row pitch',
      'Collector width',
      'Clearance height',
      'Surface azimuth',
      'Module nameplate',
      'Modules per row',
      'Gizmo',
    ]) {
      expect(labels, jargon).not.toContain(jargon)
    }
    expect(labels).toContain('Row spacing, center to center')
    expect(labels).toContain('Headroom underneath')

    // an installer with a datasheet is still entitled to recognize every one of them
    await harness.click('info-array-gcr')
    const tip = harness.get('info-array-gcr-bubble').textContent ?? ''
    for (const term of ['module', 'collector width', 'pitch', 'clearance height', 'azimuth']) {
      expect(tip, term).toContain(term)
    }
    await harness.unmount()
  })

  /** Picks an option as a person does: the select takes the value, then a change event follows */
  const setSelect = async (harness: Harness, testId: string, value: string): Promise<void> => {
    const select = harness.get(testId) as HTMLSelectElement
    const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')?.set
    setter?.call(select, value)
    await act(async () => {
      select.dispatchEvent(new Event('change', { bubbles: true }))
    })
  }

  it('asks for backtracking in words, on the single-axis trackers only', async () => {
    const harness = await mount(<ArrayPanel />)
    const choose = (mode: string): Promise<void> =>
      setSelect(harness, 'control-array-tracking', mode)
    const isOn = (): boolean =>
      (harness.get('control-array-backtracking') as HTMLInputElement).checked

    // the starting array is a fixed tilt, which has no axis to turn back on
    expect(harness.find('control-array-backtracking')).toBeNull()
    await choose('single-axis-horizontal-ns')
    expect(labelsOf(harness)).toContain("Turn back at low sun so the rows don't shade each other")
    expect(isOn()).toBe(true)
    await harness.click('control-array-backtracking')
    const tracker = getAppState().plot?.arrays[0]?.tracker
    if (tracker?.mode !== 'single-axis-horizontal-ns') throw new Error('single-axis-horizontal-ns')
    expect(tracker.backtracking).toBe(false)

    // the tilted axis and the crop-favoring one have the switch too, and dual axis has nothing to
    // turn back
    for (const mode of ['single-axis-tilted', 'single-axis-crop-favoring']) {
      await choose(mode)
      expect(isOn(), mode).toBe(true)
    }
    await choose('dual-axis')
    expect(harness.find('control-array-backtracking')).toBeNull()

    // the trade term stays in the tip, for whoever came with a datasheet
    await harness.click('info-array-gcr')
    expect(harness.get('info-array-gcr-bubble').textContent).toContain('backtracking')
    await harness.unmount()
  })

  /**
   * The crop-favoring setting has one choice of its own, the hours the panels stand edge-on to
   * the sun, and it's asked in words with three answers. A pick writes its two stored hours and
   * leaves every other field as it was. Only that setting shows the choice
   */
  it('asks for the crop-favoring hours in words, and a pick writes its two stored hours', async () => {
    const harness = await mount(<ArrayPanel />)
    const choose = (mode: string): Promise<void> =>
      setSelect(harness, 'control-array-tracking', mode)
    const hoursSelect = (): HTMLSelectElement =>
      harness.get('control-array-crop-hours') as HTMLSelectElement
    const choices = (): readonly string[] =>
      [...hoursSelect().options].map((option) => option.textContent ?? '')
    const shown = (): string | null => hoursSelect().selectedOptions[0]?.textContent ?? null
    const chooseHours = async (label: string): Promise<void> => {
      const option = [...hoursSelect().options].find((candidate) => candidate.textContent === label)
      if (option === undefined) throw new Error(`no hours choice named ${label}`)
      await setSelect(harness, 'control-array-crop-hours', option.value)
    }
    const tracker = (): CropFavoringTracking => {
      const stored = getAppState().plot?.arrays[0]?.tracker
      if (stored?.mode !== 'single-axis-crop-favoring') throw new Error('single-axis-crop-favoring')
      return stored
    }

    // no other tracker has the choice, and the starting array is a fixed tilt
    expect(harness.find('control-array-crop-hours')).toBeNull()
    expect(harness.find('readout-array-crop-hours-help')).toBeNull()
    await choose('single-axis-horizontal-ns')
    expect(harness.find('control-array-crop-hours')).toBeNull()

    await choose('fixed')
    await choose('single-axis-crop-favoring')
    expect(labelsOf(harness)).toContain('Hours the panels stand edge-on to the sun')
    expect(choices()).toEqual(['Before 11 and after 3', 'Mornings until 10', 'All day'])
    expect(harness.find('control-array-backtracking')).not.toBeNull()
    expect(harness.find('control-array-max-rotation')).not.toBeNull()
    const rowsDeg = getAppState().plot?.arrays[0]?.geometry.rowAzimuthDeg
    const first = {
      mode: 'single-axis-crop-favoring',
      axisTiltDeg: 0,
      axisAzimuthDeg: rowsDeg,
      maxRotationDeg: 55,
      backtracking: true,
      trackFromSolarHour: 11,
      trackUntilSolarHour: 15,
    }
    expect(tracker()).toEqual(first)
    expect(shown()).toBe('Before 11 and after 3')

    const help = harness.get('readout-array-crop-hours-help').textContent ?? ''
    expect(help).toContain('edge-on')
    expect(help).toContain('solar time')
    expect(harness.get('action-source-jump-valle2017-controlled-tracking').textContent).toBe(
      'Valle et al. 2017',
    )
    // the poses the sky's light is computed in are a limit of the model, so they stay on the face.
    // The counts are written out here, so a change to `FINAL_OPTIONS.trackerSkyPoses` or
    // `FINAL_OPTIONS.maxSkyPoseCount` fails this test and sends the measured figures back for a
    // check
    const sky = harness.get('readout-array-crop-hours-sky').textContent ?? ''
    expect(sky).toContain('18 poses')
    expect(sky).toContain('north-south rows')
    expect(sky).toContain('within 0.2%')
    expect(sky).toContain('at most 64 poses on a plot')
    expect(sky).toContain('5 steps within 1.1%')

    await chooseHours('Mornings until 10')
    expect(tracker()).toEqual({ ...first, trackFromSolarHour: 10, trackUntilSolarHour: 24 })
    expect(shown()).toBe('Mornings until 10')
    await chooseHours('All day')
    expect(tracker()).toEqual({ ...first, trackFromSolarHour: 12, trackUntilSolarHour: 12 })
    expect(shown()).toBe('All day')

    // the menu writes presets only, so hours no preset holds reach a design another way. They
    // show as a fourth choice, so the menu never names hours the panels don't keep, and a pick of
    // a preset replaces them
    const array = getAppState().plot?.arrays[0]
    if (array === undefined) throw new Error('no array')
    await act(async () => {
      getAppState().upsertArray({
        ...array,
        tracker: { ...tracker(), trackFromSolarHour: 9, trackUntilSolarHour: 17 },
      })
    })
    expect(shown()).toBe('Other hours')
    expect(choices()).toHaveLength(4)
    await chooseHours('Mornings until 10')
    expect(tracker()).toEqual({ ...first, trackFromSolarHour: 10, trackUntilSolarHour: 24 })
    expect(choices()).toHaveLength(3)

    // a first hour at or past the second leaves no hours to follow the sun in, so the pair is
    // "All day" whatever its two numbers are
    await act(async () => {
      getAppState().upsertArray({
        ...array,
        tracker: { ...tracker(), trackFromSolarHour: 11, trackUntilSolarHour: 3 },
      })
    })
    expect(shown()).toBe('All day')
    expect(choices()).toHaveLength(3)
    await harness.unmount()
  })

  /**
   * The horizontal tracker and the crop-favoring one are the same tracker with and without the
   * hours, so a grower who tuned one doesn't tune it again. The axis is set to 160 degrees here,
   * which differs from the rows, so a switch that read it from the rows again would change it
   */
  it('keeps the stop, the backtracking and the axis between the horizontal and crop-favoring trackers', async () => {
    const harness = await mount(<ArrayPanel />)
    const choose = (mode: string): Promise<void> =>
      setSelect(harness, 'control-array-tracking', mode)
    const stored = (): unknown => getAppState().plot?.arrays[0]?.tracker
    const rowsDeg = getAppState().plot?.arrays[0]?.geometry.rowAzimuthDeg

    await choose('single-axis-horizontal-ns')
    await harness.type('control-array-max-rotation', '60')
    await harness.click('control-array-backtracking')
    const array = getAppState().plot?.arrays[0]
    const tuned = array?.tracker
    if (array === undefined || tuned?.mode !== 'single-axis-horizontal-ns') {
      throw new Error('single-axis-horizontal-ns')
    }
    await act(async () => {
      getAppState().upsertArray({ ...array, tracker: { ...tuned, axisAzimuthDeg: degrees(160) } })
    })
    const horizontal = {
      mode: 'single-axis-horizontal-ns',
      axisTiltDeg: 0,
      axisAzimuthDeg: 160,
      maxRotationDeg: 60,
      backtracking: false,
    }
    expect(stored()).toEqual(horizontal)

    // toward the crop-favoring tracker it adds the default hours
    await choose('single-axis-crop-favoring')
    expect(stored()).toEqual({
      ...horizontal,
      mode: 'single-axis-crop-favoring',
      trackFromSolarHour: 11,
      trackUntilSolarHour: 15,
    })
    expect(harness.find('control-array-crop-hours')).not.toBeNull()

    // and back, which drops them
    await choose('single-axis-horizontal-ns')
    expect(stored()).toStrictEqual(horizontal)
    expect(harness.find('control-array-crop-hours')).toBeNull()

    // every other change starts over, going to the tilted tracker and coming from it
    await choose('single-axis-crop-favoring')
    await choose('single-axis-tilted')
    const afresh = {
      mode: 'single-axis-tilted',
      axisTiltDeg: 20,
      axisAzimuthDeg: rowsDeg,
      maxRotationDeg: 55,
      backtracking: true,
    }
    expect(stored()).toEqual(afresh)
    await harness.type('control-array-max-rotation', '40')
    await choose('single-axis-crop-favoring')
    expect(stored()).toEqual({
      ...afresh,
      mode: 'single-axis-crop-favoring',
      axisTiltDeg: 0,
      trackFromSolarHour: 11,
      trackUntilSolarHour: 15,
    })
    await harness.unmount()
  })

  /**
   * A sloped axis has its low end toward its azimuth, so the tilted tracker's axis starts along the
   * rows in the way that looks to the equator. Rows that run east to west look to it neither way
   * and keep their own direction, and the level axis starts in the rows' own direction
   */
  it("starts the tilted tracker's axis along the rows, with its low end toward the equator", async () => {
    const harness = await mount(<ArrayPanel />)
    const choose = (mode: string): Promise<void> =>
      setSelect(harness, 'control-array-tracking', mode)
    // sets the rows, starts the tracker over from the fixed tilt, and reads the axis it seeds
    const seeded = async (rowsDeg: number, mode: string): Promise<number | undefined> => {
      const array = getAppState().plot?.arrays[0]
      if (array === undefined) throw new Error('no array')
      await act(async () => {
        getAppState().upsertArray({
          ...array,
          geometry: { ...array.geometry, rowAzimuthDeg: degrees(rowsDeg) },
        })
      })
      await choose('fixed')
      await choose(mode)
      const tracker = getAppState().plot?.arrays[0]?.tracker
      return tracker !== undefined && 'axisAzimuthDeg' in tracker
        ? tracker.axisAzimuthDeg
        : undefined
    }

    // the store's own place is at 42 degrees north
    for (const [rowsDeg, axisDeg] of [
      [0, 180],
      [180, 180],
      [45, 225],
      [135, 135],
      [90, 90],
      [270, 270],
    ] as const) {
      expect(await seeded(rowsDeg, 'single-axis-tilted'), `north, rows ${String(rowsDeg)}`).toBe(
        axisDeg,
      )
    }
    expect(await seeded(0, 'single-axis-horizontal-ns'), 'north, level axis, rows 0').toBe(0)

    await act(async () => {
      getAppState().setLocation(
        { ...getAppState().location, latitudeDeg: degreesLatitude(-33.87) },
        'south',
      )
    })
    for (const [rowsDeg, axisDeg] of [
      [180, 0],
      [0, 0],
    ] as const) {
      expect(await seeded(rowsDeg, 'single-axis-tilted'), `south, rows ${String(rowsDeg)}`).toBe(
        axisDeg,
      )
    }
    await harness.unmount()
  })

  it('names the drawing buttons after what they draw, with no geometry in the name', async () => {
    const harness = await mount(<GroundPanel />)
    const labels = labelsOf(harness)
    for (const jargon of ['Close polygon', 'Undo vertex', 'Draw plot boundary']) {
      expect(labels, jargon).not.toContain(jargon)
    }
    expect(labels).toContain('Close the shape')
    expect(labels).toContain('Undo the last corner')
    await harness.unmount()
  })
})
