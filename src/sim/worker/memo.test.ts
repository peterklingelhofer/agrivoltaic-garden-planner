import { describe, expect, it } from 'bun:test'
import { createResultMemo, typedArrayBytes } from './memo'

// an answer that holds this many bytes of typed arrays
const answer = (bytes: number) => ({ raster: { skyViewFactor: new Uint8Array(bytes) } })
type Answer = ReturnType<typeof answer>

describe('the light check memo', () => {
  it('keeps an answer asked for again over an older one that was not', () => {
    const memo = createResultMemo<Answer>(100)
    memo.set('a', answer(40))
    memo.set('b', answer(40))
    expect(memo.get('a')).toBeDefined()
    memo.set('c', answer(40))
    expect(memo.get('b')).toBeUndefined()
    expect(memo.get('a')).toBeDefined()
    expect(memo.get('c')).toBeDefined()
  })

  it('drops as many of the oldest as the budget needs, and counts a key set twice once', () => {
    const memo = createResultMemo<Answer>(100)
    memo.set('a', answer(40))
    memo.set('a', answer(40))
    memo.set('b', answer(40))
    expect(memo.get('a')).toBeDefined()
    expect(memo.get('b')).toBeDefined()
    memo.set('c', answer(90))
    expect(memo.get('a')).toBeUndefined()
    expect(memo.get('b')).toBeUndefined()
    expect(memo.get('c')).toBeDefined()
  })

  it('keeps the newest answer when it alone is over the budget', () => {
    const memo = createResultMemo<Answer>(100)
    memo.set('a', answer(10))
    memo.set('big', answer(500))
    expect(memo.get('a')).toBeUndefined()
    expect(memo.get('big')).toBeDefined()
    memo.set('c', answer(10))
    expect(memo.get('big')).toBeUndefined()
    expect(memo.get('c')).toBeDefined()
  })

  it('counts every typed array, however deep in the answer it lies', () => {
    const nested = {
      raster: {
        monthly: [new Float32Array(10), new Float32Array(10)],
        windows: [{ label: 'season', under: new Float64Array(2) }],
      },
      bedLight: [{ means: [1, 2, 3] }],
      elapsedMs: 5,
      note: null,
    }
    expect(typedArrayBytes(nested)).toBe(10 * 4 + 10 * 4 + 2 * 8)
  })
})
