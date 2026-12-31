import { afterEach, describe, expect, it } from 'bun:test'
import { vi } from '../../test/vi'
import { siteFixture } from '../recommend/testkit'
import type { Celsius } from '../types/units'
import { placeFiles } from './place-files'
import { syntheticYear } from './testkit'
import { NASA_POWER_ATTRIBUTION, NASA_POWER_LICENSE } from './tmy'

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('the credits a looked-up place carries', () => {
  it("credits NASA POWER's normals beside Open-Meteo's weather and nights", async () => {
    // the bundled Koppen grid, empty here, so the class is credited to the normals
    vi.stubGlobal('fetch', () => Promise.resolve(new Response(new ArrayBuffer(0))))
    const base = siteFixture()
    const site = siteFixture({
      normals: { ...base.normals, source: 'nasa-power' },
      hardiness: [
        {
          scheme: 'usda-2023',
          basis: 'weather-record',
          source: 'open-meteo',
          extremeMinTempC: -18 as Celsius,
          zoneLabel: '7a',
        },
      ],
    })
    const { provenance } = await placeFiles(
      { site, weather: syntheticYear(), years: [] },
      { slug: 'test', script: 'test' },
    )
    expect(provenance.upstreams.map(({ part, sourceId }) => [part, sourceId])).toEqual([
      ['weather', 'open-meteo'],
      ['frost-normals', 'nasa-power'],
      ['hardiness', 'open-meteo'],
      ['koppen', 'nasa-power'],
    ])
    expect(provenance.upstreams[1]).toMatchObject({
      license: NASA_POWER_LICENSE,
      attribution: NASA_POWER_ATTRIBUTION,
    })
  })
})
