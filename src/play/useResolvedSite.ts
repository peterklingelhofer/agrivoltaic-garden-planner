import { useCallback, useEffect, useState } from 'react'
import { type ResolvedSite, resolveSite, type SitePart } from '../data/site'
import { messageOf } from '../state/safe'
import type { AsyncState } from '../state/slices'
import type { LatLon } from '../types/geo'

export interface PlaceRequest {
  readonly location: LatLon
  readonly label: string
  /** The country a geocoder named, which narrows the fallback clock to that country's zones */
  readonly countryCode: string | null
}

export interface ResolvedLookup {
  readonly state: AsyncState<ResolvedSite>
  /** The parts of the lookup that have landed so far, so a notice can name the ones still out */
  readonly parts: readonly SitePart[]
  lookup(request: PlaceRequest): void
  /** The last place asked for, asked for again */
  retry(): void
}

interface Turn {
  readonly request: PlaceRequest
  readonly turn: number
}

/**
 * The crop finder's lookup (`src/crops/useSiteLookup.ts`), keeping all of what `resolveSite`
 * answers: the rules need the weather and the measured years beside the site. Each lookup cancels
 * the one before it, and leaving the page cancels the last. `initial` is looked up on mount
 */
export const useResolvedSite = (initial: PlaceRequest): ResolvedLookup => {
  const [current, setCurrent] = useState<Turn>({ request: initial, turn: 0 })
  const [state, setState] = useState<AsyncState<ResolvedSite>>({ status: 'loading' })
  const [parts, setParts] = useState<readonly SitePart[]>([])

  useEffect(() => {
    const controller = new AbortController()
    const { location, label, countryCode } = current.request
    // every update below comes from a settled request, and an aborted one has been replaced
    void resolveSite(location, label, controller.signal, countryCode, (part) => {
      if (!controller.signal.aborted) setParts((landed) => [...landed, part])
    }).then(
      (resolved) => {
        if (!controller.signal.aborted) setState({ status: 'ready', value: resolved })
      },
      (cause: unknown) => {
        if (!controller.signal.aborted) setState({ status: 'error', message: messageOf(cause) })
      },
    )
    return () => controller.abort()
  }, [current])

  const lookup = useCallback((request: PlaceRequest): void => {
    setState({ status: 'loading' })
    setParts([])
    setCurrent((previous) => ({ request, turn: previous.turn + 1 }))
  }, [])

  const retry = useCallback((): void => lookup(current.request), [current, lookup])

  return { state, parts, lookup, retry }
}
