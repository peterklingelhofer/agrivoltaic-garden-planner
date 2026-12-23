import { runSimulation } from '../pipeline'
import { rasterTransferables } from '../raster'
import type { SimRequest, SimResponse } from './protocol'

export interface SimWorkerScope {
  addEventListener(type: 'message', listener: (event: MessageEvent<SimRequest>) => void): void
  postMessage(message: SimResponse, transfer: Transferable[]): void
}

// the page runs every selector on its store for each report, so they go out at most this often
const PROGRESS_INTERVAL_MS = 100

// the runs in progress, so a cancel that names a finished run leaves nothing behind
const running = new Map<number, AbortController>()

export const handleSimRequest = async (
  request: SimRequest,
  post: (response: SimResponse, transfer: readonly ArrayBufferLike[]) => void,
): Promise<void> => {
  if (request.type === 'cancel') {
    running.get(request.id)?.abort()
    return
  }
  const run = new AbortController()
  running.set(request.id, run)
  let postedAt = Number.NEGATIVE_INFINITY
  try {
    const result = await runSimulation(
      request.site,
      request.plot,
      request.weather,
      request.options,
      (progress) => {
        // the throw ends the bake of a canceled run at its next batch
        run.signal.throwIfAborted()
        const now = performance.now()
        if (now - postedAt < PROGRESS_INTERVAL_MS) return
        postedAt = now
        post({ type: 'progress', id: request.id, progress }, [])
      },
    )
    if (run.signal.aborted) return
    post(
      { type: 'done', id: request.id, cacheKey: request.cacheKey, result },
      rasterTransferables(result.raster),
    )
  } catch (error) {
    if (run.signal.aborted) return
    post(
      {
        type: 'error',
        id: request.id,
        message: error instanceof Error ? error.message : String(error),
      },
      [],
    )
  } finally {
    running.delete(request.id)
  }
}

export const registerSimWorker = (scope: SimWorkerScope): void => {
  scope.addEventListener('message', (event) => {
    void handleSimRequest(event.data, (response, transfer) => {
      scope.postMessage(response, transfer as Transferable[])
    })
  })
}
