import { act } from 'react'
import { afterEach, beforeEach, describe, expect, it } from 'bun:test'
import { vi } from '../../test/vi'
import { undo } from '../state/history'
import { candidatesFor } from '../recommend/design'
import { siteFixture } from '../recommend/testkit'
import { ready } from '../state/slices'
import { getAppState, resetAppStore, useAppStore } from '../state/store'
import { designScenarioFixture, scenarioSetFixture } from '../state/testkit'
import { fraction } from '../types/units'
import { LayoutPanel } from './LayoutPanel'
import { shadeBudgetNote } from './onboarding'
import { mount, type Harness } from './testkit'

/**
 * The panels step: the search first, then the layouts it landed as a tab row and one card, with the
 * scene showing whichever tab is open, on the step where the answer belongs
 */

beforeEach(() => {
  localStorage.clear()
  resetAppStore()
})

// a reset puts the data back and leaves the actions as they are, so the one test below that
// stands a stub in for the search has to put the real action back itself, or every store test
// that runs after it in the same process searches with the stub
const { suggestDesigns } = getAppState()
afterEach(() => {
  useAppStore.setState({ suggestDesigns })
})

const showResults = async (set = scenarioSetFixture()): Promise<Harness> => {
  await act(async () => {
    useAppStore.setState({
      onboarding: { ...getAppState().onboarding, designs: ready(set) },
    })
  })
  return mount(<LayoutPanel />)
}

/** The layouts, read off the row of tabs that names every one of them */
const tabbed = (harness: Harness): readonly string[] =>
  [
    ...harness.container.querySelectorAll<HTMLElement>('[data-testid^="action-onboarding-show-"]'),
  ].map((tab) => tab.dataset.archetype ?? '')

const shown = (harness: Harness): string | null =>
  harness.container
    .querySelector<HTMLElement>('[data-testid^="item-onboarding-scenario-"]')
    ?.getAttribute('data-archetype') ?? null

describe('the search', () => {
  it('runs from the one press at the top of the step and leaves the garden alone', async () => {
    const suggestDesigns = vi.fn(async () => {})
    useAppStore.setState((s) => ({ ...s, suggestDesigns }))
    const before = getAppState().plot
    const harness = await mount(<LayoutPanel />)
    expect(harness.get('action-layouts-search').textContent).toBe('Show me some layouts')
    expect(harness.find('list-onboarding-scenarios')).toBeNull()
    await harness.click('action-layouts-search')
    expect(suggestDesigns).toHaveBeenCalledTimes(1)
    expect(getAppState().plot).toEqual(before)
    // the array editor carries no second search press
    expect(harness.find('action-array-suggest')).toBeNull()
    await harness.unmount()
  })

  it('says so on the press while it works, and can be stopped', async () => {
    await act(async () => {
      useAppStore.setState({
        onboarding: { ...getAppState().onboarding, designs: { status: 'loading' } },
      })
    })
    const harness = await mount(<LayoutPanel />)
    const press = harness.get('action-layouts-search') as HTMLButtonElement
    expect(press.disabled).toBe(true)
    expect(press.textContent).toBe('Computing layouts...')
    // waiting is never a trap: it can be left, and the answers survive it
    await harness.click('action-onboarding-cancel')
    expect(getAppState().onboarding.designs.status).toBe('idle')
    expect((harness.get('action-layouts-search') as HTMLButtonElement).disabled).toBe(false)
    await harness.unmount()
  })
})

describe('the comparison', () => {
  it('names every layout in one row, the pick first and the open sky last', async () => {
    const harness = await showResults(scenarioSetFixture('balanced'))
    const names = tabbed(harness)
    expect(names[0]).toBe('balanced')
    expect(names[names.length - 1]).toBe('no-array-control')
    expect(new Set(names).size).toBe(names.length)
    expect(names).toHaveLength(4)
    await harness.unmount()
  })

  it('keeps every layout a tab', async () => {
    const harness = await showResults(scenarioSetFixture('balanced'))
    expect(tabbed(harness)).toContain('food-first')
    expect(tabbed(harness)).toContain('energy-first')
    await harness.unmount()
  })

  /**
   * One card at a time, chosen by its tab, and the scene shows that one: the preview follows the
   * tab. It never waits for a press of its own, which on a phone changed nothing that could
   * be seen. Leaving the step takes the preview with it
   */
  it('opens on the pick, previews the tab that is pressed, and clears the preview on unmount', async () => {
    const harness = await showResults(scenarioSetFixture('balanced'))
    expect(shown(harness)).toBe('balanced')
    expect(getAppState().previewArchetype).toBe('balanced')
    expect(harness.get('action-onboarding-show-balanced').getAttribute('aria-selected')).toBe(
      'true',
    )
    expect(harness.get('action-onboarding-show-balanced').dataset.recommended).toBe('true')
    expect(harness.get('action-onboarding-show-no-array-control').dataset.baseline).toBe('true')

    await harness.click('action-onboarding-show-no-array-control')
    expect(shown(harness)).toBe('no-array-control')
    expect(getAppState().previewArchetype).toBe('no-array-control')
    expect(harness.get('badge-onboarding-baseline').textContent).toMatch(/comparison/i)
    // no separate preview press: the tab is the preview
    expect(harness.find('action-onboarding-preview-no-array-control')).toBeNull()

    await harness.press('action-onboarding-show-no-array-control', 'Home')
    expect(shown(harness)).toBe('balanced')
    expect(getAppState().previewArchetype).toBe('balanced')

    await harness.unmount()
    expect(getAppState().previewArchetype).toBeNull()
    expect(getAppState().previewPlot).toBeNull()
  })

  /**
   * An edit of the garden takes the suggestion off the picture, and the card stays open. Its tab is
   * the way to have it drawn again, and it's the tab that's already open
   */
  it('draws a layout again when its tab is pressed after an edit, the open one too', async () => {
    const harness = await showResults(scenarioSetFixture('balanced'))
    await harness.type('control-panels-spacing', '6.5')
    expect(getAppState().previewArchetype).toBeNull()
    expect(shown(harness)).toBe('balanced')
    await harness.click('action-onboarding-show-balanced')
    expect(getAppState().previewArchetype).toBe('balanced')
    expect(getAppState().previewPlot?.arrays[0]?.geometry.pitchM).toBe(9)
    // drawing it writes nothing to the garden
    expect(getAppState().plot?.arrays[0]?.geometry.pitchM).toBe(6.5)

    await harness.type('control-panels-spacing', '7')
    await harness.click('action-onboarding-show-energy-first')
    expect(getAppState().previewArchetype).toBe('energy-first')
    await harness.unmount()
  })

  /** The garden on screen is the applied layout, so its own tab draws nothing over it */
  it('draws nothing over the garden for the tab of the layout that was applied', async () => {
    useAppStore.setState({
      onboarding: { ...getAppState().onboarding, appliedArchetype: 'balanced' },
    })
    const harness = await showResults(scenarioSetFixture('balanced'))
    expect(shown(harness)).toBe('balanced')
    expect(getAppState().previewArchetype).toBeNull()
    await harness.click('action-onboarding-show-energy-first')
    expect(getAppState().previewArchetype).toBe('energy-first')
    await harness.click('action-onboarding-show-balanced')
    expect(getAppState().previewArchetype).toBeNull()
    await harness.unmount()
  })

  /**
   * Undo also forgets which layout was applied, and the comparison mustn't answer that by drawing its
   * open card over the garden the press has just put back
   */
  it('leaves the garden drawn after an undo, with a layout applied before it', async () => {
    useAppStore.setState({
      onboarding: { ...getAppState().onboarding, appliedArchetype: 'food-first' },
    })
    const harness = await showResults(scenarioSetFixture('balanced'))
    const before = getAppState().plot
    await harness.type('control-panels-spacing', '6.5')
    await harness.click('action-onboarding-show-balanced')
    expect(getAppState().previewArchetype).toBe('balanced')
    await act(async () => undo())
    expect(getAppState().plot).toBe(before)
    expect(getAppState().onboarding.appliedArchetype).toBeNull()
    expect(getAppState().previewArchetype).toBeNull()
    await harness.unmount()
  })

  it('opens on the best layout with panels when the pick is the open sky', async () => {
    const harness = await showResults(scenarioSetFixture('no-array-control'))
    expect(shown(harness)).not.toBe('no-array-control')
    expect(harness.get('action-onboarding-show-no-array-control').dataset.recommended).toBe('true')
    // the notice outside the fold says it, so the fold's reading no longer repeats it
    expect(harness.get('readout-onboarding-pick-is-open-sky').textContent).toMatch(
      /the search suggests no panels/,
    )
    expect(harness.get('readout-onboarding-why').textContent).not.toMatch(/one press away/)
    await harness.unmount()
  })

  /** The open sky's reason opens with its own name and a colon, which "because" can't take */
  it("gives the open sky's reason as one sentence", async () => {
    const set = scenarioSetFixture('no-array-control')
    const openSky = candidatesFor(set.answers, siteFixture()).find(
      (candidate) => candidate.archetype === 'no-array-control',
    )
    if (openSky === undefined) throw new Error('the search offers no open sky')
    const harness = await showResults({
      ...set,
      scenarios: set.scenarios.map((scenario) =>
        scenario.candidate.archetype === 'no-array-control'
          ? { ...scenario, candidate: openSky }
          : scenario,
      ),
    })
    expect(harness.get('readout-onboarding-why').textContent).toContain(
      "No panels at all is marked because it's the open sky over your plot, and the garden you already have.",
    )
    await harness.unmount()
  })

  /** A layout's reason is written as sentences, and the first one follows "because" */
  it('opens a layout\'s reason without a capital after "because"', async () => {
    const set = scenarioSetFixture()
    const harness = await showResults({
      ...set,
      scenarios: set.scenarios.map((scenario) =>
        scenario.candidate.archetype === set.recommendedArchetype
          ? {
              ...scenario,
              candidate: {
                ...scenario.candidate,
                rationale: 'Panels are fixed at 30 degrees. Rows sit 5.0 m apart',
              },
            }
          : scenario,
      ),
    })
    expect(harness.get('readout-onboarding-why').textContent).toContain(
      'is marked because panels are fixed at 30 degrees. Rows sit 5.0 m apart',
    )
    await harness.unmount()
  })

  /** The upright panels' sentence follows the layout's own, which can end without a period */
  it('keeps one period between what a layout costs and the line on upright panels', async () => {
    const set = scenarioSetFixture()
    const upright = designScenarioFixture('vertical-east-west')
    const costs = async (tradeoff: string): Promise<string> => {
      const harness = await showResults({
        ...set,
        scenarios: [...set.scenarios, { ...upright, tradeoff }],
      })
      await harness.click('action-onboarding-show-vertical-east-west')
      const line = harness.get('readout-onboarding-tradeoff-vertical-east-west').textContent ?? ''
      await harness.unmount()
      return line
    }
    expect(await costs('plant it much the same way')).toContain('the same way. Upright panels')
    expect(await costs('the light is even.')).toContain('the light is even. Upright panels')
  })

  /** The ceiling is said in full in the reading fold, with no separate line under the tabs */
  it('puts the full confidence ceiling in the reading fold, with no line of its own under the tabs', async () => {
    const harness = await showResults()
    expect(harness.find('status-onboarding-quality')).toBeNull()
    const ceiling = harness.get('readout-onboarding-confidence-ceiling')
    expect(ceiling.closest('details')).not.toBeNull()
    expect(ceiling.textContent).toMatch(/no higher than moderate/i)
    await harness.unmount()
  })

  /**
   * The card's face: a plain first line, three figures, what it costs, what still grows, and
   * the two presses in its own foot. The detail figures are behind the fold and only for whoever
   * asked for them. The pills are plain words
   */
  it('leads with three figures and keeps the detail behind the fold', async () => {
    const harness = await showResults()
    const card = harness.get('item-onboarding-scenario-balanced')
    expect(card.querySelector('.scenario-title')?.textContent).toBe(
      'A layout: balanced · suggested for you · moderate confidence',
    )
    expect(card.querySelector('.badge')).toBeNull()
    const figures = harness.get('readout-onboarding-key-figures-balanced')
    expect(figures.closest('details')).toBeNull()
    expect(harness.get('readout-onboarding-daylight-balanced').textContent).toMatch(/^\d+%$/)
    expect(harness.get('readout-onboarding-energy-balanced').textContent).toMatch(/^about /)
    expect(harness.get('readout-onboarding-beds-balanced').textContent).toMatch(/^\d+$/)
    expect(harness.get('readout-onboarding-tradeoff-balanced').closest('details')).toBeNull()
    expect(harness.get('readout-onboarding-crops-balanced').closest('details')).toBeNull()

    expect(getAppState().answers.experience).toBe('novice')
    expect(harness.find('readout-onboarding-figures-balanced')).toBeNull()
    const disclosure = harness.get('details-onboarding-flags-balanced')
    expect(card.querySelectorAll('details').length).toBe(1)
    for (const testId of [
      'readout-onboarding-summary-balanced',
      'readout-onboarding-light-balanced',
      'readout-onboarding-layout-balanced',
      'list-onboarding-beds-balanced',
      'list-onboarding-flags-balanced',
    ]) {
      expect(harness.get(testId).closest('details'), testId).toBe(disclosure)
    }
    expect(harness.get('list-onboarding-flags-balanced').textContent).toMatch(
      /an estimate from the shapes and the sun alone/i,
    )

    // the foot is a direct child of the card, after the fold, and holds both presses
    const actions = card.querySelector('.scenario-actions')
    expect(actions?.parentElement).toBe(card)
    expect(actions?.closest('details')).toBeNull()
    expect(actions?.contains(harness.get('action-onboarding-apply-balanced'))).toBe(true)
    expect(actions?.contains(harness.get('action-layouts-see-balanced'))).toBe(true)
    await harness.unmount()

    await act(async () => {
      getAppState().answerOnboarding({ experience: 'experienced' })
    })
    const expert = await showResults()
    expect(expert.get('readout-onboarding-figures-balanced').textContent).toContain('mol/m²/d')
    // a land equivalent ratio is a band, and stays one on the page
    expect(expert.get('readout-onboarding-ler-balanced').textContent).toBe('0.9 to 1.3')
    await expert.unmount()
  })

  /**
   * A placed bed can sit too deep in a row's shade for anything on the plant list to grow, so the
   * count of beds that "get enough light" reads lower than the number of beds actually placed
   */
  it('reads "U of N" when a placed bed is too dark for the plant list, plain N when none are', async () => {
    const set = scenarioSetFixture()
    const tooDark = {
      ...set,
      scenarios: set.scenarios.map((scenario) =>
        scenario.candidate.archetype === 'balanced'
          ? { ...scenario, lightAdequateBeds: 1 }
          : scenario,
      ),
    }
    const harness = await showResults(tooDark)
    expect(harness.get('readout-onboarding-beds-balanced').textContent).toBe('1 of 2')
    await harness.unmount()

    // the default fixture places 2 beds and credits both with enough light
    const allLit = await showResults(set)
    expect(allLit.get('readout-onboarding-beds-balanced').textContent).toBe('2')
    await allLit.unmount()
  })

  /**
   * More shade than the requested plants take is said above the fold, so the fold's flag list
   * leaves it out. Inside the budget there's no warning and the flag list carries the sentence
   */
  it('says the shade note once, above the fold over budget and in the fold within it', async () => {
    const set = scenarioSetFixture()
    const balanced = designScenarioFixture('balanced')
    const over = {
      ...balanced,
      flags: {
        ...balanced.flags,
        shade: { maxRatio: fraction(0.3), measuredRatio: fraction(0.42), withinBudget: false },
      },
    }
    const harness = await showResults({
      ...set,
      scenarios: set.scenarios.map((scenario) =>
        scenario.candidate.archetype === 'balanced' ? over : scenario,
      ),
    })
    const card = harness.get('item-onboarding-scenario-balanced').textContent ?? ''
    expect(card.split(shadeBudgetNote(over.flags)).length - 1).toBe(1)
    expect(harness.get('readout-onboarding-shade-warning-balanced').closest('details')).toBeNull()
    expect(harness.find('item-onboarding-flag-shade-balanced')).toBeNull()
    await harness.unmount()

    const within = await showResults(set)
    expect(within.find('readout-onboarding-shade-warning-balanced')).toBeNull()
    expect(within.get('item-onboarding-flag-shade-balanced').closest('details')).not.toBeNull()
    await within.unmount()
  })

  it('shows the garden from the card, on the surface the garden lives on', async () => {
    const harness = await showResults()
    await act(async () => {
      getAppState().setSurface('edit')
    })
    await harness.click('action-layouts-see-balanced')
    expect(getAppState().surface).toBe('garden')
    await harness.unmount()
  })

  it("draws the card's layout again for that press, after an edit took it off the picture", async () => {
    const harness = await showResults(scenarioSetFixture('balanced'))
    await harness.type('control-panels-spacing', '6.5')
    expect(getAppState().previewArchetype).toBeNull()
    await harness.click('action-layouts-see-balanced')
    expect(getAppState().previewArchetype).toBe('balanced')
    expect(getAppState().surface).toBe('garden')
    // drawing it writes nothing to the garden
    expect(getAppState().plot?.arrays[0]?.geometry.pitchM).toBe(6.5)
    await harness.unmount()
  })

  it('applies a layout through the store and lands on the plants step', async () => {
    const harness = await showResults()
    await harness.click('action-onboarding-apply-balanced')
    const state = getAppState()
    expect(state.sidebarStep).toBe('plants')
    expect(state.onboarding.appliedArchetype).toBe('balanced')
    expect(state.previewArchetype).toBeNull()
    expect(state.plot?.arrays.length).toBe(1)
    expect(state.plot?.arrays[0]?.geometry.pitchM).toBe(9)
    await harness.unmount()
  })
})

describe('the panels step once feet are chosen', () => {
  beforeEach(() => {
    getAppState().setLengthUnit('ft')
  })

  // the default rows are 2.5 m up and 9 m apart
  it('says the two dials in feet, and leaves their steps and what they store in meters', async () => {
    const harness = await mount(<LayoutPanel />)
    const dials = harness.get('panel-move-panels').textContent
    expect(dials).toContain('How high the panels sit 8.2 ft')
    expect(dials).toContain('Space between the rows 29.5 ft')
    const spacing = harness.get('control-panels-spacing') as HTMLInputElement
    expect([spacing.min, spacing.max, spacing.step, spacing.value]).toEqual(['2', '16', '0.5', '9'])
    expect(spacing.getAttribute('aria-valuetext')).toBe('29.5 ft')
    await harness.type('control-panels-spacing', '6.5')
    expect(getAppState().plot?.arrays[0]?.geometry.pitchM).toBe(6.5)
    expect(harness.get('panel-move-panels').textContent).toContain('Space between the rows 21.3 ft')
    await harness.unmount()
  })

  it('gives the plot area in square feet where the comparison is read', async () => {
    const harness = await showResults()
    expect(harness.get('readout-onboarding-why').textContent).toContain(' in 517 sq ft.')
    await harness.unmount()
  })
})

describe('the two dials on the face of the step', () => {
  /**
   * The lesson in two dials: a class that turns the headroom or the row spacing and watches the
   * light change. Both write the plot's own array through the same action the by-hand fold uses, so
   * the light re-runs by itself and the per-bed figures follow
   */
  it("move the plot's panels through the store", async () => {
    const harness = await mount(<LayoutPanel />)
    const before = getAppState().plot?.arrays[0]?.geometry
    expect(before).toBeDefined()
    await harness.type('control-panels-headroom', '1.2')
    expect(getAppState().plot?.arrays[0]?.geometry.clearanceHeightM).toBeCloseTo(1.2)
    await harness.type('control-panels-spacing', '6.5')
    expect(getAppState().plot?.arrays[0]?.geometry.pitchM).toBeCloseTo(6.5)
    // everything else about the array is left as it was
    expect(getAppState().plot?.arrays[0]?.geometry.rowCount).toBe(before?.rowCount)
    await harness.unmount()
  })
})
