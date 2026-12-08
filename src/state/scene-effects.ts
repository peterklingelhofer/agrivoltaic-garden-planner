import { create } from 'zustand'
import type { Planting } from '../types/garden'
import type { BedId, PlantingId } from '../types/ids'

/**
 * What the game's page asks the scene to show for a moment: the water a bed was given, a crop
 * sown in a bed growing in plant by plant, and a harvest leaving a bed plant by plant, or picking
 * over a plant that stands on. The planner never writes it. Each effect carries when it began, and
 * the scene takes it down once its moment has passed
 */

export interface Watering {
  readonly id: number
  readonly bedId: BedId
  /** `performance.now()` when the water was given */
  readonly startedAt: number
}

export interface Sowing {
  readonly id: number
  readonly bedId: BedId
  /** The planting sown, which the plot already holds, drawn growing in */
  readonly plantingId: PlantingId
  readonly startedAt: number
}

export interface Harvest {
  readonly id: number
  readonly bedId: BedId
  /** The planting as it stood, drawn going plant by plant, or dipping where it stands on */
  readonly planting: Planting
  /** The plant stands on, picked over: a perennial, or a crop dug up stands on nowhere */
  readonly kept: boolean
  readonly startedAt: number
}

/** How long the water falls, in seconds */
export const WATERING_S = 1.6
/** How long a planting takes to grow in, in seconds: the plants come up one after another across it */
export const PLANTING_S = 1
/** How long a harvest takes, in seconds: the plants go one after another across it */
export const HARVEST_S = 1.2

interface SceneEffectsState {
  readonly watering: readonly Watering[]
  readonly sowings: readonly Sowing[]
  readonly harvests: readonly Harvest[]
  water(bedId: BedId, startedAt?: number): void
  plant(bedId: BedId, plantingId: PlantingId, startedAt?: number): void
  harvest(bedId: BedId, planting: Planting, kept: boolean, startedAt?: number): void
  /** The effect's moment has passed */
  finish(id: number): void
}

let last = 0

export const useSceneEffects = create<SceneEffectsState>()((set) => ({
  watering: [],
  sowings: [],
  harvests: [],
  water: (bedId, startedAt = performance.now()) => {
    last += 1
    set((state) => ({ watering: [...state.watering, { id: last, bedId, startedAt }] }))
  },
  plant: (bedId, plantingId, startedAt = performance.now()) => {
    last += 1
    set((state) => ({ sowings: [...state.sowings, { id: last, bedId, plantingId, startedAt }] }))
  },
  harvest: (bedId, planting, kept, startedAt = performance.now()) => {
    last += 1
    set((state) => ({
      // one harvest of a planting at a time
      harvests: [
        ...state.harvests.filter((each) => each.planting.id !== planting.id),
        { id: last, bedId, planting, kept, startedAt },
      ],
    }))
  },
  finish: (id) =>
    set((state) => ({
      watering: state.watering.filter((each) => each.id !== id),
      sowings: state.sowings.filter((each) => each.id !== id),
      harvests: state.harvests.filter((each) => each.id !== id),
    })),
}))
