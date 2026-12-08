import { create } from 'zustand'
import type { BedId } from '../types/ids'

/**
 * How each of the game's beds looks this morning: its soil wet from the can or the rain, its soil
 * pale while the bed is thirsty, and a marker over a crop that's ready. The game's page writes it
 * from the rules' view and the scene draws it. The planner never writes it, so it's empty there,
 * and the soil reads the last season's report as it always has. It lives in `src/state/`, as
 * `camera-subject.ts` does, since nothing outside the scene may import from `src/scene/`
 * (`src/scene/bundle-boundary.test.ts`)
 */
export interface BedLook {
  /** Watered this morning, or rained on */
  readonly wet: boolean
  /** The rules' word for the bed is "thirsty" */
  readonly thirsty: boolean
  /** The rules' word for the bed is "ready": its crop's harvest window is open */
  readonly ripe: boolean
}

export type BedLooks = Readonly<Record<BedId, BedLook>>

interface BedLookState {
  /** A look for each bed of the game's garden, and empty where the planner's own reading applies */
  readonly looks: BedLooks
  set(looks: BedLooks): void
  clear(): void
}

const NO_LOOKS: BedLooks = {}

export const useBedLook = create<BedLookState>()((set) => ({
  looks: NO_LOOKS,
  set: (looks) => set({ looks }),
  clear: () => set({ looks: NO_LOOKS }),
}))
