import { setTimeout as pause } from 'node:timers/promises'

/**
 * A download that asks a second time when the host says it's busy.
 *
 * Written for the build's one download from a host that limits requests by address
 * (`fetch-agent-model.mjs`, huggingface.co). A build machine shares its address with other
 * people's builds, so "429 Too Many Requests" says nothing about this build, and the first build
 * to meet one deployed nothing. Hugging Face counts in windows of five minutes and names the
 * seconds left in the window, so one wait of that length is the remedy
 */

/**
 * The longest wait in seconds, a little past Hugging Face's five-minute window. Cloudflare stops a
 * build at 20 minutes and this one takes up to 12, so it can afford one such wait
 */
export const MAX_WAIT_S = 305

/**
 * Seconds to wait before the second try: one more than the answer asks for where it names a wait,
 * and 5 where it names none. `Retry-After` in seconds names one on any answer. The `t=` of a
 * `RateLimit` header names one on a 429 only: Hugging Face sends that header with every answer, and
 * `t` is the time left in the window, which a server error has no reason to sit through
 */
export const waitSeconds = ({ status, headers }) => {
  const asked = [
    headers.get('retry-after'),
    status === 429 ? /;\s*t=(\d+)/.exec(headers.get('ratelimit') ?? '')?.[1] : undefined,
  ]
    .map(Number)
    .find((seconds) => seconds > 0)
  return Math.min(asked === undefined ? 5 : asked + 1, MAX_WAIT_S)
}

/** Busy or failing, which the same request can outlast. Any other refusal is the answer */
const worthAnotherTry = (status) => status === 429 || status >= 500

/**
 * `fetch` with one wait and a second try after a 429 or a 5xx. It returns the last answer, good or
 * bad, so the caller's own check of `response.ok` still decides what a refusal means
 */
export const fetchWithRetry = async (
  url,
  { fetch: send = fetch, sleep = pause, log = console.warn } = {},
) => {
  const first = await send(url)
  if (!worthAnotherTry(first.status)) return first
  const seconds = waitSeconds(first)
  log(
    `${url}: ${String(first.status)} ${first.statusText}, waiting ${String(seconds)} s before a second try`,
  )
  await first.body?.cancel()
  await sleep(seconds * 1000)
  return send(url)
}
