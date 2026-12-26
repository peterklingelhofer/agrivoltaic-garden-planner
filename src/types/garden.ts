import type { Polygon2D, Vec2M } from './geo'
import type { BedId, CropId, CultivarId, ObstructionId, PlantingId, PlotId, SiteId } from './ids'
import type { GroundCover } from './ground'
import type { PvArray } from './pv'
import type { SoilProfile } from './site'
import type {
  DayOfYear,
  Degrees,
  Fraction,
  Meters,
  MillimetersPerYear,
  SquareMeters,
} from './units'
import { millimetersPerYear } from './units'

export type IrrigationMethod = 'none' | 'hand' | 'sprinkler' | 'drip' | 'subsurface-drip' | 'flood'

export interface Irrigation {
  readonly method: IrrigationMethod
  readonly available: boolean
  readonly appliedMmPerYear: MillimetersPerYear
}

/** What a bed is watered with by default, the drip figure `makeBed` has always used */
export const DEFAULT_IRRIGATION_MM_PER_YEAR = millimetersPerYear(180)

/**
 * The watering a bed gets, from the method alone. "None" is the one answer that means no water
 * to count on, so the rules' `available` flag and the applied depth follow it, and nothing can
 * set a method that disagrees with the flag
 */
export const irrigationOf = (
  method: IrrigationMethod,
  appliedMmPerYear: MillimetersPerYear = DEFAULT_IRRIGATION_MM_PER_YEAR,
): Irrigation => ({
  method,
  available: method !== 'none',
  appliedMmPerYear: method === 'none' ? millimetersPerYear(0) : appliedMmPerYear,
})

export type CanopyTier = 'overstory' | 'mid-canopy' | 'shrub' | 'herb-ground'

export type MicroclimateModifierKind =
  | 'thermal-mass'
  | 'windbreak'
  | 'water-body'
  | 'stone-wall'
  | 'hedge'

export interface MicroclimateModifier {
  readonly kind: MicroclimateModifierKind
  readonly footprint: Polygon2D
  readonly heightM: Meters
}

export type WaterHarvestingScale = 'micro-basin' | 'macro-catchment'

export interface WaterHarvestingElement {
  readonly scale: WaterHarvestingScale
  readonly footprint: Polygon2D
}

export type PlantingRole = 'target-crop' | 'nurse' | 'insectary' | 'cover' | 'trap'

/**
 * A support plant is in the bed for the job its role names, so nothing lists a harvest of it. A
 * catalog food crop carries a null role, and its planting carries `target-crop`
 */
export const isSupportRole = (role: PlantingRole | null | undefined): boolean =>
  (role ?? 'target-crop') !== 'target-crop'

export interface Planting {
  readonly id: PlantingId
  readonly bedId: BedId
  readonly cropId: CropId
  readonly cultivarId: CultivarId | null
  readonly role: PlantingRole
  readonly tier: CanopyTier
  readonly sowDay: DayOfYear
  /** True where the grower chose the day, so the job list keeps it when the calendar moves */
  readonly sowTyped?: boolean
  readonly harvestStartDay: DayOfYear
  readonly harvestEndDay: DayOfYear
  readonly plantCount: number
}

export interface Bed {
  readonly id: BedId
  readonly label: string
  readonly footprint: Polygon2D
  readonly areaM2: SquareMeters
  readonly soil: SoilProfile
  readonly irrigation: Irrigation
  readonly raisedHeightM: Meters
  readonly modifiers: readonly MicroclimateModifier[]
  readonly waterHarvesting: readonly WaterHarvestingElement[]
  readonly plantings: readonly Planting[]
}

/**
 * A house, drawn as a box opaque from the ground to its eaves. The light bake shades with its
 * five faces the way it shades with a panel (Decision Record 26)
 */
export interface House {
  readonly id: ObstructionId
  readonly kind: 'house'
  readonly label: string
  /** Four corners in plot meters. The walls stand on its edges and the top lies at `heightM` */
  readonly footprint: Polygon2D
  /** Ground to eaves */
  readonly heightM: Meters
}

/**
 * A tree, as the box its crown fills: the footprint is the crown seen from above, the crown runs
 * from `crownBaseM` up to `heightM` on a trunk the bake ignores, and light through the crown is
 * scaled by one transmittance in leaf and another leafless (Decision Record 26). The leafless
 * months are the ones outside the site's growing window. An evergreen keeps the in-leaf figure
 * all year
 */
export interface Tree {
  readonly id: ObstructionId
  readonly kind: 'tree'
  readonly label: string
  /** Four corners in plot meters, the crown seen from above */
  readonly footprint: Polygon2D
  /** Ground to the underside of the crown */
  readonly crownBaseM: Meters
  /** Ground to the top of the crown */
  readonly heightM: Meters
  readonly evergreen: boolean
  /** The share of light that passes the crown in leaf */
  readonly transmittance: Fraction
  /** The share that passes the bare crown. Unused while `evergreen` */
  readonly leaflessTransmittance: Fraction
}

/** Something standing near the space that shades it, inside the boundary or outside it */
export type Obstruction = House | Tree

export type ObstructionKind = Obstruction['kind']

export interface GardenPlot {
  readonly id: PlotId
  readonly siteId: SiteId
  readonly label: string
  readonly boundary: Polygon2D
  readonly northOffsetDeg: Degrees
  readonly originOffsetM: Vec2M
  readonly beds: readonly Bed[]
  readonly arrays: readonly PvArray[]
  /** What stands near the space and shades it, inside the boundary or outside it */
  readonly obstructions: readonly Obstruction[]
  /** What is lying on the ground, which sets its albedo. See `src/types/ground.ts` */
  readonly groundCover: GroundCover
}
