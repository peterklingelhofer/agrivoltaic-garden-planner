import { AxeBuilder } from '@axe-core/playwright'
import { expect, type Page, test } from '@playwright/test'
import { gameEnabled } from '../src/play/flag.ts'
import { SITE_TIMEOUT_MS, stubUpstreams, watchConsole } from './fixtures/app.ts'

// the suite builds without the game, so this drives a page that isn't in the build and skips.
// `VITE_GAME=on bun run test:e2e -- e2e/play-places.spec.ts` builds the page in and runs it,
// because the webServer's build inherits the variable
// biome-ignore lint/suspicious/noSkippedTests: gated on the build flag, see above
test.skip(
  !gameEnabled({ VITE_GAME: process.env.VITE_GAME }),
  'built without the game: VITE_GAME=on',
)

const AXE_TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice']

/** A line's text with each space as a plain one, the page's no-break spaces among them */
const plain = (line: string | null): string => (line ?? '').replace(/\s/g, ' ')

/** "Apr 26", the date a morning's line opens with */
const dateOf = (line: string | null): string | null =>
  /^([A-Z][a-z]{2} \d{1,2})/.exec(plain(line))?.[1] ?? null

/** The page open on a garden, its first morning's line up */
const opened = async (page: Page, address: string): Promise<void> => {
  await page.goto(address)
  await expect(page.getByTestId('readout-play-top')).toBeVisible({ timeout: SITE_TIMEOUT_MS })
}

const violations = async (page: Page): Promise<readonly string[]> =>
  (await new AxeBuilder({ page }).withTags(AXE_TAGS).analyze()).violations.map(
    (violation) => `${violation.id}: ${violation.help}`,
  )

/**
 * A garden for each place: the start offers five places beside the search and lists the gardens
 * kept for the others, a quick pick opens a garden of its own, the page opens on the last garden
 * played, and each place's garden comes back as it was left
 */
test('keeps a garden for each place and lists them at the start', async ({ page }) => {
  test.setTimeout(4 * SITE_TIMEOUT_MS)
  await stubUpstreams(page)
  const errors = watchConsole(page)
  await opened(page, '/play/')

  const picks = page.getByTestId('list-play-picks').getByRole('link')
  await expect(picks).toHaveText([
    'Amherst, Massachusetts',
    'Bridgeton, New Jersey',
    'Tucson, Arizona',
    'Montpellier, France',
    'Heggelbach, Germany',
  ])
  await expect(picks.nth(1)).toHaveAttribute(
    'href',
    '?lat=39.4300&lon=-75.2300&label=Bridgeton%2C+New+Jersey',
  )
  const saved = page.getByTestId('list-play-saved').getByRole('link')
  await expect(saved).toHaveCount(0)

  // Amherst's first bed takes its second crop first, a morning the rules bring and the page saves
  const firstBed = page.getByTestId('list-play-plan').locator('li').first()
  const offered = plain(await firstBed.textContent())
  await page.keyboard.press('1')
  await page.keyboard.press('p')
  await page.keyboard.press('2')
  await expect(firstBed).not.toHaveText(offered)
  const chosen = plain(await firstBed.textContent())

  // a quick pick opens a garden of its own, and the start lists the garden kept at Amherst
  await picks.nth(1).click()
  await page.waitForURL(/label=Bridgeton/)
  await expect(page.getByTestId('readout-play-top')).toBeVisible({ timeout: SITE_TIMEOUT_MS })
  await expect(page.getByTestId('readout-site-label')).toHaveText('Bridgeton, New Jersey')
  await expect(saved).toHaveText(['Amherst, Massachusetts, season 1'])
  await page.keyboard.press('Enter')
  const placed = page.getByTestId('readout-play-place')
  await expect(placed).toHaveText('The garden is in Bridgeton, New Jersey')

  // with no place in the address, the page opens on the last garden played
  await opened(page, '/play/')
  await expect(placed).toHaveText('The garden is in Bridgeton, New Jersey')
  await expect(page.getByTestId('readout-play-prompt')).toHaveText(/^Enter again starts/)

  // and Amherst's garden comes back as it was left, at its start, listing Bridgeton's
  await opened(page, '/play/?lat=42.3736&lon=-72.5199&label=Amherst%2C+Massachusetts')
  await expect(firstBed).toHaveText(chosen)
  await expect(saved).toHaveText(['Bridgeton, New Jersey, season 1'])
  expect(await violations(page)).toEqual([])

  // N twice starts that place over, and Bridgeton's garden stays kept
  await page.keyboard.press('n')
  await page.keyboard.press('n')
  await expect(firstBed).toHaveText(offered)
  await expect(saved).toHaveText(['Bridgeton, New Jersey, season 1'])
  expect(errors).toEqual([])
})

test.describe('on a phone', () => {
  test.use({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true })

  /**
   * The keys the key line names, and the six digits on the day page, as buttons a tap presses,
   * kept at the foot of the window with the morning's line in view
   */
  test('plays by touch', async ({ page }) => {
    test.setTimeout(2 * SITE_TIMEOUT_MS)
    await stubUpstreams(page)
    const errors = watchConsole(page)
    await opened(page, '/play/')
    const top = page.getByTestId('readout-play-top')
    const keys = page.getByTestId('readout-play-legend')

    // Enter accepts the plan, and Enter again starts the season
    await keys.getByRole('button', { name: 'Enter' }).tap()
    await expect(page.getByTestId('readout-play-prompt')).toHaveText(/^Enter again starts/)
    await keys.getByRole('button', { name: 'Enter' }).tap()

    // the day page has the six digits, and a tap on one chooses its bed
    const digits = page.getByTestId('list-play-digits').getByRole('button')
    await expect(digits).toHaveText(['1', '2', '3', '4', '5', '6'])
    await digits.nth(2).tap()
    const beds = page.getByTestId('list-play-beds')
    await expect(beds.locator('li[aria-current="true"]')).toHaveText(/^> Bed 3 /)

    // a tap leaves the focus where it was, so the keyboard's Space still ends the day
    const first = await top.textContent()
    await page.keyboard.press('Space')
    await expect(top).not.toHaveText(first ?? '')
    const second = await top.textContent()
    expect(dateOf(second)).not.toBe(dateOf(first))

    // a tap on Space ends the day too, with the morning's line still in view
    await keys.getByRole('button', { name: 'Space' }).tap()
    await expect(top).not.toHaveText(second ?? '')
    expect(dateOf(await top.textContent())).not.toBe(dateOf(second))
    await expect(top).toBeInViewport()
    await expect(keys).toBeInViewport()

    expect(await violations(page)).toEqual([])
    expect(errors).toEqual([])
  })
})
