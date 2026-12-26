// Run with: node --test scripts/lib/fetch-retry.test.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { fetchWithRetry, MAX_WAIT_S, waitSeconds } from './fetch-retry.mjs'

const URL_UNDER_TEST = 'https://example.test/file'

/** A fake host: hands out the given answers in order and records each wait it's asked to sit through */
const host = (...answers) => {
  const waits = []
  let asked = 0
  const options = {
    fetch: async () => {
      asked += 1
      return answers.shift()
    },
    sleep: async (ms) => {
      waits.push(ms)
    },
    log: () => {},
  }
  return { options, waits, asked: () => asked }
}

const answer = (status, headers = {}) => new Response(null, { status, headers })

test('waits out the window a rate limit names, then asks once more', async () => {
  const fake = host(answer(429, { ratelimit: '"resolvers";r=0;t=140' }), answer(200))
  const response = await fetchWithRetry(URL_UNDER_TEST, fake.options)
  assert.equal(response.status, 200)
  assert.deepEqual(fake.waits, [141_000])
  assert.equal(fake.asked(), 2)
})

test('gives a second refusal back without a third try', async () => {
  const fake = host(answer(503), answer(503), answer(200))
  const response = await fetchWithRetry(URL_UNDER_TEST, fake.options)
  assert.equal(response.status, 503)
  assert.deepEqual(fake.waits, [5000])
  assert.equal(fake.asked(), 2)
})

test('takes any other refusal as the answer, with no wait', async () => {
  const fake = host(answer(404), answer(200))
  const response = await fetchWithRetry(URL_UNDER_TEST, fake.options)
  assert.equal(response.status, 404)
  assert.deepEqual(fake.waits, [])
  assert.equal(fake.asked(), 1)
})

test('returns a first good answer as it is', async () => {
  const fake = host(answer(200), answer(429))
  const response = await fetchWithRetry(URL_UNDER_TEST, fake.options)
  assert.equal(response.status, 200)
  assert.deepEqual(fake.waits, [])
  assert.equal(fake.asked(), 1)
})

test('says what it waits for', async () => {
  const fake = host(answer(429, { 'retry-after': '2' }), answer(200))
  const lines = []
  await fetchWithRetry(URL_UNDER_TEST, { ...fake.options, log: (line) => lines.push(line) })
  assert.deepEqual(lines, [`${URL_UNDER_TEST}: 429 , waiting 3 s before a second try`])
})

test('reads the wait from Retry-After first, then from the rate limit header, and caps it', () => {
  const wait = (init) => waitSeconds(new Headers(init))
  assert.equal(wait({ 'retry-after': '30', ratelimit: '"api";r=0;t=200' }), 31)
  assert.equal(wait({ ratelimit: '"api";r=0;t=200' }), 201)
  assert.equal(wait({ 'retry-after': 'Wed, 21 Oct 2026 07:28:00 GMT' }), 5)
  assert.equal(wait({}), 5)
  assert.equal(wait({ 'retry-after': '3600' }), MAX_WAIT_S)
})
