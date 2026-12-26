import { useMemo, type ReactElement } from 'react'
import { derivedArrayMetrics, minClearanceHeightM, panelsAboveAxisM } from '../sim/geometry'
import { FINAL_OPTIONS } from '../sim/pipeline'
import { makeArray, nextArrayIndex } from '../state/defaults'
import { equatorwardAcrossRows, equatorwardAlongRows } from '../state/derive'
import type { LengthUnit } from '../state/slices'
import { useAppStore } from '../state/store'
import {
  isSingleAxisTracker,
  type CropFavoringTracking,
  type PvArray,
  type SingleAxisTracking,
  type TrackingMode,
} from '../types/pv'
import { degrees, fraction, meters, wattsPeak } from '../types/units'
import { Action, NumberField, SelectField, SliderField, Toggle } from './controls'
import { CROP_HOURS, cropHoursOf } from './crop-hours'
import { formatDegrees, formatLength } from './format'
import { InfoTip } from './InfoTip'
import { lengthStep, showLength, showLimit, toMeters, useLengthUnit } from './length-units'
import { metersToFeet, roundTenth } from './onboarding'
import { Panel, Readout } from './Panel'
import { SourceLink } from './SourcesPanel'

const TRACKING: readonly (readonly [TrackingMode, string])[] = [
  ['fixed', 'Fixed tilt'],
  ['single-axis-horizontal-ns', 'Single axis, horizontal'],
  ['single-axis-tilted', 'Single axis, tilted'],
  ['dual-axis', 'Dual axis'],
  ['single-axis-crop-favoring', 'Single axis, crop-favoring hours'],
]

const withTracking = (array: PvArray, mode: TrackingMode, latitudeDeg: number): PvArray => {
  if (mode === 'fixed') {
    return {
      ...array,
      tracker: {
        mode,
        tiltDeg: degrees(25),
        surfaceAzimuthDeg: equatorwardAcrossRows(array.geometry.rowAzimuthDeg, latitudeDeg),
      },
    }
  }
  if (mode === 'dual-axis') {
    return {
      ...array,
      tracker: { mode, maxRotationDeg: degrees(60), minElevationDeg: degrees(5) },
    }
  }
  // the horizontal tracker and the crop-favoring one differ by the schedule alone, so a change
  // between the two keeps the axis, the stop, the backtracking and the height of the panels above
  // the axis as they stand. Every other change starts them over, the tilted tracker's axis with its
  // low end toward the equator, and a tracker that stores no height takes the default for its
  // module stack
  const was = array.tracker
  const kept =
    (was.mode === 'single-axis-horizontal-ns' && mode === 'single-axis-crop-favoring') ||
    (was.mode === 'single-axis-crop-favoring' && mode === 'single-axis-horizontal-ns')
      ? was
      : null
  const axis = {
    axisAzimuthDeg:
      kept?.axisAzimuthDeg ??
      (mode === 'single-axis-tilted'
        ? equatorwardAlongRows(array.geometry.rowAzimuthDeg, latitudeDeg)
        : array.geometry.rowAzimuthDeg),
    maxRotationDeg: kept?.maxRotationDeg ?? degrees(55),
    backtracking: kept?.backtracking ?? true,
    ...(kept?.panelsAboveAxisM === undefined ? {} : { panelsAboveAxisM: kept.panelsAboveAxisM }),
  }
  if (mode === 'single-axis-crop-favoring') {
    const { trackFromSolarHour, trackUntilSolarHour } = CROP_HOURS[0]
    return {
      ...array,
      tracker: { mode, axisTiltDeg: degrees(0), ...axis, trackFromSolarHour, trackUntilSolarHour },
    }
  }
  return {
    ...array,
    tracker: { mode, axisTiltDeg: degrees(mode === 'single-axis-tilted' ? 20 : 0), ...axis },
  }
}

/** The crop-favoring setting's one choice and what it does. A pick writes the preset's two hours */
const CropHoursFields = ({
  array,
  tracker,
  onChange,
}: {
  readonly array: PvArray
  readonly tracker: CropFavoringTracking
  onChange(next: PvArray): void
}): ReactElement => {
  const { trackFromSolarHour, trackUntilSolarHour } = tracker
  const shown = cropHoursOf(trackFromSolarHour, trackUntilSolarHour)
  // hours no preset holds show as a choice of their own, so the menu never names hours the panels
  // don't keep, and a pick of a preset replaces them
  const choices = CROP_HOURS.some((hours) => hours.label === shown.label)
    ? CROP_HOURS
    : [...CROP_HOURS, { ...shown, trackFromSolarHour, trackUntilSolarHour }]
  return (
    <>
      <SelectField
        testId="control-array-crop-hours"
        label="Hours the panels stand edge-on to the sun"
        value={shown.label}
        options={choices.map((hours) => [hours.label, hours.label] as const)}
        onChange={(label) => {
          const picked = choices.find((hours) => hours.label === label)
          if (picked === undefined) return
          onChange({
            ...array,
            tracker: {
              ...tracker,
              trackFromSolarHour: picked.trackFromSolarHour,
              trackUntilSolarHour: picked.trackUntilSolarHour,
            },
          })
        }}
      />
      <p className="panel-sub" data-testid="readout-array-crop-hours-help">
        In these hours the panels turn edge-on to the sun, as far as their stop lets them, so its
        direct light passes between them to the beds, and they follow the sun for the rest of the
        day. Standing edge-on adds light to the crop and costs electricity. The hours are solar
        time, which puts the sun's highest point at 12, and the first choice follows{' '}
        <SourceLink id="valle2017-controlled-tracking" short />, who tracked from 11 to 3.
      </p>
      <p className="panel-sub" data-testid="readout-array-crop-hours-sky">
        Light from the rest of the sky is computed in {FINAL_OPTIONS.trackerSkyPoses} poses of the
        panels. Their swing is cut into that many equal steps, and each hour's sky light is computed
        in the pose of the step they stand in. On north-south rows 10.4 m apart, on an axis 2.4 m up
        with a 60° stop, a bed's season light then lands within 0.2% of computing each hour in its
        own pose, on rows 2.1 m wide and on rows twice as wide. Sky light is computed in at most{' '}
        {FINAL_OPTIONS.maxSkyPoseCount} poses on a plot, so where tracking arrays that point
        different ways or use different settings would need more, each array gets fewer steps. On
        those rows, 9 steps put a bed's season light within 0.5% and 5 steps within 1.1%. The
        precise light check has no such limit.
      </p>
    </>
  )
}

const round2 = (value: number): number => Math.round(value * 100) / 100

/**
 * How far the module plane stands above a single-axis tracker's axis, along the plane's normal. It
 * shows the height in use, the stored one or the default for the module stack, and writes the
 * stored one. It's set in centimeters, so it shows hundredths and steps in twentieths in either
 * unit, finer than the other length fields
 */
const PanelsAboveAxisField = ({
  array,
  tracker,
  unit,
  onChange,
}: {
  readonly array: PvArray
  readonly tracker: SingleAxisTracking | CropFavoringTracking
  readonly unit: LengthUnit
  onChange(next: PvArray): void
}): ReactElement => (
  <NumberField
    testId="control-array-panels-above-axis"
    label="Panels above the axis"
    unit={unit}
    min={0}
    step={0.05}
    value={round2(unit === 'm' ? panelsAboveAxisM(array) : metersToFeet(panelsAboveAxisM(array)))}
    onChange={(value) =>
      onChange({
        ...array,
        tracker: { ...tracker, panelsAboveAxisM: meters(Math.max(0, toMeters(value, unit))) },
      })
    }
  />
)

/**
 * Every meter and degree field shows one decimal. A geometry the layout search wrote carries
 * figures like 31.738424175000002, which a number field prints in full. The store keeps the exact
 * value. A tenth of a degree or three centimeters is finer than anyone builds to. The panel's own
 * width and height keep their three decimals, because those are datasheet figures
 */
const TrackerFields = ({
  array,
  onChange,
}: {
  readonly array: PvArray
  onChange(next: PvArray): void
}): ReactElement => {
  const tracker = array.tracker
  if (tracker.mode === 'fixed') {
    return (
      <div className="row">
        <NumberField
          testId="control-array-tilt"
          label="Tilt from flat"
          unit="deg"
          min={0}
          max={90}
          value={roundTenth(tracker.tiltDeg)}
          onChange={(value) =>
            onChange({ ...array, tracker: { ...tracker, tiltDeg: degrees(value) } })
          }
        />
        <NumberField
          testId="control-array-azimuth"
          label="Direction the panels face"
          unit="deg"
          min={0}
          max={360}
          value={roundTenth(tracker.surfaceAzimuthDeg)}
          onChange={(value) =>
            onChange({ ...array, tracker: { ...tracker, surfaceAzimuthDeg: degrees(value) } })
          }
        />
      </div>
    )
  }
  return (
    <>
      {tracker.mode === 'single-axis-crop-favoring' ? (
        <CropHoursFields array={array} tracker={tracker} onChange={onChange} />
      ) : null}
      <NumberField
        testId="control-array-max-rotation"
        label="How far the panels turn"
        unit="deg"
        min={0}
        max={90}
        value={roundTenth(tracker.maxRotationDeg)}
        onChange={(value) =>
          onChange({ ...array, tracker: { ...tracker, maxRotationDeg: degrees(value) } })
        }
      />
      {isSingleAxisTracker(tracker) ? (
        <Toggle
          testId="control-array-backtracking"
          label="Turn back at low sun so the rows don't shade each other"
          checked={tracker.backtracking}
          onChange={(checked) =>
            onChange({ ...array, tracker: { ...tracker, backtracking: checked } })
          }
        />
      ) : null}
    </>
  )
}

export const ArrayPanel = (): ReactElement => {
  const plot = useAppStore((s) => s.plot)
  const latitudeDeg = useAppStore((s) => s.location.latitudeDeg)
  const unit = useLengthUnit()
  const selectedArrayId = useAppStore((s) => s.selectedArrayId)
  const selectArray = useAppStore((s) => s.selectArray)
  const upsertArray = useAppStore((s) => s.upsertArray)
  const removeArray = useAppStore((s) => s.removeArray)
  const hoveredTarget = useAppStore((s) => s.hovered)

  const array = useMemo(
    () => plot?.arrays.find((a) => a.id === selectedArrayId) ?? plot?.arrays[0] ?? null,
    [plot, selectedArrayId],
  )
  const derived = useMemo(() => (array ? derivedArrayMetrics(array) : null), [array])

  const patchGeometry = (patch: Partial<PvArray['geometry']>): void => {
    if (!array) return
    upsertArray({ ...array, geometry: { ...array.geometry, ...patch } })
  }

  return (
    <Panel
      id="array"
      // same rule as the bed panel: it lights up only for the array it is actually showing
      className={
        array !== null && hoveredTarget?.kind === 'array' && hoveredTarget.arrayId === array.id
          ? 'panel-hovered'
          : undefined
      }
      title="Solar panels"
      subtitle="The rows of panels on this plot. Ground cover ratio is computed from row width and row spacing as you edit"
      // the layout search is the press at the top of the step this panel sits in, so it's not
      // offered a second time here
      actions={
        <Action
          testId="action-array-add"
          onClick={() => upsertArray(makeArray(nextArrayIndex(plot?.arrays ?? [])))}
        >
          Add array
        </Action>
      }
    >
      {!array ? (
        <p className="notice notice-idle" data-testid="status-array">
          No array in the plot
        </p>
      ) : (
        <>
          <SelectField
            testId="control-array-select"
            label="Array"
            value={array.id}
            options={(plot?.arrays ?? []).map((a) => [a.id, a.label] as const)}
            onChange={(value) => selectArray(value as typeof array.id)}
          />
          <SelectField
            testId="control-array-tracking"
            label="How the panels follow the sun"
            value={array.tracker.mode}
            options={TRACKING}
            onChange={(mode) => upsertArray(withTracking(array, mode, latitudeDeg))}
          />
          <TrackerFields array={array} onChange={upsertArray} />
          <div className="row">
            <NumberField
              testId="control-array-pitch"
              label="Row spacing, center to center"
              unit={unit}
              min={showLimit(0.5, unit)}
              step={lengthStep(unit, 0.1)}
              value={showLength(array.geometry.pitchM, unit, roundTenth)}
              onChange={(value) =>
                patchGeometry({ pitchM: meters(Math.max(0.5, toMeters(value, unit))) })
              }
            />
            <NumberField
              testId="control-array-collector-width"
              label="Width of one row"
              unit={unit}
              min={showLimit(0.5, unit)}
              step={lengthStep(unit, 0.1)}
              value={showLength(array.geometry.collectorWidthM, unit, roundTenth)}
              onChange={(value) =>
                patchGeometry({ collectorWidthM: meters(Math.max(0.5, toMeters(value, unit))) })
              }
            />
          </div>
          <div className="row">
            <NumberField
              testId="control-array-clearance"
              label={array.tracker.mode === 'fixed' ? 'Headroom underneath' : 'Axis height'}
              unit={unit}
              // a number input steps from its min, so the floor is rounded up to the tenth the
              // step moves in
              min={showLimit(Math.ceil(minClearanceHeightM(array) * 10) / 10, unit)}
              step={lengthStep(unit, 0.1)}
              value={showLength(array.geometry.clearanceHeightM, unit, roundTenth)}
              onChange={(value) =>
                patchGeometry({ clearanceHeightM: meters(toMeters(value, unit)) })
              }
            />
            {isSingleAxisTracker(array.tracker) ? (
              <PanelsAboveAxisField
                array={array}
                tracker={array.tracker}
                unit={unit}
                onChange={upsertArray}
              />
            ) : null}
            <NumberField
              testId="control-array-row-azimuth"
              label="Direction the rows run"
              unit="deg"
              min={0}
              max={360}
              value={roundTenth(array.geometry.rowAzimuthDeg)}
              onChange={(value) => patchGeometry({ rowAzimuthDeg: degrees(value) })}
            />
          </div>
          <div className="row">
            <NumberField
              testId="control-array-row-count"
              label="Number of rows"
              min={1}
              value={array.geometry.rowCount}
              onChange={(value) => patchGeometry({ rowCount: Math.max(1, Math.round(value)) })}
            />
            <NumberField
              testId="control-array-modules-per-row"
              label="Panels per row"
              min={1}
              value={array.geometry.modulesPerRow}
              onChange={(value) => patchGeometry({ modulesPerRow: Math.max(1, Math.round(value)) })}
            />
          </div>
          <div className="row">
            <NumberField
              testId="control-array-module-width"
              label="Panel width"
              unit="m"
              min={0.2}
              step={0.001}
              value={array.module.widthM}
              onChange={(value) =>
                upsertArray({ ...array, module: { ...array.module, widthM: meters(value) } })
              }
            />
            <NumberField
              testId="control-array-module-height"
              label="Panel height"
              unit="m"
              min={0.2}
              step={0.001}
              value={array.module.heightM}
              onChange={(value) =>
                upsertArray({ ...array, module: { ...array.module, heightM: meters(value) } })
              }
            />
          </div>
          <NumberField
            testId="control-array-module-power"
            label="Power of one panel"
            unit="Wp"
            min={1}
            value={array.module.nameplateWp}
            onChange={(value) =>
              upsertArray({ ...array, module: { ...array.module, nameplateWp: wattsPeak(value) } })
            }
          />
          {/*
            The rear side, which the energy chain has always modeled (`crates/agv-sim/src/pv/sheds.rs`
            gives it the sun, the sky and the ground's reflected light, as it gives the front) and
            nothing let a visitor set. Zero is a one-sided panel. The datasheet figure for a bifacial module is
            0.65 to 0.95
          */}
          <SliderField
            testId="control-array-bifaciality"
            label="Rear side output, as a share of the front"
            min={0}
            max={1}
            step={0.05}
            value={array.module.bifacialityFactor}
            display={
              array.module.bifacialityFactor <= 0
                ? 'one-sided panel'
                : `${String(Math.round(array.module.bifacialityFactor * 100))}%`
            }
            onChange={(value) =>
              upsertArray({
                ...array,
                module: {
                  ...array.module,
                  bifacialityFactor: fraction(Math.min(1, Math.max(0, value))),
                },
              })
            }
          />
          <p className="panel-sub" data-testid="readout-array-bifaciality-help">
            The rear side catches the sun when it's behind the panels, the sky it faces and the
            light the ground reflects. The annual energy report below says how much it added, and
            the ground cover on the ground step sets how bright that ground is.
          </p>
          <div className="readouts">
            <Readout
              id="array-gcr"
              label="Ground cover ratio (GCR)"
              value={`${((derived?.groundCoverRatio ?? 0) * 100).toFixed(1)}%`}
            />
            <Readout
              id="array-projected-gcr"
              label="Projected ground cover ratio"
              value={`${((derived?.projectedGroundCoverRatio ?? 0) * 100).toFixed(1)}%`}
            />
            <Readout
              id="array-max-height"
              label="Height at the top of a row"
              value={formatLength(derived?.maxHeightM ?? 0, unit)}
            />
            <Readout
              id="array-nameplate"
              label="Power of all the panels"
              value={`${(derived?.nameplateDcKw ?? 0).toFixed(1)} kW`}
            />
            <Readout
              id="array-row-azimuth"
              label="Direction the rows run"
              value={formatDegrees(array.geometry.rowAzimuthDeg)}
            />
          </div>
          {/*
            The two ratios above are unreadable side by side: both are called GCR, both print a
            percentage, and nothing says which one is which. The difference is worth a sentence. Not
            a longer label: the projected figure is the one that moves when the tilt does and a
            grower changing the tilt is watching it. That sentence defines a term and carries no
            caveat about what the app knows, so it sits behind the InfoTip
          */}
          <InfoTip label="ground cover ratio" testId="info-array-gcr">
            Ground cover ratio (GCR): the panel area divided by the ground the rows stand on. At 40%
            the panels are four tenths the area of their patch of garden. The projected figure
            measures their shadow from straight overhead, so it falls as you tilt the panels up. The
            two are equal only when the panels lie flat. The trade names for the fields above, if
            you have a datasheet to copy from: a panel is a module, the width of one row is the
            collector width, row spacing center to center is the pitch, headroom is the clearance
            height (on a tracker, the height of the axis the panels turn on), turning back at low
            sun is backtracking, and a direction in degrees clockwise from north is an azimuth.
          </InfoTip>
          <Action
            testId="action-array-remove"
            keyShortcuts="Delete Backspace"
            onClick={() => removeArray(array.id)}
          >
            Remove array
          </Action>
        </>
      )}
    </Panel>
  )
}
