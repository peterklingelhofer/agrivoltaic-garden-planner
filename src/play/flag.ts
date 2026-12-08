/**
 * Whether a build carries the game's page at `/play/`, stated once.
 *
 * Off unless `VITE_GAME` is `on`, and nothing else turns it on: the page ships only in a build
 * somebody asked for by name, and a build without it holds none of its code and no link to it. A
 * leaf module with no imports, as `src/agent/flag.ts` is, because `vite.config.ts` evaluates the
 * rule in node and the e2e spec reads it too
 */
export interface GameEnv {
  readonly VITE_GAME?: string | undefined
}

export const gameEnabled = (env: GameEnv): boolean => env.VITE_GAME === 'on'
