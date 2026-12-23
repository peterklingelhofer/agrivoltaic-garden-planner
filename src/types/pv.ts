import type { Polygon3D, UnitVec3, Vec2M } from './geo'
import type { ArrayId, PanelId } from './ids'
import type {
  Degrees,
  EpochMillis,
  Fraction,
  KilowattsAc,
  KilowattsDc,
  Meters,
  WattsPeak,
} from './units'

export type TrackingMode =
  | 'fixed'
  | 'single-axis-horizontal-ns'
  | 'single-axis-tilted'
  | 'dual-axis'
  | 'single-axis-crop-favoring'

export interface ModuleSpec {
  readonly widthM: Meters
  readonly heightM: Meters
  readonly nameplateWp: WattsPeak
  readonly bifacialityFactor: Fraction
  readonly transmittanceFraction: Fraction
  readonly rearReflectance: Fraction
  readonly backsheet: 'glass-glass' | 'white' | 'black'
}

export interface RowGeometry {
  readonly collectorWidthM: Meters
  readonly pitchM: Meters
  readonly rowLengthM: Meters
  readonly rowCount: number
  readonly modulesPerRow: number
  readonly clearanceHeightM: Meters
  readonly rowAzimuthDeg: Degrees
  readonly originM: Vec2M
}

export interface FixedTilt {
  readonly mode: 'fixed'
  readonly tiltDeg: Degrees
  readonly surfaceAzimuthDeg: Degrees
}

/**
 * A torque tube along the rows. Its tilt is pvlib's `axis_tilt`: the axis points toward its azimuth
 * and descends toward it, so on a tilted axis the end that way is the low one, standing at the
 * clearance height, and the other end climbs the row's length times the sine of the tilt above it
 */
export interface SingleAxisTracking {
  readonly mode: 'single-axis-horizontal-ns' | 'single-axis-tilted'
  readonly axisTiltDeg: Degrees
  readonly axisAzimuthDeg: Degrees
  readonly maxRotationDeg: Degrees
  readonly backtracking: boolean
  /**
   * How far the module plane stands above the rotation axis, along the plane's normal, so it turns
   * with the panels. Absent means the default for the module stack (`panelsAboveAxisM` in
   * `src/sim/geometry.ts`). The crop-favoring mode carries it too, through the `Omit` below
   */
  readonly panelsAboveAxisM?: Meters
}

export interface DualAxisTracking {
  readonly mode: 'dual-axis'
  readonly maxRotationDeg: Degrees
  readonly minElevationDeg: Degrees
}

/**
 * A level single-axis tracker that follows the sun between two solar hours and turns edge-on to
 * it for the rest of the day, as far as its stop allows, so the direct light passes between the
 * panels to the crop. Solar time puts the sun's highest point at 12. An empty window, the two
 * hours equal, is edge-on all day (Decision Record 32)
 */
export interface CropFavoringTracking extends Omit<SingleAxisTracking, 'mode'> {
  readonly mode: 'single-axis-crop-favoring'
  readonly trackFromSolarHour: number
  readonly trackUntilSolarHour: number
}

export type TrackerConfig = FixedTilt | SingleAxisTracking | DualAxisTracking | CropFavoringTracking

/** The modes that turn about one axis along their rows, the only ones that can backtrack */
export const isSingleAxisTracker = (
  tracker: TrackerConfig,
): tracker is SingleAxisTracking | CropFavoringTracking =>
  tracker.mode === 'single-axis-horizontal-ns' ||
  tracker.mode === 'single-axis-tilted' ||
  tracker.mode === 'single-axis-crop-favoring'

export interface DerivedArrayMetrics {
  readonly groundCoverRatio: Fraction
  readonly projectedGroundCoverRatio: Fraction
  readonly maxHeightM: Meters
  readonly nameplateDcKw: KilowattsDc
  /** Inverter AC rating at the default DC:AC ratio, the figure an AC cap is measured against */
  readonly nameplateAcKw: KilowattsAc
}

export interface PvArray {
  readonly id: ArrayId
  readonly label: string
  readonly geometry: RowGeometry
  readonly tracker: TrackerConfig
  readonly module: ModuleSpec
  readonly derived: DerivedArrayMetrics
}

/** A quad the light bake ray-tests: a panel, or a face of a drawn house or tree */
export interface Occluder {
  readonly corners: Polygon3D
  /**
   * A panel's unit normal. The glass on both of its faces mirrors light on to the ground. Absent on
   * a face of a drawn house or tree, which sends none on
   */
  readonly normal?: UnitVec3
  /** The share of light that passes this quad. Absent means the kernel's own scalar */
  readonly transmittance?: Fraction
  /** The share that passes leafless. Absent means the same as `transmittance` */
  readonly leaflessTransmittance?: Fraction
}

export interface PanelPolygon extends Occluder {
  readonly id: PanelId
  readonly arrayId: ArrayId
  readonly rowIndex: number
  readonly columnIndex: number
  readonly normal: UnitVec3
  readonly tiltDeg: Degrees
  readonly surfaceAzimuthDeg: Degrees
  readonly atUtcMillis: EpochMillis
}

export interface PanelSnapshot {
  readonly atUtcMillis: EpochMillis
  readonly panels: readonly PanelPolygon[]
}
