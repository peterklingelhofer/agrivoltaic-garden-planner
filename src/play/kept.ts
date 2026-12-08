/**
 * A choice this browser keeps for the page, beside the game's saves: read and written through
 * guards, so a browser that keeps nothing still plays, with the page's own default each time
 */
export const readKept = (key: string): string | null => {
  try {
    return globalThis.localStorage.getItem(key)
  } catch {
    return null
  }
}

export const writeKept = (key: string, value: string): void => {
  try {
    globalThis.localStorage.setItem(key, value)
  } catch {
    // kept nowhere, so the page's default stands next time
  }
}
