/**
 * Where a line of the rules' may break on the page, which lays its lines out in a box of its own
 * width where the Bevy shell wraps them to its columns
 */

/**
 * Where the shell's `wrap` lets one of its lines break, kept in the text for the page to wrap at:
 * a figure stays on its line with the word before it, and with each word after it that follows a
 * figure, as in "Apr 9", "Bed 3" and "high 3 °C". The words that stay together are joined by
 * no-break spaces
 */
export const keepFigures = (text: string): string => {
  const runs: string[] = []
  for (const word of text.split(' ')) {
    if (word === '') continue
    const last = runs.at(-1)
    if (last !== undefined && (/^\d/.test(word) || /\d$/.test(last))) {
      runs[runs.length - 1] = `${last}\u00a0${word}`
    } else {
      runs.push(word)
    }
  }
  return runs.join(' ')
}
