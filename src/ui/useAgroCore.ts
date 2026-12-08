import { useEffect, useState } from 'react'
import { agroCore } from '../sim/core'
import { awaitAgroCore } from '../sim/rust-core-load'

/**
 * Whether this page's crop-science core has landed, rendering once more when it does.
 *
 * The page loads that core after its first paint, so a panel that reads a crop-science figure
 * without waiting on a resolved site, as the water panel's standing notes do, renders without it
 * until this turns true. Every figure behind a resolved site needs no such wait: `resolveSite`
 * holds the lookup on the same core. A core that never loads leaves this false, and the lookup
 * says why
 */
export const useAgroCore = (): boolean => {
  const [landed, setLanded] = useState(() => agroCore() !== null)
  useEffect(() => {
    if (landed) return undefined
    let live = true
    awaitAgroCore(import.meta.env).then(
      () => {
        if (live) setLanded(true)
      },
      () => undefined,
    )
    return () => {
      live = false
    }
  }, [landed])
  return landed
}
