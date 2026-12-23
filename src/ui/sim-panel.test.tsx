import { act } from 'react'
import { afterEach, beforeEach, describe, expect, it } from 'bun:test'
import { vi } from '../../test/vi'
import { siteFixture, tmyFixture } from '../recommend/testkit'
import { makeBed } from '../state/defaults'
import { lightGeometryKey } from '../state/light-freshness'
import { ready } from '../state/slices'
import { getAppState, resetAppStore, useAppStore } from '../state/store'
import type { DliRaster } from '../types/light'
import { SimPanel } from './SimPanel'
import { mount } from './testkit'

/** The starting garden under a current light: its suns an hour tell which check it's from */
const litGarden = (substepsPerHour: number, cellSizeM = 0.12): void => {
  const plot = getAppState().plot
  if (plot === null) throw new Error('no plot')
  useAppStore.setState({
    site: ready(siteFixture()),
    weather: ready(tmyFixture()),
    raster: ready({
      grid: { cellSizeM },
      quality: { substepsPerHour, subdivision: 'reinhart-mf4', sunDirectionCount: 500 },
    } as unknown as DliRaster),
    lightGeometry: lightGeometryKey(plot),
  })
}

// `resetAppStore` leaves the actions alone, so a stubbed press is put back by hand
const { runPrecise } = getAppState()

beforeEach(() => {
  resetAppStore()
})

afterEach(() => {
  useAppStore.setState({ runPrecise })
})

describe('the precise check in the light panel', () => {
  it('offers the press over a current light', async () => {
    litGarden(4)
    const press = vi.fn(async () => {})
    useAppStore.setState({ runPrecise: press })
    const panel = await mount(<SimPanel />)
    expect(panel.find('readout-sim-precise-note')).not.toBeNull()
    expect(panel.find('readout-sim-precise-steps')).not.toBeNull()
    expect(panel.find('action-sim-cancel')).toBeNull()
    expect(panel.find('readout-sim-precise-progress')).toBeNull()
    expect(panel.get('status-simulation').hasAttribute('data-sim-precise')).toBe(false)
    await panel.click('action-sim-precise')
    expect(press).toHaveBeenCalledTimes(1)
  })

  it('shows the run with its progress and a Cancel that ends it', async () => {
    litGarden(4)
    useAppStore.setState({
      precise: { status: 'running', progress: { passesDone: 1, passesTotal: 4, elapsedMs: 5 } },
    })
    const panel = await mount(<SimPanel />)
    const status = panel.get('status-simulation')
    expect(status.getAttribute('data-sim-precise')).toBe('running')
    expect(status.getAttribute('data-sim-state')).toBe('ready')
    expect(panel.get('readout-sim-precise-progress').getAttribute('value')).toBe('25')
    expect(panel.get('readout-sim-passes').textContent).toBe('1 / 4')
    expect(panel.find('action-sim-precise')).toBeNull()
    expect(panel.find('readout-sim-precise-note')).toBeNull()

    await panel.click('action-sim-cancel')
    expect(getAppState().precise).toEqual({ status: 'idle' })
    expect(panel.find('action-sim-cancel')).toBeNull()
  })

  it('warns where the run stopped with an error, and offers it again', async () => {
    litGarden(4)
    useAppStore.setState({ precise: { status: 'error', message: 'out of memory' } })
    const panel = await mount(<SimPanel />)
    const status = panel.get('status-simulation')
    expect(status.getAttribute('data-sim-precise')).toBe('error')
    expect(status.classList.contains('notice-warn')).toBe(true)
    expect(panel.find('action-sim-precise')).not.toBeNull()
  })

  it('marks a precise light done, in its own squares, until the garden moves', async () => {
    // a plot so wide that its squares are coarser than the 0.06 m the check asks for
    litGarden(12, 0.08)
    const panel = await mount(<SimPanel />)
    const status = panel.get('status-simulation')
    expect(status.getAttribute('data-sim-precise')).toBe('done')
    expect(panel.find('action-sim-precise')).toBeNull()
    expect(panel.get('readout-sim-quality').textContent).toContain('0.08 m')
    expect(panel.get('readout-sim-cell-size').textContent).toBe('0.08 m')

    const bed = getAppState().plot?.beds[0]
    if (bed === undefined) throw new Error('no bed')
    await act(async () => {
      getAppState().upsertBed({ ...bed, footprint: makeBed(7).footprint })
    })
    expect(status.hasAttribute('data-sim-precise')).toBe(false)
  })
})
