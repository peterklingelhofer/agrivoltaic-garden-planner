import type { ReactElement } from 'react'
import { lightIsMissing, lightIsStale, preciseIsOffered } from '../state/light-freshness'
import type { PreciseState } from '../state/slices'
import { useAppStore } from '../state/store'
import type { AccumulationProgress, BackendKind } from '../sim/backend'
import { isPreciseLight } from '../sim/pipeline'
import { Action, SelectField } from './controls'
import { Panel, Readout } from './Panel'

const BACKENDS: readonly (readonly [BackendKind, string])[] = [
  ['webgl2-shadowmap', 'WebGL2 (graphics card)'],
  ['cpu-reference', 'CPU reference'],
]

/**
 * The size of one square is the light on screen's own, which a wide plot makes coarser than its
 * check asked for. Before there's one, it's the size the next light check asks for.
 *
 * `useAutoLight` runs the light check by itself, the first time as well as after every change, so
 * its button is for a run that failed or was canceled, or for automatic runs switched off. The
 * precise check runs only from its own button
 */
const qualitySentence = (cellSizeM: number): string =>
  `The light is read in squares of about ${cellSizeM.toFixed(2)} m, following the sun's path through each day of a typical year. It's read on the ground and at several heights up to 2 m, where the crops' leaves are. The panels' glass mirrors a little of the light onto the beds, and the check counts it. The light check runs by itself once the place is looked up, and again whenever the garden changes.`

const SUN_DIRECTION_HELP =
  'A sun direction is one position the sun holds in your sky. The run traces the shadows from each position in turn, then adds the year up from the results. The count says how finely the year was sampled.'

const percentOf = (progress: AccumulationProgress | null): number =>
  progress ? Math.round((progress.passesDone / Math.max(1, progress.passesTotal)) * 100) : 0

/** The status line over a current light: the precise check at work or stopped, or whose it is */
const readySentence = (precise: PreciseState, fromPrecise: boolean): string => {
  switch (precise.status) {
    case 'running':
      return `Running the precise check, ${percentOf(precise.progress)}%. The light shown is from the last light check`
    case 'error':
      return `The precise check stopped: ${precise.message}. The light shown is from the last light check`
    case 'idle':
      return fromPrecise ? 'The light is ready, from the precise check' : 'The light is ready'
  }
}

export const SimPanel = (): ReactElement => {
  const raster = useAppStore((s) => s.raster)
  const stale = useAppStore(lightIsStale)
  const missing = useAppStore(lightIsMissing)
  // idle with everything in place and a stamp for this very arrangement: a run was canceled
  // (or the automatic runs are off), and "once the place has been looked up" would be untrue
  const held = useAppStore(
    (s) =>
      s.raster.status === 'idle' &&
      s.site.status === 'ready' &&
      s.plot !== null &&
      s.plot.beds.length > 0 &&
      !lightIsMissing(s),
  )
  const autoRun = useAppStore((s) => s.autoRun)
  const progress = useAppStore((s) => s.progress)
  const precise = useAppStore((s) => s.precise)
  const preciseOffered = useAppStore(preciseIsOffered)
  const options = useAppStore((s) => s.options)
  const setOptions = useAppStore((s) => s.setOptions)
  const runFinal = useAppStore((s) => s.runFinal)
  const runPrecise = useAppStore((s) => s.runPrecise)
  const cancel = useAppStore((s) => s.cancel)

  const cellSizeM =
    raster.status === 'ready' ? raster.value.grid.cellSizeM : options.targetCellSizeM
  const percent = percentOf(progress)
  // the passes of whichever check is at work
  const passes = precise.status === 'running' ? precise.progress : progress
  // a current light that came from the precise check
  const fromPrecise = raster.status === 'ready' && !stale && isPreciseLight(raster.value.quality)
  const warns = stale || (raster.status === 'ready' && precise.status === 'error')

  /**
   * The press, only where the light won't come by itself: after a failed run, with the
   * automatic runs switched off, or after a cancel, which stamps the arrangement as answered so
   * that `useAutoLight` leaves it alone. While a run is coming or is on screen and fresh, the
   * status row is the whole story and a button beside it would be a second way to the same run
   */
  const offersRun =
    raster.status !== 'loading' &&
    (raster.status === 'error' || !autoRun || (raster.status === 'idle' && !missing))

  return (
    <Panel
      id="simulation"
      title="Light simulation"
      actions={
        <>
          {offersRun ? (
            <Action testId="action-sim-final" tone="primary" onClick={() => void runFinal()}>
              Run the light check now
            </Action>
          ) : null}
          {preciseOffered ? (
            <Action testId="action-sim-precise" onClick={() => void runPrecise()}>
              Run the precise check
            </Action>
          ) : null}
          {raster.status === 'loading' || precise.status === 'running' ? (
            <Action testId="action-sim-cancel" onClick={cancel}>
              Cancel
            </Action>
          ) : null}
        </>
      }
    >
      <div
        className={`notice notice-${warns ? 'warn' : raster.status}`}
        data-testid="status-simulation"
        data-sim-state={raster.status}
        data-sim-precise={
          precise.status !== 'idle' ? precise.status : fromPrecise ? 'done' : undefined
        }
        // read by the editor's own tests and by anything that has to tell "no answer yet" from
        // "an answer about a garden you have since changed", which are different states
        data-sim-stale={stale ? 'true' : undefined}
      >
        {raster.status === 'error'
          ? raster.message
          : raster.status === 'loading'
            ? `Computing the light, ${percent}%`
            : raster.status === 'ready'
              ? stale
                ? autoRun
                  ? "The light shown is for the layout before your last change. It's being computed again for the garden as it stands"
                  : 'The light shown is for the layout before your last change. Run the light check again to update the light, the crop ranking and the compliance checks for the garden as it stands'
                : readySentence(precise, fromPrecise)
              : missing
                ? 'The light is about to be computed'
                : held
                  ? "The light isn't computed for this arrangement. Run the check now, or change the panels or the beds and it runs by itself"
                  : "The light will be computed once the place has been looked up and there's a bed"}
      </div>
      {preciseOffered ? (
        <p className="readout-note" data-testid="readout-sim-precise-note">
          The precise check computes the light again in finer steps. It takes from a few seconds to
          many minutes, depending on the panels and your computer. The light shown stays until it's
          done, and changing the layout stops it.
        </p>
      ) : null}
      {raster.status === 'loading' ? (
        <progress data-testid="readout-sim-progress" value={percent} max={100} />
      ) : null}
      {precise.status === 'running' ? (
        <progress
          data-testid="readout-sim-precise-progress"
          value={percentOf(precise.progress)}
          max={100}
        />
      ) : null}
      {/*
        The machinery, behind one press. Which backend traced the shadows, how big a square of
        ground is, how many sun positions were used and how the run is triggered are all answers
        about the run. With them in the open, this step measures at reading grade 12. The status row
        is what a grower needs from this panel, and the unit is defined where its figures are, on
        the bed light panel's i
      */}
      <details className="wizard-advanced" data-testid="details-sim-how">
        <summary data-testid="action-sim-how">How the light was computed</summary>
        <p className="readout-note" data-testid="readout-sim-quality">
          {qualitySentence(cellSizeM)}
        </p>
        <p className="readout-note" data-testid="readout-sim-precise-steps">
          The light check puts a sun in the sky every 15 minutes, and the precise check every 5. The
          light check casts the sky's light in at most 64 poses of your trackers, and the precise
          check has no limit. Under a dual-axis array it cuts the sky into 2,305 patches in place of
          577. Where at most one array turns, its squares of ground can be as small as 0.06 m
          across. In test gardens the precise check moved a bed's growing-season light by at most
          0.24%, or 0.64% with six trackers or more.
        </p>
        <SelectField
          testId="control-sim-backend"
          label="Computed by"
          value={options.backend}
          options={BACKENDS}
          onChange={(backend) => setOptions({ backend })}
        />
        <div className="readouts">
          <Readout
            id="sim-cell-size"
            label="Size of one square of ground"
            value={`${cellSizeM.toFixed(2)} m`}
          />
          <Readout
            id="sim-passes"
            label="Sun positions done"
            value={passes ? `${passes.passesDone} / ${passes.passesTotal}` : 'idle'}
          />
          {/* its own id, because `readout-sim-quality` belongs to the plain-language sentence
              above */}
          <Readout
            id="sim-raster-quality"
            label="Detail of the last light run"
            value={
              raster.status === 'ready'
                ? `${raster.value.quality.subdivision}, ${raster.value.quality.sunDirectionCount} sun directions`
                : 'n/a'
            }
          />
        </div>
        {/* only once there's a raster, because until then the readout says n/a and there's no
            count on screen for this to be explaining */}
        {raster.status === 'ready' ? (
          <p className="readout-note" data-testid="readout-sim-sun-directions-help">
            {SUN_DIRECTION_HELP}
          </p>
        ) : null}
      </details>
    </Panel>
  )
}
