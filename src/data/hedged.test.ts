import { afterEach, beforeEach, describe, expect, it, jest } from 'bun:test'
import { vi } from '../../test/vi'
import { hedged } from './hedged'

/**
 * Both requests are held here until a test answers or refuses them, and the clock is faked, so each
 * order they can land in is played out one step at a time
 */

const AFTER_MS = 100

const held = () => {
  let resolve: (value: string) => void = () => undefined
  let reject: (error: Error) => void = () => undefined
  const promise = new Promise<string>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

const PENDING = 'still pending'

/**
 * Reads how a promise has ended once the microtasks have run: its value, its error, or `PENDING`.
 * The test timeout can't stop bun's `resolves` or `rejects`, so either one would hang the run on a
 * promise that never ended
 */
const watch = (promise: Promise<unknown>): (() => Promise<unknown>) => {
  let ended: unknown = PENDING
  const note = (outcome: unknown): void => {
    ended = outcome
  }
  promise.then(note, note)
  return async () => {
    await vi.advanceTimersByTimeAsync(0)
    return ended
  }
}

/** One hedged call, with the handles on both of its requests and on how it ended */
const race = (signal: AbortSignal | null = null) => {
  const one = held()
  const two = held()
  const first = vi.fn((_signal: AbortSignal, _answering: () => void) => one.promise)
  const second = vi.fn((_signal: AbortSignal) => two.promise)
  const ended = watch(hedged(first, second, { afterMs: AFTER_MS, signal }))
  return {
    one,
    two,
    first,
    second,
    ended,
    answering: () => first.mock.calls[0]?.[1](),
    firstSignal: () => first.mock.calls[0]?.[0],
    secondSignal: () => second.mock.calls[0]?.[0],
  }
}

beforeEach(() => {
  vi.useFakeTimers()
})

afterEach(() => {
  vi.useRealTimers()
})

describe('when the second request is asked', () => {
  it('asks the first at once, and the second only once the head start has passed', async () => {
    const { first, second } = race()
    expect(first).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(AFTER_MS - 20)
    expect(second).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(20)
    expect(second).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(AFTER_MS * 10)
    expect(second).toHaveBeenCalledTimes(1)
  })

  it('asks the second as soon as the first refuses, and that once only', async () => {
    const { one, two, second, ended } = race()
    one.reject(new Error('first refused'))
    await vi.advanceTimersByTimeAsync(0)
    expect(second).toHaveBeenCalledTimes(1)
    await vi.advanceTimersByTimeAsync(AFTER_MS * 10)
    expect(second).toHaveBeenCalledTimes(1)
    two.resolve('second')
    expect(await ended()).toBe('second')
  })

  it("doesn't ask again when the first refuses after the clock has asked", async () => {
    const { one, second } = race()
    await vi.advanceTimersByTimeAsync(AFTER_MS)
    one.reject(new Error('first refused'))
    await vi.advanceTimersByTimeAsync(0)
    expect(second).toHaveBeenCalledTimes(1)
  })

  it('never asks on the clock once the first is answering', async () => {
    const { one, second, answering, ended } = race()
    await vi.advanceTimersByTimeAsync(AFTER_MS - 20)
    answering()
    await vi.advanceTimersByTimeAsync(AFTER_MS * 10)
    expect(second).not.toHaveBeenCalled()
    one.resolve('first')
    expect(await ended()).toBe('first')
  })

  it('still asks when an answering first request refuses later', async () => {
    const { one, two, second, answering, ended } = race()
    answering()
    await vi.advanceTimersByTimeAsync(AFTER_MS * 10)
    one.reject(new Error('the body broke off'))
    await vi.advanceTimersByTimeAsync(0)
    expect(second).toHaveBeenCalledTimes(1)
    two.resolve('second')
    expect(await ended()).toBe('second')
  })
})

describe('the first answer wins', () => {
  it("takes the second's and aborts the first", async () => {
    const { two, ended, firstSignal, secondSignal } = race()
    await vi.advanceTimersByTimeAsync(AFTER_MS)
    two.resolve('second')
    expect(await ended()).toBe('second')
    expect(firstSignal()?.aborted).toBe(true)
    expect(secondSignal()?.aborted).toBe(false)
  })

  it("takes the first's and aborts the second", async () => {
    const { one, ended, firstSignal, secondSignal } = race()
    await vi.advanceTimersByTimeAsync(AFTER_MS)
    one.resolve('first')
    expect(await ended()).toBe('first')
    expect(firstSignal()?.aborted).toBe(false)
    expect(secondSignal()?.aborted).toBe(true)
  })
})

describe('a refusal', () => {
  it('by the second request waits for the first', async () => {
    const { one, two, ended } = race()
    await vi.advanceTimersByTimeAsync(AFTER_MS)
    two.reject(new Error('second refused'))
    expect(await ended()).toBe(PENDING)
    one.resolve('first')
    expect(await ended()).toBe('first')
  })

  it('by the first request waits for the second', async () => {
    const { one, two, ended } = race()
    one.reject(new Error('first refused'))
    expect(await ended()).toBe(PENDING)
    two.resolve('second')
    expect(await ended()).toBe('second')
  })

  it("by both raises the first's own error, when its refusal asked the second", async () => {
    const { one, two, ended } = race()
    const refusal = new Error('first refused')
    one.reject(refusal)
    await vi.advanceTimersByTimeAsync(0)
    two.reject(new Error('second refused'))
    expect(await ended()).toBe(refusal)
  })

  it("by both raises the first's own error, when the second refused before it", async () => {
    const { one, two, ended } = race()
    const refusal = new Error('first refused')
    await vi.advanceTimersByTimeAsync(AFTER_MS)
    two.reject(new Error('second refused'))
    await vi.advanceTimersByTimeAsync(0)
    one.reject(refusal)
    expect(await ended()).toBe(refusal)
  })

  it("by both raises the first's own error, when the clock asked and the first refused first", async () => {
    const { one, two, ended } = race()
    const refusal = new Error('first refused')
    await vi.advanceTimersByTimeAsync(AFTER_MS)
    one.reject(refusal)
    await vi.advanceTimersByTimeAsync(0)
    two.reject(new Error('second refused'))
    expect(await ended()).toBe(refusal)
  })

  const throwing = (what: string) => (): Promise<string> => {
    throw new Error(what)
  }

  it('is what a second request that throws before it returns a promise makes', async () => {
    // once where the clock asks it, and once where the first refusal does
    for (const waitMs of [AFTER_MS, 0]) {
      const one = held()
      const refusal = new Error('first refused')
      const second = vi.fn(throwing('second threw'))
      const ended = watch(hedged(() => one.promise, second, { afterMs: AFTER_MS }))
      await vi.advanceTimersByTimeAsync(waitMs)
      one.reject(refusal)
      expect(await ended()).toBe(refusal)
      expect(second).toHaveBeenCalledTimes(1)
    }
  })

  it('is what a first request that throws before it returns a promise makes', async () => {
    const ended = watch(
      hedged(throwing('first threw'), () => Promise.resolve('second'), { afterMs: AFTER_MS }),
    )
    expect(await ended()).toBe('second')
  })
})

/** These requests ignore their signals, so whatever ends here is ended by `hedged` itself */
describe("the caller's own cancel", () => {
  it('ends the first request with its reason, and a second still waiting is never asked', async () => {
    const caller = new AbortController()
    const reason = new Error('another place')
    const { one, second, ended, firstSignal } = race(caller.signal)
    caller.abort(reason)
    expect(await ended()).toBe(reason)
    expect(firstSignal()?.reason).toBe(reason)
    expect(jest.getTimerCount()).toBe(0)
    // the request then refuses, as a canceled fetch does, and that asks nothing either
    one.reject(reason)
    await vi.advanceTimersByTimeAsync(AFTER_MS * 10)
    expect(second).not.toHaveBeenCalled()
  })

  it('ends both requests with its reason once the second is out', async () => {
    const caller = new AbortController()
    const reason = new Error('another place')
    const { ended, firstSignal, secondSignal } = race(caller.signal)
    await vi.advanceTimersByTimeAsync(AFTER_MS)
    caller.abort(reason)
    expect(await ended()).toBe(reason)
    expect(firstSignal()?.reason).toBe(reason)
    expect(secondSignal()?.reason).toBe(reason)
  })

  it('asks neither where the signal had already ended at the call', async () => {
    const reason = new Error('another place')
    const { first, second, ended } = race(AbortSignal.abort(reason))
    expect(await ended()).toBe(reason)
    expect(jest.getTimerCount()).toBe(0)
    await vi.advanceTimersByTimeAsync(AFTER_MS * 10)
    expect(first).not.toHaveBeenCalled()
    expect(second).not.toHaveBeenCalled()
  })
})

describe('once it has settled', () => {
  it('leaves no clock running', async () => {
    const early = race()
    early.one.resolve('first')
    expect(await early.ended()).toBe('first')
    expect(jest.getTimerCount()).toBe(0)

    const slow = race()
    slow.answering()
    expect(jest.getTimerCount()).toBe(0)
  })

  it('no longer listens to the caller, whether it was answered or refused', async () => {
    const caller = new AbortController()
    const answered = race(caller.signal)
    answered.one.resolve('first')
    expect(await answered.ended()).toBe('first')
    const refused = race(caller.signal)
    const refusal = new Error('first refused')
    refused.one.reject(refusal)
    await vi.advanceTimersByTimeAsync(0)
    refused.two.reject(new Error('second refused'))
    expect(await refused.ended()).toBe(refusal)

    caller.abort()
    expect(answered.firstSignal()?.aborted).toBe(false)
    expect(refused.firstSignal()?.aborted).toBe(false)
    expect(refused.secondSignal()?.aborted).toBe(false)
  })
})
