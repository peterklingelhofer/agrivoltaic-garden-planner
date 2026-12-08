import { shadeBenefitBonusClaim } from '../recommend/stages/light-gate'
import { weightsClaim } from '../recommend/stages/rank'
import { maxCrowdingYieldPenalty } from '../recommend/stages/space'
import { surroundingsClaim } from '../recommend/surroundings'
import { seasonalParClaim } from '../recommend/yield'
import { awaitAgroCore } from '../sim/rust-core-load'
import { PEST_YIELD_LOSS_AT_FULL_PRESSURE } from '../simulation/pests'
import { isUnsourced } from '../types/cited'
import type { Cited } from '../types/cited'
import { HABIT_CANOPY_CLAIM } from './catalog/schema'
import { FULL_SUN_YIELD_ONE_FIGURE_ALLOWANCE } from './catalog/yields.generated'
import { loadCompanionRules } from './companions'
import { loadCropCatalog } from './crops'
import { dehesaGradient, loadTekRules } from './tek'

export type GapArea =
  | 'crop-light'
  | 'crop-hardiness'
  | 'crop-envelope'
  | 'companion-rule'
  | 'tek-attribution'
  | 'distance-gradient'
  | 'model-constant'

export interface ProvenanceGap {
  readonly area: GapArea
  readonly subject: string
  readonly field: string
  readonly reason: string
}

const gapOf = <T>(
  area: GapArea,
  subject: string,
  field: string,
  cited: Cited<T> | null,
): ProvenanceGap | null =>
  cited !== null && isUnsourced(cited)
    ? { area, subject, field, reason: cited.justification }
    : null

/**
 * The ledger is derived from the shipped data, so a new uncited claim can't be added without
 * appearing here and in the UI
 */
export const provenanceLedger = async (): Promise<readonly ProvenanceGap[]> => {
  const [catalog, rules, tek] = await Promise.all([
    loadCropCatalog(),
    loadCompanionRules(),
    loadTekRules(),
    // the seasonal PAR claim below is the crop-science core's, which lands after the first paint
    awaitAgroCore(import.meta.env),
  ])
  const gaps: ProvenanceGap[] = []

  for (const crop of catalog) {
    const candidates = [
      gapOf('crop-light', crop.id, 'dliMinMolM2Day', crop.light.dliMinMolM2Day),
      gapOf('crop-light', crop.id, 'dliTargetMolM2Day', crop.light.dliTargetMolM2Day),
      gapOf(
        'crop-light',
        crop.id,
        'dliMaxBeforeDisorderMolM2Day',
        crop.light.dliMaxBeforeDisorderMolM2Day,
      ),
      gapOf('crop-light', crop.id, 'maxDesignRsr', crop.light.maxDesignRsr),
      gapOf('crop-hardiness', crop.id, 'coldHardinessMinC', crop.coldHardinessMinC),
    ]
    for (const gap of candidates) if (gap !== null) gaps.push(gap)
    // the basis sentence on an uncited light figure says the sources step lists it as a gap, so
    // it's listed here. `gapOf` can't see it: the record is an inference with a tier of its own,
    // where an unsourced claim carries none, and the tier it carries is the honest one
    if (crop.light.dliMinMolM2Day.citations.length === 0) {
      gaps.push({
        area: 'crop-light',
        subject: crop.id,
        field: 'dliMinMolM2Day',
        reason:
          crop.light.dliMinMolM2Day.provenance === 'inferred'
            ? crop.light.dliMinMolM2Day.basis
            : 'a light figure with no cited study behind it',
      })
    }
    // the crop-vs-crop pH verdict cites the envelope, so an envelope with no work behind it
    // is a claim the suggestion engine would otherwise make silently
    if (crop.envelope.citations.length === 0) {
      gaps.push({
        area: 'crop-envelope',
        subject: crop.id,
        field: 'envelope.citations',
        reason:
          'ECOCROP-style ranges of the conditions this crop tolerates, curated for this catalog, with no cited study that tabulates these numbers',
      })
    }
  }

  for (const rule of rules) {
    if (rule.citations.length === 0) {
      gaps.push({
        area: 'companion-rule',
        subject: rule.id,
        field: 'citations',
        reason: `grade ${rule.grade} rule with no cited study behind it, so it doesn't count toward the score`,
      })
    }
  }

  for (const rule of tek) {
    if (rule.attribution.citations.length === 0) {
      gaps.push({
        area: 'tek-attribution',
        subject: rule.key,
        field: 'attribution.citations',
        reason: 'named peoples without a verified published source',
      })
    }
  }

  const dehesa = dehesaGradient()
  const dehesaGap = gapOf('distance-gradient', dehesa.key, 'samples', dehesa.samples)
  if (dehesaGap !== null) gaps.push(dehesaGap)

  // the model constants declared unsourced outside the catalog rows (Decision Record 23)
  gaps.push(
    {
      area: 'model-constant',
      subject: 'plant habits',
      field: 'leafAreaIndex and lightExtinctionK',
      reason: HABIT_CANOPY_CLAIM.justification,
    },
    {
      area: 'model-constant',
      subject: 'crop ranking',
      field: 'weights',
      reason: weightsClaim().justification,
    },
    {
      area: 'model-constant',
      subject: 'surroundings',
      field: 'shade share per answer',
      reason: surroundingsClaim().justification,
    },
    {
      area: 'model-constant',
      subject: 'yield band',
      field: 'maxCrowdingYieldPenalty',
      reason: maxCrowdingYieldPenalty().justification,
    },
    {
      area: 'model-constant',
      subject: 'season pests',
      field: 'pestYieldLossAtFullPressure',
      reason: PEST_YIELD_LOSS_AT_FULL_PRESSURE.justification,
    },
    {
      area: 'model-constant',
      subject: 'yield band',
      field: 'seasonalParHalfWidth',
      reason: seasonalParClaim().justification,
    },
    {
      area: 'model-constant',
      subject: 'crop ranking',
      field: 'shadeBenefitBonus',
      reason: shadeBenefitBonusClaim().justification,
    },
  )
  // the yields record's own allowance (Decision Record 31): a crop with one published full-sun
  // figure takes a band of that figure plus or minus the median spread of the crops with two or more
  if (FULL_SUN_YIELD_ONE_FIGURE_ALLOWANCE !== null) {
    gaps.push({
      area: 'model-constant',
      subject: 'full-sun yield',
      field: 'oneFigureAllowance',
      reason: `a crop with one published full-sun yield takes a band of that figure plus or minus ${String(Math.round(FULL_SUN_YIELD_ONE_FIGURE_ALLOWANCE * 100))}%, the median half-width over the midpoint among the crops with two or more figures, with no source behind the allowance`,
    })
  }

  return gaps
}

export const gapsByArea = (gaps: readonly ProvenanceGap[]): ReadonlyMap<GapArea, number> => {
  const counts = new Map<GapArea, number>()
  for (const gap of gaps) counts.set(gap.area, (counts.get(gap.area) ?? 0) + 1)
  return counts
}
