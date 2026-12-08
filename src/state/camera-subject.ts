import { create } from 'zustand'
import type { BedId } from '../types/ids'

/**
 * What the camera is showing: the whole plot, or one bed. The planner frames the plot and never
 * says otherwise. The game's page points the camera at the chosen bed while its camera follows
 * the bed, and the scene's `useGuidedTour` flies there and back. Kept here rather than under
 * `src/scene/`, which nothing outside the scene may import (`src/scene/bundle-boundary.test.ts`)
 */
export type CameraSubject = { readonly kind: 'plot' } | { readonly kind: 'bed'; readonly id: BedId }

interface CameraSubjectState {
  readonly subject: CameraSubject
  set(subject: CameraSubject): void
}

export const useCameraSubject = create<CameraSubjectState>()((set) => ({
  subject: { kind: 'plot' },
  set: (subject) => set({ subject }),
}))
