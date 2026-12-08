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

/** The beds a morning's line says are ripe: "Beds 2 and 5 are ready to pick." is 2 and 5 */
const ripeIn = (line: string): number[] => {
  const named = /Beds? ([\d, and]+?) (?:is|are) ready to pick\./.exec(plain(line))?.[1] ?? ''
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
  await expect(beds.locator('li[aria-current="true"]')).toHaveText(/^> Bed 1 /)

  // a verb the rules refuse shows their sentence as they word it
  await page.keyboard.press('h')
  await expect(top).toHaveText('Bed 1 has nothing growing in it')
  // the next key clears it, and Space ends the day on a later morning
  await page.keyboard.press('Escape')
  await expect(top).toHaveText(/ Nothing needs you this morning\.$/)
  const first = await top.textContent()
  await page.keyboard.press('Space')
  await expect(top).not.toHaveText(first ?? '')
  const later = await top.textContent()
  expect(dateOf(later)).not.toBeNull()
  expect(dateOf(later)).not.toBe(dateOf(first))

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
