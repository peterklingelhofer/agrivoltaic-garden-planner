import { describe, expect, it, mock } from 'bun:test'
import type { GardenPlot } from '../../types/garden'
import { DEFAULT_GROUND_COVER } from '../../types/ground'
import type { Site } from '../../types/site'
import type { EpochMillis, Meters } from '../../types/units'
import type { TmySeries } from '../../types/weather'
import type { AccumulationProgress, SkyMatrixBackend } from '../backend'
import type { SimulationOptions, SimulationResult } from '../pipeline'
import { FINAL_OPTIONS } from '../pipeline'
import { createSimClient } from './client'
import { handleSimRequest } from './entry'
import type { SimRequest, SimResponse, SimRunRequest } from './protocol'

const actualCpu = { ...(await import('../cpu')) }
// the last progress the backend reported, and how many times it has reported
let reached: AccumulationProgress = { passesDone: 0, passesTotal: 0, elapsedMs: 0 }
let reports = 0
mock.module('../cpu', () => ({
  ...actualCpu,
  createCpuReferenceBackend: (): SkyMatrixBackend => {
    const backend = actualCpu.createCpuReferenceBackend()
    return {
      ...backend,
      accumulate: (request, onProgress) =>
        backend.accumulate(request, (progress) => {
          reached = progress
          reports += 1
          onProgress(progress)
        }),
    }
  },
}))

// a bare plot at one place, and three June days of light
const site = {
  location: { latitudeDeg: 42.37, longitudeDeg: -72.52 },
  elevationM: 90,
  normals: { monthlyMeanTempC: Array<number>(12).fill(12) },
} as unknown as Site

const plot = {
  groundCover: DEFAULT_GROUND_COVER,
  northOffsetDeg: 0,
  boundary: {
    exterior: [
      { xM: -2, yM: -2 },
      { xM: 2, yM: -2 },
      { xM: 2, yM: 2 },
      { xM: -2, yM: 2 },
    ],
    holes: [],
  },
  beds: [],
  arrays: [],
  obstructions: [],
} as unknown as GardenPlot

const HOURS = 72
const START = Date.UTC(2021, 5, 1)
const daylight = (scale: number): Float32Array =>
  Float32Array.from(
    { length: HOURS },
    (_unused, i) => scale * Math.max(0, Math.sin((Math.PI * ((i % 24) - 11)) / 12)),
  )
const weather: TmySeries = {
  source: 'open-meteo',
  decomposition: 'passthrough',
  utcOffsetHours: -5,
  startUtcMillis: START as EpochMillis,
  utcMillis: Float64Array.from({ length: HOURS }, (_unused, i) => START + i * 3_600_000),
  irradianceOffsetMs: 0,
  ghiWM2: daylight(900),
  dniWM2: daylight(700),
  dhiWM2: daylight(150),
  dryBulbC: new Float32Array(HOURS).fill(12),
  dewPointC: new Float32Array(HOURS).fill(6),
  windSpeedMS: new Float32Array(HOURS).fill(2),
  pressureMb: new Float32Array(HOURS).fill(1013),
  provenance: {
    datasetLabel: 'three June days',
    yearsCovered: [2021],
    license: 'CC0',
    attribution: 'test',
    retrievedUtcMillis: START as EpochMillis,
    isTypicalMeteorologicalYear: false,
  },
}

// a report after every pass
const options: SimulationOptions = {
  ...FINAL_OPTIONS,
  subdivision: 'tregenza-mf1',
  substepsPerHour: 1,
  windows: [],
  targetCellSizeM: 1 as Meters,
  passesPerFrame: 1,
  backend: 'cpu-reference',
}

const run: SimRunRequest = {
  type: 'run',
  id: 1,
  cacheKey: 'key',
  site,
  plot,
  weather,
  options,
}

describe('handleSimRequest', () => {
  it('ends a canceled run at its next pass, and posts nothing more for it', async () => {
    const posted: SimResponse[] = []
    await handleSimRequest(run, (response) => {
      posted.push(response)
      void handleSimRequest({ type: 'cancel', id: run.id }, () => {})
    })
    expect(posted.map((response) => response.type)).toEqual(['progress'])
    // the cancel came with the first pass's report, and the second pass is the last
    expect(reached.passesDone).toBe(2)
  })

  it('posts the first report at once, then ten a second at most, and ends in one done', async () => {
    reports = 0
    const posted: SimResponse[] = []
    const started = performance.now()
    await handleSimRequest(run, (response) => posted.push(response))
    const elapsed = performance.now() - started
    const progress = posted.filter((response) => response.type === 'progress')
    expect(progress[0]?.progress.passesDone).toBe(1)
    expect(progress.length).toBeLessThanOrEqual(1 + elapsed / 100)
    expect(reports).toBeGreaterThan(progress.length)
    expect(posted.slice(progress.length).map((response) => response.type)).toEqual(['done'])
  })
})

describe('the sim client', () => {
  it('ends the run before it when the memo answers', async () => {
    const sent: SimRequest[] = []
    let answer: (response: SimResponse) => void = () => {}
    const RealWorker = globalThis.Worker
    globalThis.Worker = class {
      addEventListener(_type: string, listener: (event: { data: SimResponse }) => void): void {
        answer = (data) => listener({ data })
      }
      postMessage(message: SimRequest): void {
        sent.push(message)
      }
      terminate(): void {}
    } as unknown as typeof Worker
    try {
      const client = createSimClient()
      const first = client.run(site, plot, weather, options, () => {})
      const result = {} as SimulationResult
      const { id, cacheKey } = sent[0] as SimRunRequest
      answer({ type: 'done', id, cacheKey, result })
      expect(await first).toBe(result)
      // a run that's still baking, then an undo back to the plot the memo holds
      const edited = { ...plot, northOffsetDeg: 10 } as GardenPlot
      const second = client.run(site, edited, weather, options, () => {})
      const third = client.run(site, plot, weather, options, () => {})
      expect(sent.at(-1)).toEqual({ type: 'cancel', id: id + 1 })
      await expect(second).rejects.toThrow('simulation superseded')
      expect(await third).toBe(result)
    } finally {
      globalThis.Worker = RealWorker
    }
  })
})
