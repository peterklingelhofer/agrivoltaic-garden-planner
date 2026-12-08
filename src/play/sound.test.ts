import { afterAll, beforeEach, describe, expect, it, mock } from 'bun:test'
import type { GameEvent } from '../sim/rust-game'
import {
  audioContext,
  holdsTrack,
  MUSIC_TRACK,
  play,
  readSound,
  SOUND_KEY,
  soundOf,
  unlock,
  useSound,
} from './sound'

/** The notes the page's sounds started, by the kind of node that played each */
const notes: string[] = []

const param = () => ({
  value: 0,
  setValueAtTime: () => undefined,
  exponentialRampToValueAtTime: () => undefined,
})

const node = (kind: string) => ({
  type: '',
  buffer: null,
  frequency: param(),
  gain: param(),
  Q: param(),
  connect: <Next>(next: Next): Next => next,
  start: () => notes.push(kind),
  stop: () => undefined,
})

/** WebAudio, as far as the page's sounds reach into it */
class FakeContext {
  static made = 0
  readonly state = 'running'
  readonly currentTime = 0
  readonly sampleRate = 8_000
  readonly destination = node('speakers')
  constructor() {
    FakeContext.made += 1
  }
  resume = async () => undefined
  createGain = () => node('gain')
  createOscillator = () => node('oscillator')
  createBiquadFilter = () => node('filter')
  createBufferSource = () => node('noise')
  createBuffer = (channels: number, length: number) => ({
    numberOfChannels: channels,
    getChannelData: () => new Float32Array(length),
  })
}

/** The page's player for the owner's track */
let track: FakeTrack | null = null

class FakeTrack {
  readonly src: string
  loop = false
  volume = 1
  paused = true
  constructor(src: string) {
    this.src = src
    track = this
  }
  play = async () => {
    this.paused = false
  }
  pause = () => {
    this.paused = true
  }
}

const realFetch = globalThis.fetch
const realAudio = globalThis.Audio

afterAll(() => {
  Reflect.deleteProperty(globalThis, 'AudioContext')
  globalThis.Audio = realAudio
  globalThis.fetch = realFetch
})

describe('the sound switch', () => {
  beforeEach(() => globalThis.localStorage.clear())

  it('is on until this browser turns it off, and keeps what it was set to', () => {
    expect(readSound()).toBe(true)
    useSound.getState().setOn(false)
    expect(useSound.getState().on).toBe(false)
    expect(globalThis.localStorage.getItem(SOUND_KEY)).toBe('off')
    expect(readSound()).toBe(false)
    useSound.getState().setOn(true)
    expect(globalThis.localStorage.getItem(SOUND_KEY)).toBe('on')
    expect(readSound()).toBe(true)
  })
})

describe("the page's sounds", () => {
  it("make nothing before the player's first key or click, and play after it", async () => {
    globalThis.AudioContext = FakeContext as never
    globalThis.Audio = FakeTrack as never
    const probe = mock(
      async () => new Response(null, { headers: { 'content-type': 'audio/mpeg' } }),
    )
    globalThis.fetch = probe as never

    // before a gesture: no context, no sound, and no question about the owner's track
    expect(audioContext()).toBeNull()
    play('water')
    expect(FakeContext.made).toBe(0)
    expect(notes).toEqual([])
    expect(probe).not.toHaveBeenCalled()

    unlock()
    expect(audioContext()).toBeInstanceOf(FakeContext)
    for (const sound of ['water', 'harvest', 'plant', 'day', 'refused'] as const) play(sound)
    expect(notes).toEqual([
      'noise',
      'oscillator',
      'oscillator',
      'oscillator',
      'oscillator',
      'oscillator',
      'oscillator',
      'oscillator',
    ])

    // the track the probe found loops quietly, and the switches stop it
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(probe).toHaveBeenCalledTimes(1)
    expect(probe).toHaveBeenCalledWith(MUSIC_TRACK, { method: 'HEAD' })
    expect(useSound.getState().track).toBe(true)
    expect(track).toMatchObject({ src: MUSIC_TRACK, loop: true, paused: false })
    expect(track?.volume).toBeLessThan(0.5)
    useSound.getState().setMusic(false)
    expect(track?.paused).toBe(true)
    useSound.getState().setMusic(true)
    expect(track?.paused).toBe(false)

    // turned off, the page is quiet, the music too
    useSound.getState().setOn(false)
    play('harvest')
    expect(notes).toHaveLength(8)
    expect(track?.paused).toBe(true)
    useSound.getState().setOn(true)
    expect(track?.paused).toBe(false)

    // a later gesture makes no second context and asks about the track no more
    unlock()
    expect(FakeContext.made).toBe(1)
    expect(probe).toHaveBeenCalledTimes(1)
  })

  it("counts only audio as the owner's track, since the dev server answers a missing file with the page", () => {
    const answer = (status: number, type: string) =>
      new Response(null, { status, headers: { 'content-type': type } })
    expect(holdsTrack(answer(200, 'audio/mpeg'))).toBe(true)
    expect(holdsTrack(answer(200, 'text/html'))).toBe(false)
    expect(holdsTrack(answer(404, 'audio/mpeg'))).toBe(false)
  })
})

/** A morning as a sound reads it: its day, the last verb's events, and why a key did nothing */
const morning = (
  day: number,
  events: readonly GameEvent[] = [],
  message: string | null = null,
  season = 1,
) => ({ season, day, events, screen: { message, new_garden: false } })

describe('the sound a key makes', () => {
  const watered: GameEvent = { kind: 'watered', bed: 0, mm: 12 }
  const harvest: GameEvent = {
    kind: 'ended',
    bed: 0,
    planting: 'bed-1-kale-1',
    crop_id: 'kale',
    outcome: 'harvested',
    realized: 0.8,
    stars: 2,
    kg: null,
    words: '80% of full yield',
    explanation: 'about 80% of full yield',
  }
  const sown = (indoors: boolean): GameEvent => ({
    kind: 'sown',
    bed: 0,
    planting: 'bed-1-kale-2',
    indoors,
  })

  it('is the sound of what its verb made, and nothing for a key that sent none', () => {
    expect(soundOf('W', morning(100), morning(100, [watered]))).toBe('water')
    expect(soundOf('H', morning(100, [watered]), morning(100, [harvest]))).toBe('harvest')
    expect(soundOf('1', morning(100), morning(100, [sown(false)]))).toBe('plant')
    // a crop started under cover goes into no bed yet
    expect(soundOf('1', morning(100), morning(100, [sown(true)]))).toBeNull()
    // a digit after W hands W's events back again
    expect(soundOf('2', morning(100, [watered]), morning(100, [watered]))).toBeNull()
  })

  it('is the dull tone where the rules turned the key away, and not for N twice', () => {
    expect(soundOf('H', morning(100), morning(100, [], 'Bed 1 has nothing growing in it'))).toBe(
      'refused',
    )
    expect(
      soundOf('W', morning(100), morning(100, [], 'No bed is chosen. 1 to 6 chooses one')),
    ).toBe('refused')
    const warned = {
      ...morning(1),
      screen: { message: 'N again starts a new garden', new_garden: true },
    }
    expect(soundOf('N', morning(1), warned)).toBeNull()
  })

  it("is the chime at the day's end and the season's, whatever the morning brought", () => {
    expect(soundOf('Space', morning(100), morning(101))).toBe('day')
    expect(soundOf('Space', morning(100), morning(108, [harvest, sown(false)]))).toBe('day')
    expect(soundOf('Space', morning(300), morning(1, [], null, 2))).toBe('day')
  })
})
