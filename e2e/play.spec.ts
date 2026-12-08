import { AxeBuilder } from '@axe-core/playwright'
import { expect, test } from '@playwright/test'
import { gameEnabled } from '../src/play/flag.ts'
import {
  LABEL,
  SITE_TIMEOUT_MS,
  stubUpstreams,
  waitForCanvas,
  watchConsole,
} from './fixtures/app.ts'

// the suite builds without the game, so this drives a page that isn't in the build and skips.
// `VITE_GAME=on bun run test:e2e -- e2e/play.spec.ts` builds the page in and runs it, because the
// webServer's build inherits the variable
// biome-ignore lint/suspicious/noSkippedTests: gated on the build flag, see above
test.skip(
  !gameEnabled({ VITE_GAME: process.env.VITE_GAME }),
  'built without the game: VITE_GAME=on',
)

/** The planner's own saved design, which nothing on the game's page may write over */
const PLANNER_KEY = 'agrivoltaic-garden-designer/design'
const PLANNER_GARDEN = 'the garden this visitor keeps in the planner'

/**
 * A line's text with each space as a plain one: the page keeps a figure with its words by joining
 * them with no-break spaces, where the shell's own wrapping would keep them together
 */
const plain = (line: string | null): string => (line ?? '').replace(/\s/g, ' ')

/** "Apr 26", the date a morning's line opens with */
const dateOf = (line: string | null): string | null =>
  /^([A-Z][a-z]{2} \d{1,2})/.exec(plain(line))?.[1] ?? null

/** The beds a morning's line says are ripe: "Beds 2 and 5 are ready to harvest." is 2 and 5 */
const ripeIn = (line: string): number[] => {
  const named = /Beds? ([\d, and]+?) (?:is|are) ready to harvest\./.exec(plain(line))?.[1] ?? ''
  return [...named.matchAll(/\d+/g)].map(([digits]) => Number(digits))
}

/** The beds a morning's line says want water: "Beds 1 and 3 want water." is 1 and 3 */
const thirstyIn = (line: string): number[] => {
  const named = /Beds? ([\d, and]+?) wants? water\./.exec(plain(line))?.[1] ?? ''
  return [...named.matchAll(/\d+/g)].map(([digits]) => Number(digits))
}

/**
 * The game end to end on the stubbed upstreams: the place looked up, the rules' garden drawn by
 * the planner's scene, the first morning read out, the place chosen only at the start, the keys
 * answered, a harvest's card opened in the field guide, and the garden saved and brought back on a
 * reload, with the planner's own saved garden left as it was
 */
test('draws the garden, reads its mornings, answers the keys and comes back on a reload', async ({
  page,
}) => {
  test.setTimeout(2 * SITE_TIMEOUT_MS + 120_000)
  await page.addInitScript(
    ([key, value]) => {
      if (localStorage.getItem(key) === null) localStorage.setItem(key, value)
    },
    [PLANNER_KEY, PLANNER_GARDEN] as const,
  )
  await stubUpstreams(page)
  const errors = watchConsole(page)
  await page.goto('/play/')

  // the lookup assembles ten stubbed years of weather before the rules set out a garden on them
  const top = page.getByTestId('readout-play-top')
  await expect(top).toBeVisible({ timeout: SITE_TIMEOUT_MS })
  await waitForCanvas(page)
  // the first morning's line names its date and its weather
  await expect(top).toHaveText(/^[A-Z][a-z]{2}\s\d{1,2}:\shigh\s-?\d+\s°C,\slow\s-?\d+\s°C,\s/)
  // the bar names the season and the day, and the garden's corner holds the planner's compass
  const date = page.getByTestId('readout-play-date')
  await expect(date).toHaveText(/^Season 1, [A-Z][a-z]{2} \d{1,2}$/)
  await expect(page.getByTestId('readout-compass')).toHaveAttribute('data-heading', /^\d+$/)
  // and reads in Fahrenheit for a player who picks it, in Celsius again when they pick that
  await page.getByTestId('control-play-units-F').click()
  await expect(top).toHaveText(/:\shigh\s-?\d+\s°F,\slow\s-?\d+\s°F,\s/)
  await page.getByTestId('control-play-units-C').click()
  await expect(top).toHaveText(/:\shigh\s-?\d+\s°C,\slow\s-?\d+\s°C,\s/)
  // the camera follows the chosen bed until the switch beside the units is pressed off
  const follow = page.getByTestId('control-play-follow')
  await expect(follow).toHaveAttribute('aria-pressed', 'true')
  await follow.click()
  await expect(follow).toHaveAttribute('aria-pressed', 'false')
  await follow.click()
  await expect(follow).toHaveAttribute('aria-pressed', 'true')
  const prompt = page.getByTestId('readout-play-prompt')
  await expect(prompt).toHaveText(/^Enter accepts the plan\./)
  // a line for each bed, in their order, which the rules may follow with a line of their own:
  // the crops the plan sows, then in one clause any perennial it sows only where it's chosen first
  const plan = page.getByTestId('list-play-plan').locator('li')
  for (const bed of [1, 2, 3, 4, 5, 6]) {
    await expect(plan.nth(bed - 1)).toHaveText(
      new RegExp(
        `^Bed\\s${String(bed)}:\\ssow\\s[^;]+(?:;\\sor\\s.+\\sif\\syou\\schoose\\s(?:it|one)\\sfirst)?$`,
      ),
    )
  }
  // the place is chosen at the start, with the sentence on the gardens a browser keeps
  const search = page.getByTestId('control-site-search')
  const placed = page.getByTestId('readout-play-place')
  await expect(search).toBeVisible()
  await expect(page.getByTestId('panel-play-place')).toContainText(
    'This browser keeps a garden for each place you play.',
  )
  // and the keys line under everything names the plan page's keys
  const keys = page.getByTestId('readout-play-legend')
  await expect(keys).toContainText('Enter accepts the plan')

  // Enter accepts the plan, and the place is the garden's from then on, stated in a line with
  // the credit for the geocoder's name for it
  await page.keyboard.press('Enter')
  await expect(prompt).toHaveText(/^Enter again starts the season\./)
  await expect(search).toHaveCount(0)
  await expect(placed).toHaveText(`The garden is in ${LABEL}`)
  await expect(page.getByTestId('readout-play-attribution')).toContainText('OpenStreetMap')
  // N twice starts a new garden at the start, where the place can change again
  await page.keyboard.press('n')
  await expect(top).toHaveText('N again starts a new garden over this one')
  await page.keyboard.press('n')
  await expect(search).toBeVisible()
  await expect(prompt).toHaveText(/^Enter accepts the plan\./)
  await page.keyboard.press('Enter')
  await expect(search).toHaveCount(0)
  // and Enter again leaves the plan page for the season's first morning
  await page.keyboard.press('Enter')
  const beds = page.getByTestId('list-play-beds')
  await expect(beds.locator('li')).toHaveCount(6)
  await expect(keys).toContainText('Space ends the day')
  // no bed is chosen until a digit chooses one
  await expect(beds.locator('li[aria-current="true"]')).toHaveCount(0)
  await page.keyboard.press('1')
  await expect(beds.locator('li[aria-current="true"]')).toHaveText(/^> Bed 1 /)

  // the camera flies to the chosen bed, and a hover over the bed names it and what stands in it,
  // as the planner's tooltip names a bed, in the words of its row: nothing yet, on the first
  // morning. The bed's center lies on the garden's vertical center line, at the camera's
  // target, so the pointer walks down that line until the tip names the bed, past the panel
  // row where the camera looks over it
  const tooltip = page.getByTestId('scene-tooltip')
  const stage = await page.getByTestId('canvas-root').boundingBox()
  if (stage === null) throw new Error('the garden has no box')
  const middle = stage.x + stage.width / 2
  const tipNames = async (name: string): Promise<boolean> =>
    (await tooltip.getAttribute('data-visible')) === 'true' &&
    (await tooltip.locator('strong').textContent()) === name
  await expect
    .poll(
      async () => {
        for (let step = -8; step <= 12; step += 1) {
          await page.mouse.move(middle, stage.y + stage.height / 2 + 25 * step)
          if (await tipNames('Bed 1')) return true
        }
        return false
      },
      { timeout: 10_000 },
    )
    .toBe(true)
  await expect(tooltip.locator('span')).toHaveText('empty')
  // and the tip goes once the pointer leaves the garden
  await page.mouse.move(middle, stage.y - 10)
  await expect(tooltip).toHaveAttribute('data-visible', 'false')

  // the pointer chooses beds too. With the camera held on the whole plot, the pointer walks the
  // garden's middle band until the tip names another bed, and a click there chooses it, as its
  // digit does. A press on the ground, which deselects in the planner, leaves the game's bed
  // chosen
  await follow.click()
  const chosenRow = beds.locator('li[aria-current="true"]')
  await expect(chosenRow).toHaveText(/^> Bed 1 /)
  await page.waitForTimeout(1_000)
  const bedAt = async (x: number, y: number): Promise<string | null> => {
    await page.mouse.move(x, y)
    await page.waitForTimeout(25)
    if ((await tooltip.getAttribute('data-visible')) !== 'true') return null
    return tooltip.locator('strong').textContent()
  }
  let other: { readonly name: string; readonly x: number; readonly y: number } | null = null
  let ground: { readonly x: number; readonly y: number } | null = null
  for (let row = 0.3; row <= 0.7 && other === null; row += 0.04) {
    for (let column = 0.15; column <= 0.85; column += 0.035) {
      const x = stage.x + stage.width * column
      const y = stage.y + stage.height * row
      const name = await bedAt(x, y)
      if (name === null) {
        ground ??= { x, y }
      } else if (name !== 'Bed 1' && name.startsWith('Bed ')) {
        // another bed, not the panel row, whose tip the planner's words name
        other = { name, x, y }
        break
      }
    }
  }
  if (other === null || ground === null) throw new Error('no second bed, or no ground, in view')
  await page.mouse.click(other.x, other.y)
  await expect(chosenRow).toHaveText(new RegExp(`^> ${other.name} `))
  await page.mouse.click(ground.x, ground.y)
  await page.waitForTimeout(300)
  await expect(chosenRow).toHaveText(new RegExp(`^> ${other.name} `))
  await follow.click()
  await page.keyboard.press('1')
  await expect(chosenRow).toHaveText(/^> Bed 1 /)

  // a verb the rules refuse shows their sentence as they word it
  await page.keyboard.press('h')
  await expect(top).toHaveText('Bed 1 has nothing growing in it')
  // the next key clears it, and the morning's line goes on to tomorrow's weather, as it does on
  // every day but the season's last. Space ends the day on a later morning
  await page.keyboard.press('Escape')
  await expect(top).toHaveText(/ Nothing needs you this morning\. Tomorrow, by the year's record: /)
  const first = await top.textContent()
  await page.keyboard.press('Space')
  await expect(top).not.toHaveText(first ?? '')
  const later = await top.textContent()
  expect(dateOf(later)).not.toBeNull()
  expect(dateOf(later)).not.toBe(dateOf(first))
  await expect(date).toHaveText(`Season 1, ${dateOf(later) ?? ''}`)
  // the morning put the chosen bed down, a digit chooses one, and the same digit puts it down
  const chosen = beds.locator('li[aria-current="true"]')
  await expect(chosen).toHaveCount(0)
  await page.keyboard.press('2')
  await expect(chosen).toHaveText(/^> Bed 2 /)
  await page.keyboard.press('2')
  await expect(chosen).toHaveCount(0)

  // the field guide is empty until a crop's first harvest here
  await page.keyboard.press('g')
  await expect(top).toHaveText(/^No cards yet: /)
  await expect(keys).toContainText('Escape closes the field guide')
  await page.keyboard.press('Escape')
  await expect(top).toHaveText(later ?? '')

  // a day at a time, picking whatever is ripe, until a harvest earns the guide's first card
  for (let day = 0; day < 150; day += 1) {
    const line = plain(await top.textContent())
    if (line.includes(' joined your field guide.')) break
    for (const bed of ripeIn(line)) {
      await page.keyboard.press(String(bed))
      const before = await top.textContent()
      await page.keyboard.press('h')
      await expect(top).not.toHaveText(before ?? '')
      // a bed seen to this morning: whatever else the line says, it isn't that nothing needs you
      await expect(top).not.toHaveText(/ Nothing needs you this morning\./)
    }
    const before = await top.textContent()
    await page.keyboard.press('Space')
    await expect(top).not.toHaveText(before ?? '')
  }
  await expect(top).toContainText(' joined your field guide.')
  const morning = await top.textContent()

  // G lists the cards by digit, and a digit opens one in the plot's place
  await page.keyboard.press('g')
  await expect(top).toHaveText(/^Field guide:\s1\s.+\.\sEscape closes\.$/)
  await page.keyboard.press('1')
  const card = page.getByTestId('panel-play-card')
  await expect(card.locator('h2')).not.toBeEmpty()
  await expect(card.locator('dt')).not.toHaveCount(0)
  await expect(card.locator('.play-card-sentence')).toHaveText(/^".+"/)
  await expect(card.locator('.play-card-source')).not.toBeEmpty()

  // the whole page, card and all, through the same axe rules the planner's surfaces meet
  const audit = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice'])
    .analyze()
  expect(audit.violations.map((violation) => `${violation.id}: ${violation.help}`)).toEqual([])
  await page.keyboard.press('Escape')
  await expect(card).toHaveCount(0)
  await expect(top).toHaveText(morning ?? '')

  // past the planner's 600 ms write delay, its saved garden is the visitor's still
  await page.waitForTimeout(1_000)
  expect(await page.evaluate((key) => localStorage.getItem(key), PLANNER_KEY)).toBe(PLANNER_GARDEN)

  // the save brings the same morning back
  await page.reload()
  await expect(top).toBeVisible({ timeout: SITE_TIMEOUT_MS })
  await expect(top).toHaveText(
    new RegExp(`^${(dateOf(morning) ?? 'no date').replace(' ', '\\s')}[,:]`),
  )
  // a garden restored past its first plan never shows the search
  await expect(placed).toHaveText(`The garden is in ${LABEL}`)
  await expect(search).toHaveCount(0)
  expect(await page.evaluate((key) => localStorage.getItem(key), PLANNER_KEY)).toBe(PLANNER_GARDEN)
  expect(errors).toEqual([])
})

/**
 * The verb in hand, as Stardew's hotbar holds a watering can: W clicked while no bed is chosen is
 * held, a click on a thirsty bed chooses the bed and waters it, the can stays in hand for the next
 * bed, and Escape puts it down
 */
test('holds W, and a click on a thirsty bed waters it', async ({ page }) => {
  test.setTimeout(SITE_TIMEOUT_MS + 240_000)
  await stubUpstreams(page)
  const errors = watchConsole(page)
  await page.goto('/play/')
  const top = page.getByTestId('readout-play-top')
  await expect(top).toBeVisible({ timeout: SITE_TIMEOUT_MS })
  await waitForCanvas(page)

  // the plan accepted and the season begun, the camera held over the whole plot, so each bed
  // stays where the pointer first finds it
  await page.keyboard.press('Enter')
  await expect(page.getByTestId('readout-play-prompt')).toHaveText(
    /^Enter again starts the season\./,
  )
  await page.keyboard.press('Enter')
  const rows = page.getByTestId('list-play-beds').locator('li')
  await expect(rows).toHaveCount(6)
  const follow = page.getByTestId('control-play-follow')
  await follow.click()
  await expect(follow).toHaveAttribute('aria-pressed', 'false')

  // where each bed lies, by the name its tip gives it, from the first point the pointer finds it at
  const tooltip = page.getByTestId('scene-tooltip')
  const stage = await page.getByTestId('canvas-root').boundingBox()
  if (stage === null) throw new Error('the garden has no box')
  const beds = new Map<string, { readonly x: number; readonly y: number }>()
  for (let row = 0.15; row <= 0.85 && beds.size < 6; row += 0.04) {
    for (let column = 0.1; column <= 0.9; column += 0.035) {
      const x = stage.x + stage.width * column
      const y = stage.y + stage.height * row
      await page.mouse.move(x, y)
      await page.waitForTimeout(25)
      if ((await tooltip.getAttribute('data-visible')) !== 'true') continue
      const name = await tooltip.locator('strong').textContent()
      if (name?.startsWith('Bed ') && !beds.has(name)) beds.set(name, { x, y })
    }
  }

  // a day at a time until a morning says a bed the pointer found wants water
  let thirsty: string | null = null
  for (let day = 0; day < 150; day += 1) {
    const line = plain(await top.textContent())
    thirsty =
      thirstyIn(line)
        .map((bed) => `Bed ${String(bed)}`)
        .find((name) => beds.has(name)) ?? null
    if (thirsty !== null) break
    await page.keyboard.press('Space')
    await expect(top).not.toHaveText(line)
  }
  if (thirsty === null)
    throw new Error(`no thirsty bed among those in view: ${[...beds.keys()].join(', ')}`)
  const at = beds.get(thirsty)
  const row = rows.nth(Number(thirsty.slice('Bed '.length)) - 1)
  if (at === undefined) throw new Error(`${thirsty} isn't in view`)
  await expect(row).toHaveText(/\sthirsty$/)

  // a morning chose no bed, so W picks up the can and sends the rules nothing: the morning's
  // line stays, with no word that a bed must be chosen first
  await expect(page.getByTestId('list-play-beds').locator('li[aria-current="true"]')).toHaveCount(0)
  const can = page
    .getByTestId('readout-play-legend')
    .getByRole('button', { name: 'W', exact: true })
  const morning = await top.textContent()
  await can.click()
  await expect(can).toHaveAttribute('aria-pressed', 'true')
  await expect(top).toHaveText(morning ?? '')

  // a click on the bed chooses it, and the can waters it: its row says it's growing, or sown
  // where the plan sowed it this very morning, and the can is still in hand
  await page.mouse.click(at.x, at.y)
  await expect(row).toHaveText(new RegExp(`^>\\s${thirsty}\\s.*\\s(?:growing|sown)$`))
  await expect(can).toHaveAttribute('aria-pressed', 'true')

  // Escape puts the can down and leaves the bed chosen
  await page.keyboard.press('Escape')
  await expect(can).not.toHaveAttribute('aria-pressed', 'true')
  await expect(row).toHaveText(new RegExp(`^>\\s${thirsty}\\s`))

  // the page's sound switch is on, and with no track of the owner's served there's no music switch
  await expect(page.getByTestId('control-play-sound')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByTestId('control-play-music')).toHaveCount(0)
  expect(errors).toEqual([])
})

test("B builds a seventh bed the row can't grow over, and a reload keeps the bed", async ({
  page,
}) => {
  test.setTimeout(SITE_TIMEOUT_MS + 120_000)
  await stubUpstreams(page)
  const errors = watchConsole(page)
  await page.goto('/play/')
  const top = page.getByTestId('readout-play-top')
  await expect(top).toBeVisible({ timeout: SITE_TIMEOUT_MS })
  await waitForCanvas(page)

  // the plan page's key line names B and the up and down arrows, and B has a key on the screen
  const keys = page.getByTestId('readout-play-legend')
  await expect(keys).toContainText('B builds a bed')
  await expect(keys).toContainText('the up and down arrows lengthen or shorten it')
  await expect(keys.getByRole('button', { name: 'B', exact: true })).toBeVisible()

  // B builds Bed 7, east of the row on the middle band, and the plan offers it crops
  await page.keyboard.press('b')
  const plan = page.getByTestId('list-play-plan').locator('li')
  await expect(plan.nth(6)).toHaveText(/^Bed\s7:\ssow\s/)
  await expect(keys).toContainText('1 to 7 chooses a bed')
  // the row can't grow over the new bed, and the top line says so in the rules' words
  await page.keyboard.press('ArrowUp')
  await expect(top).toHaveText(/^The\srow\swould\sstand\sover\sBed\s7$/)

  // the save keeps the seventh bed
  await page.waitForTimeout(1_000)
  await page.reload()
  await expect(top).toBeVisible({ timeout: SITE_TIMEOUT_MS })
  await expect(page.getByTestId('list-play-plan').locator('li').nth(6)).toHaveText(
    /^Bed\s7:\ssow\s/,
  )
  expect(errors).toEqual([])
})
