import { create } from 'zustand'
import type { GameKey, GameScreen, GameView } from '../sim/rust-game'
import { readKept, writeKept } from './kept'
import { madeBy } from './tool'

/**
 * The page's sounds, made in WebAudio with no files: water from a can, a harvest's two plucked
 * notes, a planting's soft thud, one low chime at the day's end, and a dull tone where the rules
 * turn a key away. A browser lets a page make sound only after the player's first key or click, so
 * the context is made then, in `unlock`, and nothing plays before it. Decision 18 leaves a slot for
 * the owner's music: a track at `MUSIC_TRACK` loops quietly where he puts one, with a switch of its
 * own, and nothing shows where he hasn't
 */

export type Sound = 'water' | 'harvest' | 'plant' | 'day' | 'refused'

/** Whether the page makes sound: on unless this browser turned it off */
export const SOUND_KEY = 'agrivoltaic-garden-planner/game-sound'

export const readSound = (): boolean => readKept(SOUND_KEY) !== 'off'

export const writeSound = (on: boolean): void => writeKept(SOUND_KEY, on ? 'on' : 'off')

/** The owner's track, `public/game/music/track.mp3`, which stays out of git until he says */
export const MUSIC_TRACK = '/game/music/track.mp3'

/** The short sounds' loudness and the music's, as gains on full scale: design figures, set low */
const SOUNDS_GAIN = 0.12
const MUSIC_VOLUME = 0.2

/** The floor an exponential ramp falls to, since it can't reach zero */
const SILENT = 0.0001

interface SoundState {
  /** The page makes sound, kept in this browser. Off, the page is quiet, the music too */
  readonly on: boolean
  /** The owner's track is there, as the first gesture's probe found */
  readonly track: boolean
  /** The track plays while the page makes sound */
  readonly music: boolean
  setOn(on: boolean): void
  setMusic(music: boolean): void
}

/** Made on the player's first key or click, and null before it or where there's no WebAudio */
let context: AudioContext | null = null
/** One volume for the short sounds, between them and the speakers */
let output: GainNode | null = null
/** The owner's track, once the probe has found it */
let player: HTMLAudioElement | null = null
/** The player has pressed a key or clicked, so the page may make sound */
let unlocked = false
let probed = false

export const audioContext = (): AudioContext | null => context

/** The track plays while the page makes sound and the music is on, once a gesture has let it */
const keepMusic = (): void => {
  if (player === null) return
  const { on, music } = useSound.getState()
  if (!unlocked || !on || !music) {
    player.pause()
  } else if (player.paused) {
    // a browser that won't play yet is asked again on the next key or click
    player.play().catch(() => undefined)
  }
}

export const useSound = create<SoundState>()((set) => ({
  on: readSound(),
  track: false,
  music: true,
  setOn: (on) => {
    set({ on })
    writeSound(on)
    keepMusic()
  },
  setMusic: (music) => {
    set({ music })
    keepMusic()
  },
}))

/**
 * Whether an answer holds a track. The dev server and `vite preview` answer a path with no file
 * with the app's own page and a 200, so only audio counts
 */
export const holdsTrack = (answer: Pick<Response, 'ok' | 'headers'>): boolean =>
  answer.ok && (answer.headers.get('content-type') ?? '').startsWith('audio/')

/** Asks once whether the owner's track is there, and plays it where it is */
const probe = async (): Promise<void> => {
  const answer = await fetch(MUSIC_TRACK, { method: 'HEAD' }).catch(() => null)
  if (answer === null || !holdsTrack(answer)) return
  player = new Audio(MUSIC_TRACK)
  player.loop = true
  player.volume = MUSIC_VOLUME
  useSound.setState({ track: true })
  keepMusic()
}

/**
 * The page calls this on each of the player's keys and clicks. The first makes the context and
 * asks whether the owner's track is there. A later one wakes a context the browser held asleep and
 * starts music the browser wouldn't play yet
 */
export const unlock = (): void => {
  unlocked = true
  if (context === null && typeof AudioContext === 'function') context = new AudioContext()
  if (context?.state === 'suspended') context.resume().catch(() => undefined)
  keepMusic()
  if (probed) return
  probed = true
  void probe()
}

/** A sound's notes, scheduled from `at` on the context's clock into `out` */
type Voice = (audio: AudioContext, out: AudioNode, at: number) => void

/** How a note's loudness goes: up to `peak` over `attack` seconds, then away by `length` */
interface Shape {
  readonly attack: number
  readonly length: number
  readonly peak?: number
}

/** A note of one oscillator, at `hz` in the wave's `type` */
interface Note extends Shape {
  readonly type: OscillatorType
  readonly hz: number
}

const envelope = (
  audio: AudioContext,
  out: AudioNode,
  at: number,
  { attack, length, peak = 1 }: Shape,
): GainNode => {
  const gain = audio.createGain()
  gain.gain.setValueAtTime(SILENT, at)
  gain.gain.exponentialRampToValueAtTime(peak, at + attack)
  gain.gain.exponentialRampToValueAtTime(SILENT, at + length)
  gain.connect(out)
  return gain
}

const tone = (audio: AudioContext, out: AudioNode, at: number, note: Note): OscillatorNode => {
  const oscillator = audio.createOscillator()
  oscillator.type = note.type
  oscillator.frequency.setValueAtTime(note.hz, at)
  oscillator.connect(envelope(audio, out, at, note))
  oscillator.start(at)
  oscillator.stop(at + note.length)
  return oscillator
}

/** Each sound's notes. Pitches, lengths and shapes are design choices */
const VOICES: Readonly<Record<Sound, Voice>> = {
  // a burst of noise through a band-pass, water leaving a can
  water: (audio, out, at) => {
    const length = 0.4
    const noise = audio.createBuffer(1, Math.ceil(audio.sampleRate * length), audio.sampleRate)
    const samples = noise.getChannelData(0)
    for (let index = 0; index < samples.length; index += 1) samples[index] = Math.random() * 2 - 1
    const source = audio.createBufferSource()
    source.buffer = noise
    const filter = audio.createBiquadFilter()
    filter.type = 'bandpass'
    filter.frequency.setValueAtTime(1_800, at)
    filter.Q.setValueAtTime(0.7, at)
    source.connect(filter)
    filter.connect(envelope(audio, out, at, { attack: 0.04, length, peak: 0.8 }))
    source.start(at)
    source.stop(at + length)
  },
  // two plucked notes a fifth apart, C5 then G5
  harvest: (audio, out, at) => {
    tone(audio, out, at, { type: 'triangle', hz: 523.25, attack: 0.005, length: 0.35 })
    tone(audio, out, at + 0.11, { type: 'triangle', hz: 783.99, attack: 0.005, length: 0.45 })
  },
  // a soft low thud, a sine falling from 120 Hz to 50 Hz
  plant: (audio, out, at) => {
    const thud = tone(audio, out, at, { type: 'sine', hz: 120, attack: 0.008, length: 0.25 })
    thud.frequency.exponentialRampToValueAtTime(50, at + 0.2)
  },
  // one low chime: G3, its octave, and a bell's partial at 2.76 times it
  day: (audio, out, at) => {
    tone(audio, out, at, { type: 'sine', hz: 196, attack: 0.01, length: 1.8 })
    tone(audio, out, at, { type: 'sine', hz: 392, attack: 0.01, length: 1.2, peak: 0.3 })
    tone(audio, out, at, { type: 'sine', hz: 196 * 2.76, attack: 0.01, length: 0.8, peak: 0.15 })
  },
  // a short dull tone, a low square wave with its edges filtered off
  refused: (audio, out, at) => {
    const filter = audio.createBiquadFilter()
    filter.type = 'lowpass'
    filter.frequency.setValueAtTime(500, at)
    filter.connect(out)
    tone(audio, filter, at, { type: 'square', hz: 110, attack: 0.01, length: 0.16, peak: 0.6 })
  },
}

/** The short sounds' one volume, between them and the speakers, made with the first of them */
const outputOf = (audio: AudioContext): GainNode => {
  if (output !== null) return output
  output = audio.createGain()
  output.gain.value = SOUNDS_GAIN
  output.connect(audio.destination)
  return output
}

/**
 * A sound now, where the page makes sound and the player's first key or click has let it. A
 * context the browser holds asleep plays nothing, so no sounds wait in it to play at once
 */
export const play = (sound: Sound): void => {
  if (context === null || context.state !== 'running' || !useSound.getState().on) return
  VOICES[sound](context, outputOf(context), context.currentTime)
}

/** What of the views before and after a key its sound is read from */
type Heard = Pick<GameView, 'season' | 'day' | 'events'> & {
  readonly screen: Pick<GameScreen, 'message' | 'new_garden'>
}

/**
 * The sound a key makes: the dull tone where the rules turned it away and said why (N's warning
 * before a new garden isn't that), the chime where Space ended a day or a season, and otherwise
 * the sound of what its verb made, water, a harvest or a crop sown in the bed. A morning's own
 * events, its window-close picks and the plan's sowings among them, make no sound of their own:
 * days have gone by
 */
export const soundOf = (key: GameKey, before: Heard, after: Heard): Sound | null => {
  if (after.screen.message !== null && !after.screen.new_garden) return 'refused'
  if (key === 'Space') {
    return after.day === before.day && after.season === before.season ? null : 'day'
  }
  const made = madeBy(before, after)
  if (made.some((event) => event.kind === 'watered')) return 'water'
  if (made.some((event) => event.kind === 'ended' && event.outcome === 'harvested')) {
    return 'harvest'
  }
  if (made.some((event) => event.kind === 'sown' && !event.indoors)) return 'plant'
  return null
}
