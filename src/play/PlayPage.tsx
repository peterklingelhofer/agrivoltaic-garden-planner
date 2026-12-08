import { lazy, Suspense, useCallback, useEffect, useState, type ReactElement } from 'react'
import { type FinderPlace, readFinderState } from '../crops/url'
import type { GeocodeHit } from '../data/geocode'
import { SITE_PARTS } from '../data/site'
import type { GameCard, GameKey, GameView } from '../sim/rust-game'
import { DEFAULT_LOCATION, DEFAULT_LOCATION_LABEL } from '../state/defaults'
import { useAppStore } from '../state/store'
import type { BedId } from '../types/ids'
import { degreesLatitude, degreesLongitude } from '../types/units'
import { Action } from '../ui/controls'
import { ErrorBoundary } from '../ui/ErrorBoundary'
import { Panel } from '../ui/Panel'
import { PlaceSearch } from '../ui/PlaceSearch'
import { browserCapabilities, preflight } from '../ui/preflight'
import { SceneCompass } from '../ui/SceneCompass'
import { SceneTooltip } from '../ui/SceneTooltip'
import { capitalizeSentence, OSM_ATTRIBUTION, SITE_IDLE, siteNoticeText } from '../ui/site-notice'
import { keyOf } from './keys'
import { addressOf, moveOldSave, savedPlaces } from './save'
import { DIGITS, usePlay } from './session'
import { bedTip } from './tips'
import { inUnit, readUnit, type TemperatureUnit, writeUnit } from './units'
import { useResolvedSite } from './useResolvedSite'
import { keepFigures } from './wrap'

/** The planner's 3D canvas, behind the same lazy boundary the planner loads it through */
const SceneCanvas = lazy(() => import('../scene/SceneCanvas'))

/** The field guide's twelve watercolors, by their path under `game/assets` */
const WATERCOLORS = import.meta.glob<string>('../../game/assets/pomological/*.png', {
  query: '?url',
  import: 'default',
  eager: true,
})

const pictureOf = (path: string): string | null =>
  Object.entries(WATERCOLORS).find(([file]) => file.endsWith(`/${path}`))?.[1] ?? null

/** The example garden's site, where a first visit plays */
const AMHERST: FinderPlace = { location: DEFAULT_LOCATION, label: DEFAULT_LOCATION_LABEL }

const placeAt = (latitude: number, longitude: number, label: string): FinderPlace => ({
  location: { latitudeDeg: degreesLatitude(latitude), longitudeDeg: degreesLongitude(longitude) },
  label,
})

/**
 * The places the start offers beside the search: the example garden's, then the four trials the
 * planner is checked against in `docs/VALIDATION.md`, Bridgeton's being the Rutgers RAREC trial
 */
const QUICK_PICKS: readonly FinderPlace[] = [
  AMHERST,
  placeAt(39.43, -75.23, 'Bridgeton, New Jersey'),
  placeAt(32.2226, -110.9747, 'Tucson, Arizona'),
  placeAt(43.6108, 3.8767, 'Montpellier, France'),
  placeAt(47.8546, 9.2139, 'Heggelbach, Germany'),
]

/**
 * The place in the address, then the last garden played, then the example garden's. The one
 * garden a page that kept one saved goes into the index first
 */
const startingPlace = (): FinderPlace => {
  moveOldSave()
  return readFinderState(window.location.search).place ?? savedPlaces()[0]?.place ?? AMHERST
}

/**
 * A garden at its first plan, not yet accepted: a fresh start, and what N twice leaves. The place
 * is chosen here and nowhere later, since a garden is played where it was started
 */
const atTheStart = (view: GameView): boolean =>
  view.season === 1 && view.between_seasons && !view.accepted

/** A key typed into a field is the field's */
const typedInto = (target: EventTarget | null): boolean =>
  target instanceof HTMLElement &&
  (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName))

/** Space and Enter on a focused button or link press it, as they do anywhere */
const pressable = (target: EventTarget | null): boolean =>
  target instanceof HTMLElement && target.closest('button, a[href], summary') !== null

/** A line of the rules' as the page prints it: its temperatures in the player's unit, its figures kept with their words */
type Say = (line: string) => string

/**
 * The planner's scene, or the one sentence that says why there's none, asked before the 3D chunk
 * is fetched, as the planner's own page asks it
 */
const Scene = (): ReactElement => {
  const [flight] = useState(() => preflight(browserCapabilities()))
  if (!flight.scene) {
    return (
      <div className="preflight-block">
        <p className="notice notice-error" data-testid="status-preflight" data-scene="none">
          {flight.note}
        </p>
      </div>
    )
  }
  return (
    <ErrorBoundary label="3D canvas" testId="panel-canvas-failed">
      {/* null, as on the planner's page: `.canvas-host` paints the sky the scene arrives over */}
      <Suspense fallback={null}>
        <SceneCanvas />
      </Suspense>
    </ErrorBoundary>
  )
}

/** A field guide card in the plot's place: its figures, its sentence and whose words they are */
const Card = ({ card, say }: { readonly card: GameCard; readonly say: Say }): ReactElement => {
  const { watercolor } = card
  const picture = watercolor === null ? null : pictureOf(watercolor.path)
  return (
    <article className="play-card" aria-labelledby="play-card-name" data-testid="panel-play-card">
      <div className="play-card-text">
        <h2 id="play-card-name">{card.name}</h2>
        <p className="play-card-latin">{card.latin_name}</p>
        <dl className="play-card-figures">
          {card.figures.map((figure) => (
            <div key={figure.label}>
              <dt>{figure.label}</dt>
              <dd>{say(figure.reading)}</dd>
            </div>
          ))}
        </dl>
        {/* the sentence is a source's own words, so its figures stay as the source wrote them */}
        <p className="play-card-sentence">{card.sentence}</p>
        <p className="play-card-source">{card.source_line}</p>
      </div>
      {watercolor === null || picture === null ? null : (
        <figure className="play-card-picture">
          <img
            src={picture}
            width={watercolor.width}
            height={watercolor.height}
            alt={`${card.name}, painted in watercolor`}
          />
          <figcaption>{watercolor.credit}</figcaption>
        </figure>
      )}
    </article>
  )
}

/** The field guide keeps the bed rows up on either page, as the shell keeps them */
const onPlanPage = ({ screen }: GameView): boolean =>
  screen.page === 'plan' && screen.guide === null

/**
 * The morning's line, centered over the garden, and on the plan page the last season's close
 * under it
 */
const Band = ({ view, say }: { readonly view: GameView; readonly say: Say }): ReactElement => {
  const season = onPlanPage(view) ? view.lines.season : null
  return (
    <div role="status" className="play-status">
      <p className="play-top" data-testid="readout-play-top">
        {say(view.lines.top)}
      </p>
      {season === null ? null : (
        <>
          <p data-testid="readout-play-season">{say(season[0])}</p>
          <p>{say(season[1])}</p>
          <p>{say(season[2])}</p>
        </>
      )}
    </div>
  )
}

/** The plan on offer and its prompt, under the morning's line on the plan page */
const Plan = ({ view, say }: { readonly view: GameView; readonly say: Say }): ReactElement => (
  <>
    <ol className="play-lines" aria-label="The plan" data-testid="list-play-plan">
      {view.lines.plan.map((line, index) => (
        <li key={view.beds[index]?.id ?? line}>{say(line)}</li>
      ))}
    </ol>
    <p data-testid="readout-play-prompt">{say(view.lines.prompt)}</p>
  </>
)

/** A row per bed, the chosen one marked, over the keys on a morning in the season */
const Rows = ({ view }: { readonly view: GameView }): ReactElement => (
  <ol className="play-lines play-rows" aria-label="The beds" data-testid="list-play-beds">
    {view.lines.beds.map((row, index) => (
      <li
        key={view.beds[index]?.id ?? row}
        aria-current={index === view.screen.bed ? 'true' : undefined}
      >
        {row}
      </li>
    ))}
  </ol>
)

/**
 * The words the key line can name a key with: a capital letter on its own, the three keys named
 * in full and the two arrows. `keyOf` says which of them are keys
 */
const KEY_WORDS = /\b([A-Z]|Space|Enter|Escape|left(?= and right arrows)|right(?= arrows))\b/

/** What `KeyboardEvent.key` calls the keys the key line names in words of its own */
const EVENT_KEYS: Readonly<Record<string, string>> = {
  Space: ' ',
  left: 'ArrowLeft',
  right: 'ArrowRight',
}

/** The key a word of the key line names, by the keyboard's own map, or null for none */
const keyNamed = (word: string): GameKey | null =>
  keyOf({ key: EVENT_KEYS[word] ?? word, code: '', altKey: false, ctrlKey: false, metaKey: false })

/**
 * How many digits a tap can send: the beds' on the day page, always, and on the plan page while
 * the key line names a number, with more where a page of the field guide lists more cards
 */
const digitCount = ({ screen, lines, beds, cards }: GameView): number => {
  if (screen.page === 'plan' && !/\d|number/.test(lines.keys)) return 0
  const listed = screen.guide === null ? 0 : cards.length - screen.guide.first
  return Math.min(DIGITS.length, Math.max(beds.length, listed))
}

/**
 * A key on the screen, which a tap or a click presses as the keyboard does. A press of the
 * pointer leaves the focus where it was, so the keyboard's Space and Enter still reach the game
 */
const KeyButton = ({
  name,
  children,
}: {
  readonly name: GameKey
  readonly children: string
}): ReactElement => (
  <button
    type="button"
    className="play-key"
    onMouseDown={(event) => event.preventDefault()}
    onClick={() => usePlay.getState().key(name)}
  >
    {children}
  </button>
)

/**
 * The keys that work on the screen as it stands, kept on screen through play: the key line with
 * each key it names a button, and the digits in a row of their own where they work, so a phone
 * plays the game as a keyboard does
 */
const Keys = ({ view, say }: { readonly view: GameView; readonly say: Say }): ReactElement => {
  const digits = DIGITS.slice(0, digitCount(view))
  return (
    <div className="play-keys">
      {digits.length === 0 ? null : (
        <p className="play-digits" data-testid="list-play-digits">
          {digits.map((digit) => (
            <KeyButton key={digit} name={digit}>
              {digit}
            </KeyButton>
          ))}
        </p>
      )}
      <p data-testid="readout-play-legend">
        {say(view.lines.keys)
          .split(KEY_WORDS)
          .map((part, index) => {
            const key = index % 2 === 1 ? keyNamed(part) : null
            return key === null ? (
              part
            ) : (
              <KeyButton key={part} name={key}>
                {part}
              </KeyButton>
            )
          })}
      </p>
    </div>
  )
}

const UNITS: readonly TemperatureUnit[] = ['C', 'F']

/**
 * The unit the page's temperatures read in: two halves of one switch, drawn as the planner's
 * meters and feet are. Those are native radios, and here they'd take the arrows and Space for
 * themselves while they held the focus, which the game reads as its own keys, so these are
 * buttons: a click leaves the focus where it was, as a press of a key on the screen does, and the
 * keyboard's next key still reaches the game. The keyboard reaches the switch by Tab
 */
const Units = ({
  unit,
  onChange,
}: {
  readonly unit: TemperatureUnit
  onChange(unit: TemperatureUnit): void
}): ReactElement => (
  <fieldset className="play-units" data-testid="control-play-units" data-unit={unit}>
    <legend className="visually-hidden">Temperatures in</legend>
    {UNITS.map((option) => (
      <button
        key={option}
        type="button"
        className="play-switch"
        aria-pressed={unit === option}
        data-testid={`control-play-units-${option}`}
        onMouseDown={(event) => event.preventDefault()}
        onClick={() => onChange(option)}
      >
        {`°${option}`}
      </button>
    ))}
  </fieldset>
)

/**
 * Whether the camera follows the chosen bed: a bed's digit flies it to the bed, and a morning,
 * or the bed's own digit again, flies it back out to the whole plot. A button, as the unit
 * switch's halves are, for the same reason
 */
const Follow = ({
  follow,
  onChange,
}: {
  readonly follow: boolean
  onChange(follow: boolean): void
}): ReactElement => (
  <button
    type="button"
    className="play-switch"
    aria-pressed={follow}
    data-testid="control-play-follow"
    onMouseDown={(event) => event.preventDefault()}
    onClick={() => onChange(!follow)}
  >
    Camera follows the bed
  </button>
)

/**
 * The garden game: six beds and a row of panels on one real place, a day at a time, drawn by the
 * planner's own scene. The rules are the game's, and this page sends them each key and prints the
 * lines they answer with, the morning's over the garden and the keys at its foot. Its place is in
 * its address, so a copied link opens on the same place
 */
export const PlayPage = (): ReactElement => {
  const [initial] = useState(startingPlace)
  const {
    state: lookup,
    parts,
    lookup: lookUp,
    retry,
  } = useResolvedSite({
    ...initial,
    countryCode: null,
  })
  const resolved = lookup.status === 'ready' ? lookup.value : null
  const game = usePlay((s) => s.game)
  const place = usePlay((s) => s.place)
  const unsaved = usePlay((s) => s.unsaved)
  const drawn = usePlay((s) => s.drawn)
  const start = usePlay((s) => s.start)
  const follow = usePlay((s) => s.follow)
  const setFollow = usePlay((s) => s.setFollow)
  const hovered = useAppStore((s) => s.hovered)
  const [unit, setUnit] = useState<TemperatureUnit>(readUnit)

  // a garden on each place the lookup lands on
  useEffect(() => {
    if (resolved !== null) void start(resolved)
  }, [resolved, start])

  // the address names the garden's place, so the address bar always holds a link to it
  useEffect(() => {
    if (resolved === null) return
    const { location, label } = resolved.site
    const search = addressOf({ location, label })
    window.history.replaceState(
      window.history.state,
      '',
      `${window.location.pathname}${search}${window.location.hash}`,
    )
  }, [resolved])

  // the keys, wherever the focus is but a field, and once each however long a key is held
  useEffect(() => {
    const onKey = (event: KeyboardEvent): void => {
      if (event.repeat || event.defaultPrevented || typedInto(event.target)) return
      const key = keyOf(event)
      if (key === null) return
      if ((key === 'Space' || key === 'Enter') && pressable(event.target)) return
      event.preventDefault()
      usePlay.getState().key(key)
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  const pick = useCallback(
    (hit: GeocodeHit): void =>
      lookUp({ location: hit.location, label: hit.label, countryCode: hit.countryCode || null }),
    [lookUp],
  )

  const chooseUnit = useCallback((next: TemperatureUnit): void => {
    setUnit(next)
    writeUnit(next)
  }, [])
  const say = useCallback<Say>((line) => keepFigures(inUnit(line, unit)), [unit])

  const view = game.status === 'ready' ? game.value : null
  const card = view?.lines.card ?? null
  // the planner's tooltip over a bed, in the rules' words for the bed's crop and its state
  const describeBed = useCallback(
    (bedId: BedId) => (view === null ? null : bedTip(view, bedId)),
    [view],
  )

  const pending = SITE_PARTS.filter((part) => !parts.includes(part))
  const notice = siteNoticeText(lookup, SITE_IDLE, pending)
  const said = notice === null ? '' : capitalizeSentence(notice)
  const waiting =
    lookup.status === 'error'
      ? "The place couldn't be looked up, so there's no garden yet"
      : lookup.status !== 'ready'
        ? said
        : game.status === 'error'
          ? game.message
          : "Setting out the beds on this place's years of weather"
  // the place can change before the first plan is accepted, and where no garden could be set out
  const choosing =
    game.status === 'ready'
      ? atTheStart(game.value)
      : lookup.status === 'error' || game.status === 'error'
  // the start lists the gardens kept for the other places, read again each time it shows
  const others = choosing ? savedPlaces().filter((saved) => saved.siteId !== place?.site.id) : []

  return (
    <div className="play-page">
      <header className="play-bar">
        <h1>Garden game</h1>
        <a href="/">Agrivoltaic garden planner</a>
        <a href="/crops/">Crop finder</a>
        <div className="play-bar-end">
          {/* the garden's day, where the eye can find it without reading the morning's line */}
          {view === null ? null : (
            <p className="play-date" data-testid="readout-play-date">
              {`Season ${String(view.season)}, ${view.date}`}
            </p>
          )}
          {choosing || place === null || game.status !== 'ready' ? null : (
            <p className="play-where">
              <span data-testid="readout-play-place">{`The garden is in ${place.site.label}`}</span>
              {/* the place's name is the geocoder's */}
              <span className="attribution" data-testid="readout-play-attribution">
                {OSM_ATTRIBUTION}
              </span>
            </p>
          )}
          <Follow follow={follow} onChange={setFollow} />
          <Units unit={unit} onChange={chooseUnit} />
        </div>
      </header>
      <main className="play-stage" data-testid="play-root">
        <section className="play-day" aria-label="The garden" data-testid="panel-play-hud">
          {game.status === 'ready' ? (
            <Band view={game.value} say={say} />
          ) : (
            <p role="status" data-testid="status-play-game">
              {waiting}
            </p>
          )}
          {game.status === 'ready' && onPlanPage(game.value) ? (
            <Plan view={game.value} say={say} />
          ) : null}
          {unsaved === null ? null : (
            <p className="readout-note" data-testid="status-play-save">
              {`This garden isn't saved in this browser: ${unsaved}`}
            </p>
          )}
          {choosing ? (
            <Panel id="play-place" title="Where the garden is">
              <PlaceSearch
                near={resolved?.site.location ?? null}
                resolvedLabel={resolved?.site.label ?? null}
                onPick={pick}
              />
              {/* mounted whenever the search is, so the first sentence of a lookup is a change
                inside a live region the screen reader already holds. The box below is for the eye */}
              <p className="visually-hidden" role="status" data-testid="status-play-site-live">
                {said}
              </p>
              {notice === null ? null : (
                <div
                  className={`notice notice-${lookup.status} site-notice`}
                  data-testid="status-play-site"
                  data-state={lookup.status}
                >
                  <p aria-hidden="true">{said}</p>
                  {lookup.status === 'error' ? (
                    <Action testId="action-play-retry" tone="primary" onClick={retry}>
                      Try again
                    </Action>
                  ) : null}
                </div>
              )}
              <p>
                The planner's example garden is in Amherst. The field trials the planner is checked
                against were run at or near the other four.
              </p>
              <ul
                className="play-lines play-places"
                aria-label="Places to start in"
                data-testid="list-play-picks"
              >
                {QUICK_PICKS.map((pick) => (
                  <li key={pick.label}>
                    <a href={addressOf(pick)}>{pick.label}</a>
                  </li>
                ))}
              </ul>
              <p className="readout-note">This browser keeps a garden for each place you play.</p>
              {others.length === 0 ? null : (
                <ul
                  className="play-lines play-places"
                  aria-label="Gardens kept in this browser"
                  data-testid="list-play-saved"
                >
                  {others.map(({ siteId, place: saved, season }) => (
                    <li key={siteId}>
                      <a href={addressOf(saved)}>
                        {season === null ? saved.label : `${saved.label}, season ${String(season)}`}
                      </a>
                    </li>
                  ))}
                </ul>
              )}
              <p className="attribution">{OSM_ATTRIBUTION}</p>
            </Panel>
          ) : null}
        </section>
        {/* `data-hovering` says through the cursor that a bed is a thing to point at, as the
            planner's canvas does */}
        <div
          className="canvas-host play-scene"
          data-testid="canvas-root"
          data-mode="select"
          data-hovering={hovered === null ? undefined : 'true'}
        >
          {drawn ? (
            <>
              <Scene />
              <SceneTooltip describeBed={describeBed} />
              <SceneCompass />
            </>
          ) : null}
        </div>
        {/* a card takes the room between the two boxes, and nothing else in it stops a click reaching the garden */}
        <div className="play-middle">{card === null ? null : <Card card={card} say={say} />}</div>
        {game.status === 'ready' ? (
          <div className="play-foot">
            {onPlanPage(game.value) ? null : <Rows view={game.value} />}
            <Keys view={game.value} say={say} />
          </div>
        ) : null}
      </main>
    </div>
  )
}
