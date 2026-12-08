import { describe, expect, it } from 'bun:test'
import { keyOf } from './keys'

describe("the game's keys, as the rules name them", () => {
  it('reads the digits by their place and the letters by what they say', () => {
    const at = (key: string, code: string, held: Partial<KeyboardEvent> = {}) =>
      keyOf({ key, code, altKey: false, ctrlKey: false, metaKey: false, ...held })
    expect(at('1', 'Digit1')).toBe('1')
    // a layout whose top row types "&" unshifted still chooses bed 1
    expect(at('&', 'Digit1')).toBe('1')
    expect(at('End', 'Numpad1')).toBe('1')
    expect(at('w', 'KeyW')).toBe('W')
    expect(at('W', 'KeyW')).toBe('W')
    expect(at('i', 'KeyI')).toBe('I')
    expect(at('b', 'KeyB')).toBe('B')
    expect(at(' ', 'Space')).toBe('Space')
    expect(at('Enter', 'NumpadEnter')).toBe('Enter')
    expect(at('Escape', 'Escape')).toBe('Escape')
    expect(at('ArrowLeft', 'ArrowLeft')).toBe('Left')
    expect(at('ArrowRight', 'ArrowRight')).toBe('Right')
    expect(at('ArrowUp', 'ArrowUp')).toBe('Up')
    expect(at('ArrowDown', 'ArrowDown')).toBe('Down')
    expect(at('x', 'KeyX')).toBeNull()
    expect(at('0', 'Digit0')).toBeNull()
    expect(at('Tab', 'Tab')).toBeNull()
    // the browser's own shortcuts keep their keys
    expect(at('r', 'KeyR', { metaKey: true })).toBeNull()
    expect(at('w', 'KeyW', { ctrlKey: true })).toBeNull()
  })
})
