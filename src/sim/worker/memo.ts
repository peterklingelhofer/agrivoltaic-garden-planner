// a garden's answer is a few megabytes, so dozens stay, and the largest plot's stays alone
const MEMO_BUDGET_BYTES = 256 * 1024 * 1024

// found by walking the answer, so a typed array added to it later is counted with no change here
export const typedArrayBytes = (value: unknown): number => {
  if (ArrayBuffer.isView(value)) return value.byteLength
  if (typeof value !== 'object' || value === null) return 0
  return Object.values(value).reduce<number>((sum, item) => sum + typedArrayBytes(item), 0)
}

/** Answers by key. Past a budget of typed array bytes, the ones used longest ago go */
export const createResultMemo = <T>(budgetBytes = MEMO_BUDGET_BYTES) => {
  // a Map lists its keys in the order they were set, so the first is the one used longest ago
  const entries = new Map<string, { readonly value: T; readonly bytes: number }>()
  let heldBytes = 0
  const drop = (key: string): void => {
    heldBytes -= entries.get(key)?.bytes ?? 0
    entries.delete(key)
  }
  return {
    get(key: string): T | undefined {
      const entry = entries.get(key)
      if (entry === undefined) return undefined
      // set again, as the one used last
      entries.delete(key)
      entries.set(key, entry)
      return entry.value
    },
    set(key: string, value: T): void {
      drop(key)
      const bytes = typedArrayBytes(value)
      entries.set(key, { value, bytes })
      heldBytes += bytes
      // the new one is listed last and stays, whatever its size
      for (const oldest of entries.keys()) {
        if (heldBytes <= budgetBytes || oldest === key) break
        drop(oldest)
      }
    },
  }
}
