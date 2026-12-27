/**
 * One answer from two requests that can each give it.
 *
 * `first` is asked at once. `second` is asked once at most: as soon as `first` refuses, or when
 * `afterMs` have passed and `first` hasn't started to answer. `first` calls `answering` when its
 * response has started to arrive, and from then on `second` is asked only if `first` refuses, so a
 * slow body is waited for. The first whole answer wins and the other request's signal is aborted.
 * When both refuse, the error raised is `first`'s own. `options.signal` ends both, and one that
 * has already ended asks neither
 */
export const hedged = <T>(
  first: (signal: AbortSignal, answering: () => void) => Promise<T>,
  second: (signal: AbortSignal) => Promise<T>,
  options: { readonly afterMs: number; readonly signal?: AbortSignal | null },
): Promise<T> =>
  new Promise<T>((resolve, reject) => {
    const { afterMs, signal } = options
    const toFirst = new AbortController()
    const toSecond = new AbortController()
    let timer: ReturnType<typeof setTimeout> | undefined
    let settled = false
    let askedSecond = false
    let refusals = 0
    let firstError: unknown

    const settle = (): void => {
      settled = true
      clearTimeout(timer)
      signal?.removeEventListener('abort', cancel)
    }
    const cancel = (): void => {
      settle()
      toFirst.abort(signal?.reason)
      toSecond.abort(signal?.reason)
      reject(signal?.reason)
    }
    const answered = (value: T, other: AbortController): void => {
      if (settled) return
      settle()
      other.abort()
      resolve(value)
    }
    const refused = (): void => {
      refusals += 1
      if (settled || refusals < 2) return
      settle()
      reject(firstError)
    }
    // the async wrappers make a request that throws before it returns a promise a refusal too
    const askSecond = (): void => {
      if (settled || askedSecond) return
      askedSecond = true
      clearTimeout(timer)
      void (async () => second(toSecond.signal))().then(
        (value) => answered(value, toFirst),
        refused,
      )
    }

    if (signal?.aborted === true) {
      cancel()
      return
    }
    signal?.addEventListener('abort', cancel, { once: true })
    timer = setTimeout(askSecond, afterMs)
    void (async () => first(toFirst.signal, () => clearTimeout(timer)))().then(
      (value) => answered(value, toSecond),
      (error: unknown) => {
        firstError = error
        askSecond()
        refused()
      },
    )
  })
