import {
  rustAnswersInForce,
  rustDrawnPhrase,
  rustRecommendConstants,
  rustShadedBySurroundings,
  rustSurroundingsInForce,
  rustSurroundingsNote,
  rustSurroundingsShare,
  type SurroundingsAnswers,
} from '../sim/rust-agro'
import type { UnsourcedCited } from '../types/cited'
import type { Obstruction } from '../types/garden'
import type { BedLight } from '../types/light'
import type { SiteExposure } from '../types/onboarding'
import type { Fraction } from '../types/units'

/**
 * How much of the sky's light the things already around a space take before any panel does is
 * `crates/agv-agro/src/recommend/surroundings.rs`, tested in `crates/agv-agro/tests/recommend_spec.rs`.
 * The store, the layout search and the design search dim a bed's light through
 * `shadedBySurroundings` here, so the three stay in step
 */
export type { SurroundingsAnswers }

/**
 * The share each answer to "What is already around the space?" takes: a third of the day's light
 * for a space shaded in the morning or the evening, three fifths for one something tall stands over
 * for most of the day. A plain value, because the surroundings step's help line is built from it
 * when its module loads, before the crop science lands. `src/simulation/constants-parity.test.ts`
 * holds it to the Rust's `surroundings_shade`
 */
export const SURROUNDINGS_SHADE: Readonly<Record<SiteExposure, Fraction>> = {
  open: 0 as Fraction,
  'partly-sheltered': 0.3 as Fraction,
  overshadowed: 0.6 as Fraction,
}

/** The three shares declared unsourced, a design choice of this app (`surroundings_claim`) */
export const surroundingsClaim = (): UnsourcedCited<Readonly<Record<string, Fraction>>> =>
  rustRecommendConstants().surroundingsClaim

/**
 * The share the grower's answer takes: their typed figure where they typed one, or the card's
 * (`surroundings_share`)
 */
export const surroundingsShare = (answers: SurroundingsAnswers): Fraction =>
  rustSurroundingsShare(answers)

/**
 * The answers the share reads: the grower's own unless a house or a tree is drawn, which answers the
 * question instead, so they read as open sky and no figure (Decision Record 26), `answers_in_force`.
 * Every other field of the answers comes back as it was
 */
export const answersInForce = <T extends SurroundingsAnswers>(
  obstructions: readonly Obstruction[],
  answers: T,
): T => ({ ...answers, ...rustAnswersInForce(obstructions, answers) })

/**
 * The share the answers in force take: 0 while anything is drawn, the grower's otherwise
 * (`surroundings_in_force`)
 */
export const surroundingsInForce = (
  obstructions: readonly Obstruction[],
  answers: SurroundingsAnswers,
): Fraction => rustSurroundingsInForce(obstructions, answers)

/**
 * A bed's light with the surroundings' share taken off the under-array figures, so they carry the
 * compounded shade, and the baked mean left as the bake left it, `shaded_by_surroundings`. A share
 * of 0 changes nothing, so it returns the same object without a crossing, and a bake in open sky
 * isn't copied for nothing
 */
export const shadedBySurroundings = (light: BedLight, share: Fraction): BedLight =>
  share === 0 ? light : rustShadedBySurroundings(light, share)

/** What is drawn, read out: "a house", "2 houses and a tree" (Decision Record 26), `drawn_phrase` */
export const drawnPhrase = (obstructions: readonly Obstruction[]): string =>
  rustDrawnPhrase(obstructions)

/**
 * The sentence the light step prints beside the figures, or null where nothing was taken
 * (`surroundings_note`)
 */
export const surroundingsNote = (
  answers: SurroundingsAnswers,
  obstructions: readonly Obstruction[],
): string | null => rustSurroundingsNote(answers, obstructions)
