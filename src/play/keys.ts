/**
 * The game's keys: a key press as the name the rules give the key (`rules::screen::Key`), which
 * the page hands to them with `gamePress`. What a key does, and the screen it changes, are the
 * rules'
 */
import type { GameKey } from '../sim/rust-game'

/** The letters the game reads, as `KeyboardEvent.key` gives them unshifted */
const LETTERS: ReadonlyMap<string, GameKey> = new Map([
  ['p', 'P'],
  ['w', 'W'],
  ['h', 'H'],
  ['d', 'D'],
  ['i', 'I'],
  ['b', 'B'],
  ['g', 'G'],
  ['n', 'N'],
])

/** The named keys the game reads, as `KeyboardEvent.key` names them */
const NAMED: ReadonlyMap<string, GameKey> = new Map([
  [' ', 'Space'],
  ['Enter', 'Enter'],
  ['Escape', 'Escape'],
  ['ArrowLeft', 'Left'],
  ['ArrowRight', 'Right'],
  ['ArrowUp', 'Up'],
  ['ArrowDown', 'Down'],
])

/**
 * The rules' name for a key press, or null for a key the game doesn't read or one held with a
 * modifier. The digits are the top row's and the keypad's, by the key's place on the keyboard, as
 * the Bevy shell reads them. The letters are by what the key says, so the legend's W is the key
 * marked W on any layout
 */
export const keyOf = (
  event: Pick<KeyboardEvent, 'key' | 'code' | 'altKey' | 'ctrlKey' | 'metaKey'>,
): GameKey | null => {
  // the browser's and the system's shortcuts keep their keys
  if (event.altKey || event.ctrlKey || event.metaKey) return null
  const digit = /^(?:Digit|Numpad)([1-9])$/.exec(event.code)?.[1]
  if (digit !== undefined) return digit as GameKey
  return NAMED.get(event.key) ?? LETTERS.get(event.key.toLowerCase()) ?? null
}
