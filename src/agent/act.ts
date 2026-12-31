import { buildAgenda } from '../recommend/agenda'
import { ruleJoinsPair } from '../recommend/compatibility'
import { geocode } from '../data/geocode'
import { usStateOf } from '../data/retail-price'
import type { PlanRefusal } from '../recommend/planting'
import { dayOfYearAt } from '../state/sun'
import { waterBalanceView } from '../state/water'
import type { Agenda, AgendaItem } from '../types/agenda'
import { extentOf, polygonAreaM2, polygonOf, rectangleRing, vec2 } from '../state/geom'
import { makeBed, nextBedIndex, soilForSite } from '../state/defaults'
import { placeIsIn } from '../state/light-freshness'
import { OBJECTIVE_PRESETS, plotSizeOf } from '../state/onboarding'
import type { AppState, OnboardingStep } from '../state/slices'
import type { CitationId } from '../types/citation-ids.generated'
import type { BedId, CropId } from '../types/ids'
import type { CandidateArchetype, ScenarioSet } from '../types/onboarding'
import { degrees, meters } from '../types/units'

/**
 * How far one asking moves the panels.
 *
 * The same steps `ArrayPanel`'s own controls use, so saying it and typing it move the garden by
 * the same amount, and so that asking twice is the obvious way to ask for more
 */
export const PANEL_STEP_M = 0.5
export const TILT_STEP_DEG = 5
import { QUESTION_STEPS } from './conversation'
import type { IntentId } from './intent'
import {
  type AgentReply,
  type ArrayAssumptions,
  type BedLightVerdict,
  type BlockedNeed,
  type Capability,
  mergeReplies,
  reply,
  type Utterance,
} from './reply'
import type { Slots, Understanding } from './understand'

/**
 * The tool layer: what each intent does to the store.
 *
 * Everything here goes through the store's own actions and through nothing else, which is the
 * same rule `applyDesign` already follows. There's no second path that writes a bed, no
 * shortcut that skips a refusal, and no arithmetic performed on a figure. If the agent can do it,
 * a person could already have done it by pressing something, and it happens by the same code
 *
 * Kept apart from `lexical.ts` because understanding a sentence and acting on it fail
 * differently and are worth being wrong about separately: a misrouted sentence is a wrong answer,
 * and a mis-applied action is a changed garden
 */

export interface ActContext {
  /** Read fresh on every access: an action taken three lines ago has already changed the state */
  readonly state: () => AppState
  readonly signal?: AbortSignal | null
}

/**
 * Recording that this question now has an answer.
 *
 * It doesn't advance anything. Moving the conversation on is the caller's job, because what to
 * ask next depends on everything that has been answered: see `agent/conversation.ts`
 */
const noted = (step: OnboardingStep): Utterance => ({ kind: 'noted', step })

const blocked = (need: BlockedNeed, offer: readonly IntentId[] = []): AgentReply =>
  reply([{ kind: 'blocked', need }], { offer })

/**
 * What to say when the light bake hasn't produced what the question needs: start it.
 *
 * Asking for a design is no answer here: `applyDesign` clears `compliance` and nothing re-bakes it,
 * so a garden can be designed, applied and its beds filled, an electricity figure returned, and the
 * question of whether it's legal is STILL answered as though the sun hadn't been run. A dead end
 * worded as a next step is worse than a refusal, because it sends somebody round the loop again.
 *
 * So it starts the run, exactly the way `ask-energy` starts the annual one, and says so. Not
 * started twice: `progress` is non-null while a bake is in flight, and a second press of a
 * question shouldn't queue a second year of light simulation. And not before the place is in,
 * where a run could only fail: `useAutoLight` starts one once it lands, unless the automatic runs
 * are off
 */
const needsLight = (state: AppState): AgentReply => {
  const plot = state.plot
  /*
    A garden with no panels is still a garden. `no-array-control` is one of the five designs the
    search offers, it's the crop denominator of the land equivalent ratio, and a visitor can apply
    it like any other. Gating on `arrays.length` would tell somebody who had just chosen a layout
    that they hadn't computed any layouts yet, and offer them the search they had already run: the
    same permanent dead end the comment above `needsLight` describes, reached from the other side.

    It stayed hidden because which of the five wins turns on scores a hair apart, and the control
    hadn't been landing on top.
    What is needed here is a plot worth baking, and beds alone are enough: the open sky over them
    is a light answer, and it's the one the control exists to give
  */
  if (plot === null || (plot.arrays.length === 0 && plot.beds.length === 0))
    return blocked('designs', ['propose-designs'])
  /*
    The bake and the ranking are two different runs, and asking for the wrong one repeats work that
    already finished. A garden whose light was already computed, with nothing yet ranked from it,
    doesn't need the sun run again: it needs `recommend`, which reads `bedLight` without retracing
    it. Calling the bake regardless would restart a bake that had already landed, every time a
    question needed only the ranking that follows it
  */
  if (state.raster.status === 'ready' && state.sets.status !== 'ready') {
    // `sets` keeps the last ranking while the next one runs, so the flag is what says one is
    if (state.sets.status !== 'loading' && !state.ranking) void state.recommend()
    return blocked('ranking-running', ['list-crops', 'describe-garden'])
  }
  if (state.progress === null && placeIsIn(state)) void state.runFinal()
  return blocked('light-running', ['propose-designs', 'describe-garden'])
}

const cropNames = (state: AppState): readonly CropId[] =>
  state.catalog.status === 'ready' ? state.catalog.value.map((crop) => crop.id) : []

/**
 * Whether a sentence is asking about the shaded ground specifically, in the two ways growers say
 * it. `slots.subject` carries the sentence verbatim for any intent whose slot is `subject`, which
 * `list-crops` is
 */
const asksAboutShade = (subject: string | null): boolean => {
  const said = (subject ?? '').toLowerCase()
  return said.includes('under the panel') || said.includes('in the shade') || said.includes('shady')
}

/** The bed or beds this garden's own light measurement puts at the bottom, for "under the panels" */
const darkestBedIds = (state: AppState): readonly BedId[] => {
  if (state.bedLight.length === 0) return []
  const dimmest = Math.min(...state.bedLight.map((entry) => entry.annualMeanDliMolM2Day))
  return state.bedLight
    .filter((entry) => entry.annualMeanDliMolM2Day === dimmest)
    .map((entry) => entry.bedId)
}

/**
 * The crops the ranking currently puts at the top, for a bed or beds.
 *
 * Deliberately drawn from `sets`, as is. The ranking is the product's own answer to "what can I
 * grow here", it's already gated on this bed's measured light, and a second opinion assembled in
 * the agent layer would be a second answer to the one question the whole app exists to answer.
 * `bedIds` of `null` means every bed with a ranking, which is what a plain "what can I grow" asks.
 * An excluded verdict is left out everywhere, because a crop the ranking rules out isn't a top
 * pick, and showing it beside the top picks reads as an arbitrary, truncated list
 */
const rankedCropsForBeds = (
  state: AppState,
  bedIds: readonly BedId[] | null,
  limit: number,
): readonly CropId[] => {
  if (state.sets.status !== 'ready') return []
  const sets =
    bedIds === null
      ? state.sets.value
      : state.sets.value.filter((set) => bedIds.includes(set.bedId))
  const seen = new Set<CropId>()
  for (const set of sets) {
    for (const entry of set.ranked) {
      if (entry.outcome.verdict === 'excluded') continue
      if (seen.size < limit) seen.add(entry.cropId)
    }
  }
  return [...seen]
}

/** What is already growing in a bed or beds, so a ranking and a planting can be read side by side */
const plantedIn = (state: AppState, bedIds: readonly BedId[] | null): readonly CropId[] => {
  const plot = state.plot
  if (plot === null) return []
  const beds = bedIds === null ? plot.beds : plot.beds.filter((bed) => bedIds.includes(bed.id))
  return [...new Set(beds.flatMap((bed) => bed.plantings.map((entry) => entry.cropId)))]
}

/** Of a list of crops, the ones the catalog carries a cover-crop role for */
const coverCropIdsOf = (state: AppState, cropIds: readonly CropId[]): readonly CropId[] => {
  if (state.catalog.status !== 'ready') return []
  const roles = new Map(state.catalog.value.map((crop) => [crop.id, crop.role]))
  return cropIds.filter((id) => {
    const role = roles.get(id) ?? null
    return role !== null && role !== 'target-crop'
  })
}

/** The array's own headroom, spacing and tilt, in the design's unit, which `panels-adjusted` reads through too */
const arrayAssumptions = (state: AppState): ArrayAssumptions | null => {
  const array = state.plot?.arrays[0]
  if (array === undefined) return null
  return {
    clearanceM: array.geometry.clearanceHeightM as number,
    pitchM: array.geometry.pitchM as number,
    rowCount: array.geometry.rowCount,
    unit: state.lengthUnit,
    tiltDeg: array.tracker.mode === 'fixed' ? (array.tracker.tiltDeg as number) : null,
  }
}

/**
 * What is worth asking about right now, read off the store.
 *
 * A session with no plot yet has nothing to grow, spend or plant, and offering those anyway would
 * have the `no-reason` fallback inventing answers of its own. `sources` is always there: the
 * reference shelf doesn't depend on anything this garden has done yet
 */
const capabilitiesNow = (state: AppState): readonly Capability[] => {
  const plot = state.plot
  const list: Capability[] = []
  if (plot !== null) list.push('grow')
  if (plot !== null && plot.arrays.length > 0) list.push('energy')
  if (plot !== null && plot.beds.length > 0) list.push('calendar', 'season')
  list.push('sources')
  return list
}

/** The year a reproduction has to match: the last season actually run, or the one configured */
const yearLabelOf = (state: AppState): string => {
  const last = state.simulation.reports[state.simulation.reports.length - 1]
  return last?.year.label ?? state.simulation.yearChoice
}

/** The raster's own methods, read off the run that actually produced it */
const rasterMethodsOf = (
  state: AppState,
): { skyModel: string; sunDirectionCount: number; cellSizeM: number; backend: string } | null =>
  state.raster.status === 'ready'
    ? {
        skyModel: state.raster.value.quality.subdivision,
        sunDirectionCount: state.raster.value.quality.sunDirectionCount,
        cellSizeM: state.raster.value.grid.cellSizeM as number,
        backend: state.options.backend,
      }
    : null

/** The USDA rating where the site carries one, else whichever the site does carry */
const usdaZoneLabel = (state: AppState): string | null => {
  if (state.site.status !== 'ready') return null
  const ratings = state.site.value.hardiness
  return (ratings.find((rating) => rating.scheme === 'usda-2023') ?? ratings[0])?.zoneLabel ?? null
}

/**
 * A subject with no crop named in it still names something, most of the time: this app's own
 * methods, or what it knows about the place. Tried before the crop-shaped explanations, because
 * none of these mention a crop and a "why" that does is routed to those instead
 */
const explainWithoutACrop = (state: AppState, subject: string): AgentReply | null => {
  const said = subject.toLowerCase()
  const asksMethod =
    said.includes('light model') ||
    said.includes('resolution') ||
    said.includes('sky model') ||
    said.includes('sun position') ||
    said.includes('sun direction') ||
    said.includes('cell size') ||
    said.includes('spatial') ||
    said.includes('temporal') ||
    said.includes('reproduce') ||
    said.includes('yield band') ||
    said.includes('which studies') ||
    said.includes('is the yield')
  if (asksMethod) {
    // the step is set so the editor opens on it, and the conversation stays on screen with the
    // answer in it
    state.setSidebarStep('light')
    return reply([
      {
        kind: 'methods',
        raster: rasterMethodsOf(state),
        seed: state.simulation.seed,
        yearLabel: yearLabelOf(state),
      },
    ])
  }
  /*
    "Will this work in New Jersey" names no crop and asks nothing the ranking has an opinion
    about. It asks about the place itself. `work` alone is too common a word to gate on, so it's
    paired with a locative the way somebody actually asks it: here, in, at, near
  */
  const asksPlace = /\bwork(s|ed|ing)?\b/.test(said) && /\b(here|in|at|near)\b/.test(said)
  if (asksPlace) {
    const curve = state.site.status === 'ready' ? state.site.value.frost[0] : undefined
    return reply([
      {
        kind: 'growing-here',
        locationLabel: state.locationLabel,
        hardinessZoneLabel: usdaZoneLabel(state),
        // no count where the record holds no frost at this setting: there's no season to count
        frostFreeDays:
          curve === undefined || curve.frostFree[state.frostPercentile]
            ? null
            : (curve.frostFreeDays[state.frostPercentile] as number),
      },
    ])
  }
  return null
}

const plantedCrops = (state: AppState): readonly CropId[] => {
  const plot = state.plot
  if (plot === null) return []
  return [...new Set(plot.beds.flatMap((bed) => bed.plantings.map((entry) => entry.cropId)))]
}

/** The crops the grower asked for, which is what a planting report answers about first */
const wantedCrops = (state: AppState): ReadonlySet<CropId> =>
  new Set(
    state.preferences.entries
      .filter((entry) => entry.kind === 'prefer' || entry.kind === 'require')
      .map((entry) => entry.cropId),
  )

/**
 * The planner's refusals as the grower reads them: verbatim for a crop they asked for, and one
 * line counting the rest.
 *
 * "Fill the beds" came back with twenty lines of trees that "stay for years, so it joins a bed
 * only when you ask for it", about crops nobody had named, and a wall of notes is read as
 * carefully as none. The reasons stay in the plants step, one per crop, where they were already
 */
const refusalLines = (
  refusals: readonly PlanRefusal[],
  wanted: ReadonlySet<CropId>,
): readonly Utterance[] => {
  const theirs = refusals.filter((refusal) => wanted.has(refusal.cropId))
  const others = [
    ...new Set(
      refusals.filter((refusal) => !wanted.has(refusal.cropId)).map((refusal) => refusal.cropId),
    ),
  ]
  return [
    ...(theirs.length > 0 ? [{ kind: 'refusals' as const, refusals: theirs }] : []),
    ...(others.length > 0
      ? [{ kind: 'left-out' as const, count: others.length, sample: others.slice(0, 3) }]
      : []),
  ]
}

const summarize = (state: AppState): AgentReply => {
  const plot = state.plot
  if (plot === null) return blocked('plot')
  return reply(
    [
      {
        kind: 'garden',
        summary: {
          locationLabel: state.locationLabel,
          bedCount: plot.beds.length,
          arrayCount: plot.arrays.length,
          plantingCount: plot.beds.reduce((total, bed) => total + bed.plantings.length, 0),
          plantedCropIds: plantedCrops(state),
          plotAreaM2: polygonAreaM2(plot.boundary),
          unit: state.lengthUnit,
        },
      },
    ],
    { offer: ['list-crops', 'propose-designs'] },
  )
}

/**
 * The ranking's verdict on one crop in each bed, with the light it measured there.
 *
 * `bedIds` of null means every bed. A bed the ranking hasn't reached, such as one added a moment
 * ago, has no verdict and is left out, and a caller falls back to every bed before answering
 */
const cropLight = (
  state: AppState,
  cropId: CropId,
  bedIds: readonly BedId[] | null,
): Utterance | null => {
  const plot = state.plot
  if (state.sets.status !== 'ready' || plot === null) return null
  const beds: BedLightVerdict[] = state.sets.value.flatMap((set) => {
    if (bedIds !== null && !bedIds.includes(set.bedId)) return []
    const entry = set.ranked.find((candidate) => candidate.cropId === cropId)
    const label = plot.beds.find((bed) => bed.id === set.bedId)?.label
    if (entry === undefined || label === undefined) return []
    return [
      {
        label,
        dliMolM2Day: entry.light.meanDliMolM2Day as number,
        limiting: entry.outcome.verdict === 'recommended' ? null : entry.outcome.limiting,
      },
    ]
  })
  return beds.length === 0 ? null : { kind: 'crop-light', cropId, beds }
}

/**
 * What the ranking made of these crops, one verdict each, best across every bed.
 *
 * Shared by `explain` and by filling the beds. A grower who says "I want tomatoes" and is handed a
 * garden of lingonberry has been answered, in a way, and still has to be told why: the one sentence
 * they need is the ranking's own reason
 */
const verdictsFor = (state: AppState, cropIds: readonly CropId[]): readonly Utterance[] =>
  cropIds.flatMap((cropId): readonly Utterance[] => {
    /*
      The kindest verdict across every bed, because a crop refused in the shaded bed and
      recommended in the bright one isn't refused: answering with the first bed's opinion would
      tell somebody they can't grow a thing that is already growing two meters away
    */
    const entries =
      state.sets.status === 'ready'
        ? state.sets.value.flatMap((set) => set.ranked.filter((e) => e.cropId === cropId))
        : []
    if (entries.length === 0) return []
    const best = entries.find((e) => e.outcome.verdict === 'recommended') ?? entries[0]
    if (best === undefined) return []
    return [
      {
        kind: 'verdict',
        cropId,
        limiting: best.outcome.verdict === 'recommended' ? null : best.outcome.limiting,
      },
    ]
  })

/** Whether it's about the layouts on offer: which one, the best one, the one that makes the most */
const asksAboutLayouts = (subject: string | null): boolean => {
  const said = (subject ?? '').toLowerCase()
  return (
    /\b(which|best|most|layout|layouts|design|designs|option|options|one)\b/.test(said) &&
    /\b(power|electricity|energy|kwh|food|yield|harvest|light|layout|layouts|design|designs|option|options|recommend|one)\b/.test(
      said,
    )
  )
}

/** The layouts offered, with each one's own figures, as one utterance */
const designsUtterance = (set: ScenarioSet): Utterance => ({
  kind: 'designs',
  archetypes: set.scenarios.map((entry) => entry.candidate.archetype),
  recommended: set.recommendedArchetype,
  notConsidered: set.notConsidered,
  // each layout's own figures, so "which one makes the most" has its answer on screen
  figures: set.scenarios.map((entry) => ({
    archetype: entry.candidate.archetype,
    annualAcKwh: entry.production.annualAcKwh as number,
    bedsWithLight: entry.lightAdequateBeds,
    bedCount: entry.layout.beds.length,
  })),
})

/** Whether the question is about light, however it was put */
const asksAboutLight = (subject: string | null): boolean =>
  /\b(sun|sunny|sunlight|light|shade|shady|dark|darker)\b/.test((subject ?? '').toLowerCase())

/** Whether it's about what the panels cost the harvest, which the seasons step can answer */
const asksPanelCost = (subject: string | null): boolean => {
  const said = (subject ?? '').toLowerCase()
  return (
    /\b(harvest|yield|crop|lose|losing|lost|cost|less)\b/.test(said) &&
    /\b(panel|panels|shade|array)\b/.test(said)
  )
}

/**
 * Everything the agent knows about why a crop is or isn't somewhere, read in order of how
 * specific the answer is.
 *
 * A planting refusal first, because it's about THIS bed and this attempt. Then the ranking's own
 * verdict, which has an opinion about all 264 crops and carries a `LimitingFactor` with an
 * explanation for every one it wouldn't recommend. Only if both are silent does it say so.
 *
 * The ranking is the more useful half. `planRefusals` is only written when the planner was ASKED to
 * plant something, so "why not tomatoes" against a garden that never tried any finds no refusal,
 * and replying "I didn't follow that" would be untrue, the worst thing this surface can say to
 * somebody who asked a perfectly clear question.
 *
 * What it still won't do is answer from anywhere else. If the engine has recorded no opinion,
 * the agent says so. A plausible sentence about tomatoes and shade is indistinguishable from the
 * real thing and traces to nothing, and this is the single place a language model would most want
 * to help and the single place it must not
 */
const explain = (context: ActContext, slots: Slots): AgentReply => {
  const state = context.state()
  const wanted = new Set(slots.crops)
  const subject = slots.subject ?? ''
  /*
    The subject is read before the refusals are.

    A question about light must not fall through to the plan refusals. A named crop goes
    straight to them, and the first refusal standing against tomato is a rotation rule, so "will
    my tomatoes get enough sun" comes back as Verticillium wilt. The bed measurements answer the
    light question directly. A rotation rule is a true thing about that tomato and no answer at
    all to the question put
  */
  /**
   * What the panels cost the harvest comes first. "How much do I lose to the shade" names the
   * shade and asks about the loss, and read as a light question it was answered with a crop
   * list. The seasons step computes the loss by running the same year again with every row
   * pulled off the plot
   */
  if (asksPanelCost(subject)) {
    const compared = state.noPanels
    const latest = state.simulation.reports[state.simulation.reports.length - 1]
    if (compared.status === 'ready' && latest !== undefined && latest.harvestIndex !== null) {
      return reply([
        {
          kind: 'panel-cost',
          withPanels: latest.harvestIndex,
          withoutPanels: compared.value.harvestIndex,
          yearLabel: yearLabelOf(state),
        },
      ])
    }
    /*
      Started here, the way `ask-energy` starts the annual run. Sending somebody to a button in
      the editor hid the conversation that told them where the button was. It needs a season to
      run again without the rows, and says so where none has run yet
    */
    const plot = state.plot
    if (plot !== null && plot.arrays.length === 0) return blocked('panels', ['propose-designs'])
    if (latest !== undefined && compared.status !== 'loading') void state.compareWithoutPanels()
    if (context.state().noPanels.status === 'loading') {
      return blocked('comparison-running', ['ask-energy'])
    }
    state.setSidebarStep('seasons')
    return reply([{ kind: 'panel-cost-run' }], { offer: ['ask-energy'] })
  }
  if (asksAboutLight(subject) && state.bedLight.length > 0) {
    const bedIds = asksAboutShade(subject) ? darkestBedIds(state) : null
    /*
      A crop named in the question is answered for itself, bed by bed, from the ranking's own
      verdicts: whether the light is what limits it there. The kindest verdict across every bed
      answered "will the tomatoes get enough sun" with a sentence about soil depth
    */
    const lights = [...wanted].flatMap((cropId) => {
      const answer = cropLight(state, cropId, bedIds) ?? cropLight(state, cropId, null)
      return answer === null ? [] : [answer]
    })
    if (lights.length > 0) return reply(lights, { offer: ['list-crops', 'ask-calendar'] })
    const ranked = rankedCropsForBeds(state, bedIds, 8)
    const plot = state.plot
    const bedLabels =
      bedIds === null
        ? (plot?.beds.map((bed) => bed.label) ?? [])
        : (plot?.beds.filter((bed) => bedIds.includes(bed.id)).map((bed) => bed.label) ?? [])
    const verdicts = wanted.size > 0 ? verdictsFor(state, [...wanted]) : []
    if (verdicts.length > 0 || ranked.length > 0) {
      return reply(
        [
          ...verdicts,
          ...(ranked.length === 0
            ? []
            : [
                {
                  kind: 'crops' as const,
                  cropIds: ranked,
                  source: 'ranked' as const,
                  bedLabels,
                  plantedHere: plantedIn(state, bedIds),
                  coverCropIds: coverCropIdsOf(state, ranked),
                },
              ]),
        ],
        { offer: ['list-crops', 'ask-calendar'] },
      )
    }
  }
  if (wanted.size === 0) {
    // "which one gives the most power" is about the layouts, whose figures the search holds
    const designs = state.onboarding.designs
    if (designs.status === 'ready' && asksAboutLayouts(subject)) {
      return reply([designsUtterance(designs.value)], { offer: ['apply-design', 'explain'] })
    }
    const answered = explainWithoutACrop(state, subject)
    if (answered !== null) return answered
  }
  const refusals = state.planRefusals.filter(
    (refusal) => wanted.size === 0 || wanted.has(refusal.cropId),
  )
  if (refusals.length > 0) return reply([{ kind: 'refusals', refusals }])
  if (state.sets.status === 'ready' && wanted.size > 0) {
    const verdicts = verdictsFor(state, [...wanted])
    if (verdicts.length > 0) return reply(verdicts, { offer: ['list-crops'] })
  }
  if (state.sets.status !== 'ready') return needsLight(state)
  return reply(
    [{ kind: 'no-reason', subject: slots.subject ?? '', canAsk: capabilitiesNow(state) }],
    { offer: ['list-crops', 'describe-garden'] },
  )
}

const setPlace = async (
  state: AppState,
  slots: Slots,
  signal: AbortSignal | null,
): Promise<AgentReply> => {
  const query = slots.place
  if (query === null) return blocked('location')
  try {
    const hits = await geocode(query, signal)
    const first = hits[0]
    if (first === undefined) return blocked('place-not-found', ['set-place'])
    state.setLocation(first.location, first.label)
    await state.resolveSite(first.location, first.label)
    return reply(
      [{ kind: 'place', label: first.label, attribution: first.attribution }, noted('location')],
      { did: [`location: ${first.label}`] },
    )
  } catch (error) {
    return reply([
      { kind: 'failed', message: error instanceof Error ? error.message : String(error) },
    ])
  }
}

/**
 * Wanting a crop, or not, as the SOFT pair.
 *
 * `PreferenceKind` offers both: `prefer`/`avoid` carry the grower's own strength and the ranking
 * may still overrule them, `require`/`exclude` are constraints it may not trade away. A router
 * that is sometimes wrong about which crop was named must not be able to write a constraint
 * nobody can see being enforced, and a soft signal is the recoverable direction to be wrong in.
 * It's also what the existing novice-facing control writes, so saying it out loud and checking
 * the box do the same thing
 */
const setPreferences = (state: AppState, crops: readonly CropId[], liked: boolean): AgentReply => {
  const known = new Set(cropNames(state))
  const usable = crops.filter((id) => known.has(id))
  if (usable.length === 0) return blocked('catalog', ['list-crops'])
  for (const id of usable) state.setPreference(id, liked ? 'prefer' : 'avoid')
  return reply(
    [
      {
        kind: 'preference',
        liked: liked ? usable : [],
        disliked: liked ? [] : usable,
      },
      /*
        Naming what they want, while being asked what they want to grow, answers the question.
        Without this the same question came round after every later answer, five times over, to
        somebody who had said "tomatoes, zucchini and strawberries" on the first
      */
      ...(liked && state.onboarding.step === 'growing' ? [noted('growing')] : []),
    ],
    { did: usable.map((id) => `${liked ? 'like' : 'avoid'}: ${id}`), offer: ['list-crops'] },
  )
}

const propose = async (context: ActContext): Promise<AgentReply> => {
  const state = context.state()
  if (state.site.status !== 'ready') return blocked('location', ['set-place'])
  await state.suggestDesigns()
  // re-read: immer hands back a NEW state object per mutation, so `state` above is now the
  // design as it stood before the search and `state.onboarding.designs` would still be loading
  const after = context.state().onboarding.designs
  if (after.status === 'error') return reply([{ kind: 'failed', message: after.message }])
  if (after.status !== 'ready') return blocked('designs')
  return reply([designsUtterance(after.value)], { offer: ['apply-design', 'explain'] })
}

/**
 * Which of the five a sentence was pointing at.
 *
 * A named archetype wins. Otherwise the recommendation does. Defaulting to the recommendation
 * here matters: "yes, do that" said after the agent has just described
 * what it suggests means the thing it suggested, and answering with a different design would be
 * the agent doing something nobody asked for while appearing to agree
 */
const chosenArchetype = (state: AppState, slots: Slots): CandidateArchetype | null => {
  const designs = state.onboarding.designs
  if (designs.status !== 'ready') return null
  const said = (slots.subject ?? '').toLowerCase()
  const named = designs.value.scenarios.find((entry) =>
    said.includes(entry.candidate.archetype.replace(/-/g, ' ')),
  )
  return named?.candidate.archetype ?? designs.value.recommendedArchetype
}

const applyChosen = async (context: ActContext, slots: Slots): Promise<AgentReply> => {
  const state = context.state()
  const archetype = chosenArchetype(state, slots)
  if (archetype === null) return blocked('designs', ['propose-designs'])
  const designs = state.onboarding.designs
  if (designs.status !== 'ready') return blocked('designs', ['propose-designs'])
  const scenario = designs.value.scenarios.find((entry) => entry.candidate.archetype === archetype)
  if (scenario === undefined) return blocked('designs', ['propose-designs'])
  await state.applyDesign(scenario)
  const generated = context.state().generated
  return reply(
    [
      { kind: 'applied', archetype },
      ...(generated === null
        ? []
        : refusalLines(generated.plantRefusals, wantedCrops(context.state()))),
    ],
    { did: [`applied: ${archetype}`], offer: ['describe-garden', 'plan-planting', 'undo'] },
  )
}

const planPlanting = async (context: ActContext): Promise<AgentReply> => {
  const plot = context.state().plot
  if (plot === null || plot.beds.length === 0) return blocked('beds', ['propose-designs'])
  /*
    The same press the plants step offers, through the same store action, so the agent can't plant
    a garden the button wouldn't. It waits for the light and the ranking itself, which is why
    nothing here checks for either first
  */
  await context.state().plantEveryBed()
  const after = context.state()
  if (after.generated === null) return needsLight(after)
  const planted = plantedCrops(after)
  /*
    And what became of the crops they actually asked for.

    Say "I want tomatoes and courgettes" and fill the beds: the garden that comes back can be
    lingonberry, with six lines about blueberries and coreopsis that nobody mentioned, and no
    word about the tomatoes. The preference leans the ranking without fixing it, which is right
    and is said out loud when it's recorded. What was missing is the other end of that sentence.
    Asked afterward, the ranking answers instantly: "the soil here is not deep enough for its
    roots". So the answer was there all along and only the asking was left to a grower who had
    no reason to think there was anything to ask about
  */
  const wanted = [...wantedCrops(after)]
  const missing = wanted.filter((cropId) => !planted.includes(cropId))
  /*
    Only the verdicts that explain an absence. A crop the ranking is HAPPY with and that still didn't
    go in reads, straight after a planting report, as though it had gone in: "summer squash is
    one the ranking is happy with here" is true, and beside "Planted: lingonberry" it is a sentence
    that has to be read twice
  */
  const explained = verdictsFor(after, missing).filter(
    (utterance) => utterance.kind === 'verdict' && utterance.limiting !== null,
  )
  const named = new Set(
    explained.flatMap((utterance) => (utterance.kind === 'verdict' ? [utterance.cropId] : [])),
  )
  // and the rest are said plainly. Nothing is recorded about why they're not
  // there, and a grower who asked for them is owed the fact even where there's no reason to give
  const unexplained = missing.filter((cropId) => !named.has(cropId))
  return reply(
    [
      { kind: 'planted', cropIds: planted },
      // before the refusals: what became of what THEY asked for is the answer, and the
      // planner's notes about crops nobody named are the footnote
      ...explained,
      ...(unexplained.length > 0 ? [{ kind: 'not-planted' as const, cropIds: unexplained }] : []),
      ...refusalLines(after.planRefusals, new Set(wanted)),
    ],
    { did: ['planted the beds'], offer: ['describe-garden', 'undo'] },
  )
}

/**
 * The agenda, built from the store exactly as `AgendaPanel` builds it.
 *
 * `buildAgenda` is the one thing that knows what to do and when, it already carries its own
 * caveats, and a second opinion assembled here would be a second set of dates for one garden
 */
const agendaOf = (state: AppState): Agenda | null => {
  const plot = state.plot
  if (plot === null || state.calendars.status !== 'ready' || state.catalog.status !== 'ready') {
    return null
  }
  const site = state.site.status === 'ready' ? state.site.value : null
  return buildAgenda({
    beds: plot.beds,
    calendars: state.calendars.value,
    catalog: state.catalog.value,
    frostRiskPercentile: state.frostPercentile,
    normalsSource: site?.normals.source ?? null,
    today: dayOfYearAt(state.todayUtcMillis, site),
  })
}

/**
 * The next few things to do, or the dates for one crop.
 *
 * One code path for two questions, because they're the same question with a filter on it:
 * "what do I do first" is the agenda, and "when should I plant the beans" is the agenda about
 * beans. Splitting them would mean two ways of reading one set of dates
 */
const agendaReply = (
  state: AppState,
  crops: readonly CropId[],
  limit: number,
  subject: string | null,
): AgentReply => {
  const agenda = agendaOf(state)
  if (agenda === null) return blocked('beds', ['propose-designs'])
  const wanted = new Set(crops)
  const theirs = agenda.groups
    .flatMap((group) => group.items)
    .filter((item) => wanted.size === 0 || wanted.has(item.cropId))
  /*
    "When do I harvest" is answered with the harvests and "when do I sow" with the sowings, where
    the sentence says which. The whole list stands where it says neither, or where the filter
    would leave nothing, because an empty answer to a dated question reads as no dates at all
  */
  const said = (subject ?? '').toLowerCase()
  const harvests = /\bharvest/.test(said)
  const sowings = !harvests && /\b(sow|plant|transplant|start)/.test(said)
  const isHarvest = (item: AgendaItem): boolean =>
    item.action === 'first-harvest' || item.action === 'harvest-ends'
  const narrowed = harvests
    ? theirs.filter(isHarvest)
    : sowings
      ? theirs.filter((item) => !isHarvest(item))
      : theirs
  const items = narrowed.length > 0 ? narrowed : theirs
  if (items.length === 0) {
    /*
      A crop with no dates isn't the same as an empty garden. `blocked` reads as "the app cannot
      do this yet". What is true here is that this particular crop isn't planted, or that the
      calendar refused to date it and said why in `agenda.blocked`
    */
    const why = agenda.blocked.filter((entry) => wanted.size === 0 || wanted.has(entry.cropId))
    if (why.length > 0) {
      return reply(
        [
          {
            kind: 'refusals',
            // an `AgendaBlock` carries its reasons as notes and a `PlanRefusal` carries one
            // string. Joining them is the only reshaping of an engine-authored sentence anywhere
            refusals: why.map((entry) => ({
              bedId: entry.bedId,
              cropId: entry.cropId,
              reason: entry.notes.join(' '),
            })),
          },
        ],
        { offer: ['list-crops'] },
      )
    }
    if (wanted.size > 0) {
      return reply([{ kind: 'not-planted', cropIds: [...wanted] }], {
        offer: ['list-crops', 'plan-planting'],
      })
    }
    return reply([{ kind: 'no-reason', subject: '', canAsk: capabilitiesNow(state) }], {
      offer: ['describe-garden', 'list-crops'],
    })
  }
  return reply(
    [
      {
        kind: 'agenda',
        items: items.slice(0, limit),
        notes: agenda.notes,
        about: wanted.size === 0 ? 'everything' : 'crop',
      },
    ],
    { offer: ['describe-garden', 'ask-agenda'] },
  )
}

/**
 * What goes well with a crop, and the works that say so
 */
interface Companions {
  readonly cropIds: readonly CropId[]
  readonly citations: readonly CitationId[]
}

/**
 * The crops the corpus records a positive interaction with, for one named crop.
 *
 * Scored rules only. The catalog also carries experimental and folklore rules and both are
 * shown elsewhere in the app under their own headings, which is the whole point of the
 * partition. An agent that answered "what goes well with tomatoes" out of the folklore shelf
 * would be laundering a claim the app is careful to label
 */
const companionsFor = (state: AppState, cropId: CropId): Companions => {
  const none = { cropIds: [], citations: [] }
  if (state.catalog.status !== 'ready' || state.companionRules.status !== 'ready') return none
  const catalog = state.catalog.value
  const subject = catalog.find((crop) => crop.id === cropId)
  if (subject === undefined) return none
  // valence is -1, 0 or 1. Only a rule the corpus records as a BENEFIT answers "goes well with"
  const rules = state.companionRules.value.scorable.filter((rule) => rule.valence === 1)
  const matched = catalog.flatMap((other) => {
    if (other.id === cropId) return []
    const joined = rules.filter((rule) => ruleJoinsPair(rule, subject, other))
    return joined.length === 0 ? [] : [{ id: other.id, rules: joined }]
  })
  return {
    cropIds: matched.map((entry) => entry.id),
    // deduplicated, because one work commonly backs several of these pairs and a reader wants the
    // set of works, without a separate marker per rule that happened to match
    citations: [
      ...new Set(matched.flatMap((entry) => entry.rules.flatMap((rule) => rule.citations))),
    ],
  }
}

/** The center of the plot on screen, or the origin where there's no plot yet */
const centerOf = (state: AppState): ReturnType<typeof vec2> => {
  const plot = state.plot
  if (plot === null) return vec2(0, 0)
  const extent = extentOf([plot.boundary.exterior])
  return vec2((extent.minXM + extent.maxXM) / 2, (extent.minYM + extent.maxYM) / 2)
}

/**
 * Carry out one understood sentence, as the one thing it meant.
 *
 * Returns a reply for every input including the ones it refuses, because a conversational surface
 * that sometimes says nothing is indistinguishable from one that has crashed
 */
const carryOut = async (understanding: Understanding, context: ActContext): Promise<AgentReply> => {
  const state = context.state()
  const { slots } = understanding
  switch (understanding.intent) {
    case 'help':
      return reply([{ kind: 'help' }], { offer: ['propose-designs', 'list-crops', 'set-place'] })
    case 'show-the-form':
      state.setSurface('edit')
      return reply([{ kind: 'handed-over' }])
    case 'describe-garden':
      return summarize(state)
    case 'explain':
      return explain(context, slots)
    case 'list-crops': {
      /*
        "What will still grow in the SHADE under the panels" is a different question from "what
        can I grow", and answering it from every bed at once is how a reply about a bright bed
        landed on somebody who had just planted the dim one. The per-bed light already sitting on
        `bedLight` is what "under the panels" means, measured
      */
      const shaded = asksAboutShade(slots.subject)
      const bedIds = shaded ? darkestBedIds(state) : null
      const ranked = rankedCropsForBeds(state, bedIds, 8)
      // a ranking on its way is waited for, as the panel does for every run the agent starts.
      // Answering with what is planted meanwhile answers a different question
      if (ranked.length === 0 && (state.ranking || state.sets.status === 'loading'))
        return needsLight(state)
      if (ranked.length > 0) {
        const plot = state.plot
        const bedLabels =
          bedIds === null
            ? (plot?.beds.map((bed) => bed.label) ?? [])
            : (plot?.beds.filter((bed) => bedIds.includes(bed.id)).map((bed) => bed.label) ?? [])
        // and somewhere to go from the list: planting it, or the dates for what is in the beds
        return reply(
          [
            {
              kind: 'crops',
              cropIds: ranked,
              source: 'ranked',
              bedLabels,
              plantedHere: plantedIn(state, bedIds),
              coverCropIds: coverCropIdsOf(state, ranked),
            },
          ],
          { offer: ['plan-planting', 'ask-calendar'] },
        )
      }
      const planted = plantedCrops(state)
      if (planted.length > 0) {
        return reply(
          [
            {
              kind: 'crops',
              cropIds: planted,
              source: 'planted',
              bedLabels: [],
              plantedHere: planted,
              coverCropIds: coverCropIdsOf(state, planted),
            },
          ],
          { offer: ['ask-calendar', 'propose-designs'] },
        )
      }
      return needsLight(state)
    }
    case 'set-place':
      return setPlace(state, slots, context.signal ?? null)
    case 'set-space': {
      // an area on its own names a square, the one rectangle it can: the sides can come later
      const area =
        slots.widthM === null && slots.areaM2 !== null && slots.areaM2 > 0 ? slots.areaM2 : null
      const widthM = slots.widthM ?? (area === null ? null : Math.sqrt(area))
      if (widthM === null) return blocked('plot')
      // the boundary is the one source of the plot's size, so "make it 8 by 5" is a resize of
      // the plot on screen, and the search reads its size off that
      const depthM = area === null ? (slots.depthM ?? plotSizeOf(state.plot).depthM) : widthM
      // around the center of the plot that is there, the way the ground step resizes, so what
      // is already drawn keeps its place in it
      state.setBoundary(polygonOf(rectangleRing(centerOf(state), widthM, depthM)))
      return reply(
        [
          {
            kind: 'resized',
            widthM,
            depthM,
            fromAreaM2: area,
            unit: state.lengthUnit,
            // the light follows an edit by itself unless auto-run is off (`useAutoLight`)
            recomputing: state.autoRun,
          },
          noted('space'),
        ],
        { did: ['plot size'] },
      )
    }
    case 'set-exposure': {
      if (slots.exposure === null) return blocked('plot')
      state.answerOnboarding({ exposure: slots.exposure })
      return reply([noted('surroundings')], { did: [`surroundings: ${slots.exposure}`] })
    }
    case 'set-ambition': {
      /*
        The crops it named are recorded as well as the category, and this is the one thing on this
        surface the form can't do at all.
      
        "I want tomatoes and courgettes" typed while the growing question is on screen is an answer
        to that question, and `slotFilled` rightly says so. Recording only "vegetables" would drop
        both names, and the beds could then fill with lingonberry and never mention the tomatoes.
        The wizard's growing step is a list of categories. Naming a crop is precisely what somebody
        types a sentence in order to do
      */
      const known = new Set(cropNames(state))
      const usable = slots.crops.filter((id) => known.has(id))
      for (const id of usable) state.setPreference(id, 'prefer')
      const preference: readonly Utterance[] =
        usable.length === 0 ? [] : [{ kind: 'preference', liked: usable, disliked: [] }]
      if (slots.ambition === null) {
        // no category, but names: the question isn't answered and the preference still is
        if (usable.length === 0) return blocked('catalog', ['list-crops'])
        return reply(preference, { did: usable.map((id) => `like: ${id}`) })
      }
      state.answerOnboarding({ ambition: slots.ambition })
      return reply([noted('growing'), ...preference], {
        did: [`growing: ${slots.ambition}`, ...usable.map((id) => `like: ${id}`)],
      })
    }
    case 'set-natives': {
      if (slots.yesNo === null) return blocked('catalog')
      state.setWildlife({ favorNative: slots.yesNo })
      return reply([noted('natives')], { did: [`natives: ${String(slots.yesNo)}`] })
    }
    case 'set-pollinators': {
      if (slots.yesNo === null) return blocked('catalog')
      state.setWildlife({ favorPollinators: slots.yesNo })
      return reply([noted('pollinators')], { did: [`pollinators: ${String(slots.yesNo)}`] })
    }
    case 'set-objective': {
      const preset = OBJECTIVE_PRESETS.find((entry) => entry.id === slots.objective)
      if (preset === undefined) return blocked('plot')
      state.answerOnboarding({ objective: preset.weights })
      return reply([noted('objective')], { did: [`objective: ${preset.id}`] })
    }
    case 'set-mounting': {
      if (slots.mounting === null) return blocked('plot')
      state.answerOnboarding({ mounting: slots.mounting })
      return reply([noted('mounting')], { did: [`mounting: ${slots.mounting}`] })
    }
    case 'set-height': {
      // "there is no height limit" is an answer, and it arrives as a refusal with no number in it
      const limit = slots.lengthM === null ? null : meters(slots.lengthM)
      state.answerOnboarding({ maxHeightM: slots.yesNo === false ? null : limit })
      return reply([noted('height')], { did: ['height limit'] })
    }
    case 'set-water': {
      if (slots.yesNo === null) return blocked('plot')
      state.answerOnboarding({ irrigationAvailable: slots.yesNo })
      return reply([noted('water')], { did: [`water: ${String(slots.yesNo)}`] })
    }
    case 'like-crop':
      return setPreferences(state, slots.crops, true)
    case 'dislike-crop':
      return setPreferences(state, slots.crops, false)
    case 'propose-designs':
      return propose(context)
    case 'apply-design':
      return applyChosen(context, slots)
    case 'plan-planting':
      return planPlanting(context)
    case 'undo':
      state.undoGeneration()
      return reply([{ kind: 'undone' }], { did: ['undone'], offer: ['describe-garden'] })
    case 'define':
      return reply([{ kind: 'define' }], { offer: ['propose-designs', 'list-crops'] })
    case 'greeting': {
      /*
        Answered with the question that was already on the table, because a greeting isn't a turn
        in the conversation and dropping the thread after one would leave the visitor looking at a
        cheerful sentence and no next step
      */
      // and only a question: the results and planting steps are things to ask for, and "Layouts
      // to compare" after "thanks" reads as a non sequitur
      const asking = QUESTION_STEPS.includes(state.onboarding.step)
      return reply([
        { kind: 'greeting', sort: slots.subject === 'thanks' ? 'thanks' : 'hello', asking },
        ...(asking ? [{ kind: 'ask' as const, step: state.onboarding.step }] : []),
      ])
    }
    case 'out-of-scope': {
      if (slots.scope === null) {
        return reply([
          { kind: 'no-reason', subject: slots.subject ?? '', canAsk: capabilitiesNow(state) },
        ])
      }
      return reply([{ kind: 'out-of-scope', topic: slots.scope }], {
        offer: ['ask-energy', 'list-crops', 'describe-garden'],
      })
    }
    case 'ask-energy': {
      if (state.energy.status === 'ready') {
        return reply(
          [{ kind: 'energy', report: state.energy.value, assumptions: arrayAssumptions(state) }],
          { offer: ['ask-compliance'] },
        )
      }
      /*
        A season already carries this year's own AC figure, computed the same way `runEnergy`
        computes it. The fuller report answers more fully, but the narrower one already sitting in
        `simulation.reports` is a real answer to give straight away
      */
      const lastSeason = [...state.simulation.reports].reverse().find((r) => r.energyKwh !== null)
      if (lastSeason !== undefined && lastSeason.energyKwh !== null) {
        return reply(
          [
            {
              kind: 'season-energy',
              energyKwh: lastSeason.energyKwh,
              yearLabel: lastSeason.year.label,
              assumptions: arrayAssumptions(state),
            },
          ],
          { offer: ['ask-compliance'] },
        )
      }
      const plot = state.plot
      if (plot === null) return blocked('designs', ['propose-designs'])
      if (plot.arrays.length === 0) return blocked('panels', ['propose-designs'])
      /*
        `runEnergy` runs the PV chain in place, without scheduling it on a worker, so the result is
        already sitting in the store the instant it returns. It's read back at once, and a run that
        failed is reported as a failure
      */
      state.runEnergy()
      const after = context.state()
      if (after.energy.status === 'ready') {
        return reply(
          [{ kind: 'energy', report: after.energy.value, assumptions: arrayAssumptions(after) }],
          { offer: ['ask-compliance'] },
        )
      }
      if (after.energy.status === 'error') {
        return reply([{ kind: 'failed', message: after.energy.message }])
      }
      return blocked('energy', ['ask-energy'])
    }
    case 'ask-calendar':
      return agendaReply(state, slots.crops, 6, slots.subject)
    case 'ask-agenda':
      return agendaReply(state, [], 6, null)
    case 'ask-compliance': {
      if (state.compliance.length === 0) return needsLight(state)
      return reply(
        [
          {
            kind: 'compliance',
            checks: state.compliance,
            // where the garden is, read the way the compliance panel reads it
            usState:
              state.site.status === 'ready' ? usStateOf(state.site.value.botanicalArea) : null,
          },
        ],
        { offer: ['ask-sources'] },
      )
    }
    case 'ask-water': {
      const view = waterBalanceView(state)
      const plot = state.plot
      if (view.balances.length === 0 || plot === null) return needsLight(state)
      // each balance with its bed's name, so a line can say whose it is
      const balances = view.balances.flatMap((balance) => {
        const label = plot.beds.find((bed) => bed.id === balance.bedId)?.label
        return label === undefined ? [] : [{ label, balance }]
      })
      return reply([{ kind: 'water', balances, hasPanels: plot.arrays.length > 0 }], {
        offer: ['describe-garden'],
      })
    }
    case 'ask-companions': {
      const cropId = slots.crops[0]
      if (cropId === undefined) return blocked('catalog', ['list-crops'])
      const { cropIds: withCropIds, citations } = companionsFor(state, cropId)
      if (withCropIds.length === 0) {
        return reply([{ kind: 'no-reason', subject: '', canAsk: capabilitiesNow(state) }], {
          offer: ['list-crops'],
        })
      }
      return reply([{ kind: 'companions', cropId, withCropIds, citations }], {
        offer: ['ask-sources'],
      })
    }
    case 'remove-planting': {
      const plot = state.plot
      const wanted = new Set(slots.crops)
      if (plot === null || wanted.size === 0) return blocked('catalog', ['describe-garden'])
      let removed = 0
      for (const bed of plot.beds) {
        for (const planting of bed.plantings) {
          if (!wanted.has(planting.cropId)) continue
          state.removePlanting(bed.id, planting.id)
          removed += 1
        }
      }
      if (removed === 0) {
        // not "I have nothing recorded": the crop simply isn't planted, and saying which is
        // the difference between a failure and an answer
        return reply([{ kind: 'not-planted', cropIds: [...wanted] }], {
          offer: ['describe-garden', 'plan-planting'],
        })
      }
      return reply([{ kind: 'removed', cropIds: [...wanted], count: removed }], {
        did: [`removed ${String(removed)} plantings`],
        offer: ['describe-garden', 'list-crops'],
      })
    }
    case 'add-bed': {
      const plot = state.plot
      if (plot === null) return blocked('plot')
      /*
        Placed by `makeBed`'s own geometry, with nothing computed here. Where a bed
        should go is a question about the light, which is the design search's job. What this does
        is give the grower one more bed to put something in, where the plot has room for it
      */
      const bed = makeBed(
        nextBedIndex(plot.beds),
        { soil: soilForSite(state.site.status === 'ready' ? state.site.value : null) },
        plot,
      )
      state.upsertBed(bed)
      return reply([{ kind: 'bed-added', label: bed.label }], {
        did: [`added ${bed.label}`],
        offer: ['plan-planting', 'describe-garden'],
      })
    }
    case 'adjust-panels': {
      const plot = state.plot
      const array = plot?.arrays[0]
      if (plot === null) return blocked('designs', ['propose-designs'])
      if (array === undefined) return blocked('panels', ['propose-designs'])
      if (slots.panels === null) return blocked('plot')
      /*
        One step per asking, and the step sizes are the ones the editor's own controls step by.
        An absolute figure is taken when one is given, because somebody who names a number means
        it: "make them three meters tall"
      */
      const asked = slots.lengthM
      const geometry = array.geometry
      const clearance = geometry.clearanceHeightM as number
      const pitch = geometry.pitchM as number
      const next =
        slots.panels === 'taller'
          ? { clearanceHeightM: meters(asked ?? clearance + PANEL_STEP_M) }
          : slots.panels === 'lower'
            ? { clearanceHeightM: meters(Math.max(0, asked ?? clearance - PANEL_STEP_M)) }
            : slots.panels === 'wider-spacing'
              ? { pitchM: meters(asked ?? pitch + PANEL_STEP_M) }
              : slots.panels === 'tighter-spacing'
                ? {
                    // never below the collector width, which is the row overlapping itself
                    pitchM: meters(
                      Math.max(geometry.collectorWidthM as number, asked ?? pitch - PANEL_STEP_M),
                    ),
                  }
                : {}
      const tracker =
        array.tracker.mode !== 'fixed'
          ? array.tracker
          : slots.panels === 'steeper'
            ? {
                ...array.tracker,
                tiltDeg: degrees(Math.min(60, (array.tracker.tiltDeg as number) + TILT_STEP_DEG)),
              }
            : slots.panels === 'flatter'
              ? {
                  ...array.tracker,
                  tiltDeg: degrees(Math.max(0, (array.tracker.tiltDeg as number) - TILT_STEP_DEG)),
                }
              : array.tracker
      state.upsertArray({ ...array, geometry: { ...geometry, ...next }, tracker })
      const after = arrayAssumptions(context.state())
      if (after === null) return blocked('designs')
      return reply(
        [
          {
            kind: 'panels-adjusted',
            change: slots.panels,
            ...after,
            // the light follows a move by itself unless auto-run is off (`useAutoLight`)
            recomputing: context.state().autoRun,
          },
        ],
        { did: [`panels: ${slots.panels}`], offer: ['ask-energy', 'ask-compliance'] },
      )
    }
    case 'start-over':
      state.clearDesign()
      return reply([{ kind: 'started-over' }], { did: ['cleared'], offer: ['set-place'] })
    case 'ask-sources':
      // opened directly: it's the reference shelf and it's already on a step
      state.setSidebarStep('sources')
      state.setSurface('edit')
      return reply([{ kind: 'sources' }])
  }
}

/** The sentences that answer questions, which are the ones allowed to answer more than one */
const ANSWERING: readonly IntentId[] = [
  'set-place',
  'set-space',
  'set-exposure',
  'set-ambition',
  'set-objective',
  'set-mounting',
  'set-height',
  'set-water',
  'set-natives',
  'set-pollinators',
  'like-crop',
  'dislike-crop',
]

/** The questions a sentence can answer on the side, by the slot that answers each */
const SIDE: readonly (readonly [IntentId, (slots: Slots) => boolean])[] = [
  ['set-place', (slots) => slots.place !== null],
  ['set-space', (slots) => slots.widthM !== null || slots.areaM2 !== null],
  ['set-exposure', (slots) => slots.exposure !== null],
  ['set-ambition', (slots) => slots.ambition !== null],
  ['set-objective', (slots) => slots.objective !== null],
  ['set-mounting', (slots) => slots.mounting !== null],
  ['set-height', (slots) => slots.lengthM !== null],
]

/** Whether the size said is the size the plot already has, to the centimeter */
const sameSize = (state: AppState, slots: Slots): boolean => {
  if (slots.widthM === null || state.plot === null) return false
  const size = plotSizeOf(state.plot)
  const depth = slots.depthM ?? (size.depthM as number)
  return (
    Math.abs(slots.widthM - (size.widthM as number)) < 0.05 &&
    Math.abs(depth - (size.depthM as number)) < 0.05
  )
}

/**
 * What else the sentence answered.
 *
 * "I have a 20 by 30 foot backyard in Pitman, pretty shady from the neighbor's oak" is read as
 * the place, with the size and the surroundings filled in beside it, and acting on the place
 * alone then asks how big it is. Each side answer goes through the same action a sentence of its
 * own would, after the main one.
 *
 * Only for a sentence that was answering a question, and never for a place or a size the garden
 * already has: a reader that copies the plot size out of the garden summary into a question
 * about electricity must not resize the plot, and the same place again must not be looked up
 * again. The crops are left to the main reading, which already recorded them
 */
const sideAnswers = (understanding: Understanding, state: AppState): readonly Understanding[] => {
  if (!ANSWERING.includes(understanding.intent)) return []
  const { slots } = understanding
  return SIDE.flatMap(([intent, filled]) => {
    if (intent === understanding.intent || !filled(slots)) return []
    if (
      intent === 'set-place' &&
      slots.place !== null &&
      state.locationLabel.toLowerCase().includes(slots.place.trim().toLowerCase())
    )
      return []
    if (intent === 'set-space' && sameSize(state, slots)) return []
    return [{ ...understanding, intent, slots: { ...slots, crops: [] } }]
  })
}

/**
 * Carry out one understood sentence, and whatever else it answered.
 *
 * The main reading first, then each side answer through the same actions, as one reply with each
 * question acknowledged once and the main reading's chips
 */
export const act = async (
  understanding: Understanding,
  context: ActContext,
): Promise<AgentReply> => {
  const main = await carryOut(understanding, context)
  const sides = sideAnswers(understanding, context.state())
  if (sides.length === 0) return main
  const replies = [main]
  for (const side of sides) replies.push(await carryOut(side, context))
  return mergeReplies(replies, main.offer)
}
