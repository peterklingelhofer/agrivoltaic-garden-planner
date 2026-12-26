import type { ReactElement } from 'react'
import { MONTH_NAMES } from '../data/util'
import { surroundingsNote } from '../recommend/surroundings'
import { bedLightSummary, zoneWord } from '../state/bed-light'
import { growingWindowOf } from '../state/growing-window'
import { EMPTY_LIST } from '../state/slices'
import { isPreciseLight } from '../sim/pipeline'
import { useAppStore } from '../state/store'
import { formatDli } from './format'
import { InfoTip } from './InfoTip'
import { Panel } from './Panel'

const monthName = (month: number): string => MONTH_NAMES[month - 1] ?? String(month)

/**
 * The unit and the three shade words, defined once, behind the i on the source line. Every
 * figure in the rows below is a DLI, and a reader who has never met the term needs the bucket
 * and the two landmarks before the numbers mean anything. The fuller gloss stays on the
 * overlay's channel tip
 */
const LIGHT_WORDS =
  'DLI, daily light integral: the light landing on a square meter in one day. The floor of a closed forest gets about 1 or 2 in midsummer, an open field about 40. Sunny keeps at least 85% of the open sky’s light over the growing season, part shade 60 to 85%, shady under 60%. The whole-year map on the garden runs lower than these growing-season figures.'

/**
 * Each bed's light, live, on the step that computes it.
 *
 * The three figures a bed is placed by (its growing-season light, its darkest spot, and how much
 * daylight the panels take) also appear on the layout cards and the guided plan card, as snapshots
 * written at the moment the layout search ran. This reads `bedLight`, which every bake and every
 * guided apply rewrites, and says which run it came from
 */
export const BedLightPanel = (): ReactElement => {
  const bedLight = useAppStore((s) => s.bedLight)
  const beds = useAppStore((s) => s.plot?.beds ?? null)
  const quality = useAppStore((s) => (s.raster.status === 'ready' ? s.raster.value.quality : null))
  const surroundings = surroundingsNote(
    useAppStore((s) => s.answers),
    useAppStore((s) => s.plot?.obstructions ?? EMPTY_LIST),
  )
  // the site's own frost window once the place is resolved, so the months printed are its own
  const window = useAppStore(growingWindowOf)
  const season = `${monthName(window.startMonth)} to ${monthName(window.endMonth)}`

  return (
    <Panel
      id="bed-light"
      title="Light in each bed"
      subtitle={`What each bed gets over the growing season, ${season}`}
    >
      {beds === null || beds.length === 0 ? (
        <p className="notice notice-idle" data-testid="status-bed-light">
          No bed yet. Draw one with Draw bed and its light will be listed here
        </p>
      ) : bedLight.length === 0 ? (
        <p className="notice notice-idle" data-testid="status-bed-light">
          Run the light check above and each bed's light will be listed here
        </p>
      ) : (
        <>
          <p className="panel-sub" data-testid="readout-bed-light-source">
            <span className="with-tip">
              {quality === null
                ? 'From the layout search, until the light check replaces them.'
                : isPreciseLight(quality)
                  ? 'From the precise check.'
                  : 'From the light check.'}
              <InfoTip label="DLI, sunny, part shade and shady" testId="info-bed-light-words">
                {LIGHT_WORDS}
              </InfoTip>
            </span>
          </p>
          <p className="panel-sub" data-testid="readout-bed-light-heights">
            These figures are at the ground, for a typical year. Each crop is judged on the light at
            its own height.
          </p>
          {/* the surroundings answer dims every figure below before the panels do, and the map on
              the ground doesn't follow it, so the difference is said where the figures are */}
          {surroundings === null ? null : (
            <p className="panel-sub" data-testid="readout-bed-light-surroundings">
              {surroundings}
            </p>
          )}
          <ul className="list" data-testid="list-bed-light">
            {beds.map((bed) => {
              const light = bedLight.find((entry) => entry.bedId === bed.id)
              if (light === undefined) {
                return (
                  <li key={bed.id} data-testid={`item-bed-light-${bed.id}`}>
                    <strong>{bed.label}</strong>
                    <p className="panel-sub">
                      This bed wasn't in the last light run. Run the light check again to include it
                    </p>
                  </li>
                )
              }
              const summary = bedLightSummary(light, window)
              const lost = Math.round(summary.shadeRatio * 100)
              const zone = zoneWord(100 - lost)
              // one row a class can read aloud, and the three figures it rests on under it
              return (
                <li key={bed.id} data-testid={`item-bed-light-${bed.id}`} data-zone={zone}>
                  <strong>{bed.label}</strong> ·{' '}
                  <span data-testid={`readout-bed-light-open-${bed.id}`}>
                    {String(100 - lost)}% of open sky
                  </span>{' '}
                  · <span data-testid={`readout-bed-light-zone-${bed.id}`}>{zone}</span>
                  <p className="readout-note">
                    DLI{' '}
                    <span data-testid={`readout-bed-light-dli-${bed.id}`}>
                      {formatDli(summary.meanGrowingSeasonDli)}
                    </span>
                    , darkest spot{' '}
                    <span data-testid={`readout-bed-light-worst-${bed.id}`}>
                      {formatDli(summary.worstCellGrowingSeasonDli)}
                    </span>
                    , <span data-testid={`readout-bed-light-shade-${bed.id}`}>{String(lost)}%</span>{' '}
                    lost to shade
                  </p>
                </li>
              )
            })}
          </ul>
        </>
      )}
    </Panel>
  )
}
