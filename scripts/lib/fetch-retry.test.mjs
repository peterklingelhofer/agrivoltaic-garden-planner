// Run with: node --test scripts/lib/fetch-retry.test.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { fetchWithRetry, MAX_WAIT_S, waitSeconds } from './fetch-retry.mjs'

const URL_UNDER_TEST = 'https://example.test/file'

/** What Hugging Face sends with every answer while requests are left in the window */
const WINDOW_OPEN = { ratelimit: '"resolvers";r=2999;t=250' }

/** A fake host: hands out the given answers in order and records each request and each wait as it happens */
const host = (...answers) => {
  const events = []
  const options = {
    fetch: async () => {
      events.push('ask')
      return answers.shift()
    },
    sleep: async (ms) => {
      events.push(`wait ${String(ms)}`)
    },
    log: () => {},
  }
  return { options, events }
}

const answer = (status, headers = {}) => new Response(null, { status, headers })

test('waits out the window a rate limit names, then asks once more', async () => {
  const refusal = new Response('busy', {
    status: 429,
    headers: { ratelimit: '"resolvers";r=0;t=140' },
  })
  const fake = host(refusal, answer(200))
  const response = await fetchWithRetry(URL_UNDER_TEST, fake.options)
  assert.equal(response.status, 200)
  assert.deepEqual(fake.events, ['ask', 'wait 141000', 'ask'])
  assert.equal(refusal.bodyUsed, true, 'the refused answer is let go before the wait')
})

test('asks again after 5 s when a server error names no wait, whatever is left of the window', async () => {
  for (const status of [500, 502, 503, 504]) {
    const fake = host(answer(status, WINDOW_OPEN), answer(200))
    const response = await fetchWithRetry(URL_UNDER_TEST, fake.options)
    assert.equal(response.status, 200, String(status))
    assert.deepEqual(fake.events, ['ask', 'wait 5000', 'ask'], String(status))
  }
})

test('gives a second refusal back without a third try', async () => {
  const fake = host(answer(503), answer(503), answer(200))
  const response = await fetchWithRetry(URL_UNDER_TEST, fake.options)
  assert.equal(response.status, 503)
  assert.deepEqual(fake.events, ['ask', 'wait 5000', 'ask'])
})

test('takes any other answer as final, with no wait', async () => {
  for (const status of [200, 400, 401, 403, 404]) {
    const fake = host(answer(status, WINDOW_OPEN), answer(200))
    const response = await fetchWithRetry(URL_UNDER_TEST, fake.options)
    assert.equal(response.status, status)
    assert.deepEqual(fake.events, ['ask'], String(status))
  }
})

test('says what it waits for', async () => {
  const fake = host(answer(429, { 'retry-after': '2' }), answer(200))
  const lines = []
  await fetchWithRetry(URL_UNDER_TEST, { ...fake.options, log: (line) => lines.push(line) })
  assert.deepEqual(lines, [`${URL_UNDER_TEST}: 429 , waiting 3 s before a second try`])
})

test('reads the wait from Retry-After first, from the window on a 429 only, and caps it', () => {
  const wait = (status, init) => waitSeconds({ status, headers: new Headers(init) })
  assert.equal(wait(429, { 'retry-after': '30', ratelimit: '"api";r=0;t=200' }), 31)
  assert.equal(wait(429, { ratelimit: '"api";r=0;t=200' }), 201)
  assert.equal(wait(503, WINDOW_OPEN), 5)
  assert.equal(wait(503, { 'retry-after': '30', ...WINDOW_OPEN }), 31)
  assert.equal(wait(429, { 'retry-after': 'Wed, 21 Oct 2026 07:28:00 GMT' }), 5)
  assert.equal(wait(429, {}), 5)
  assert.equal(wait(429, { 'retry-after': '3600' }), MAX_WAIT_S)
})
