export type VoicePhase = 'idle' | 'generating' | 'playing' | 'paused'

export type VoiceRun = {
  phase: VoicePhase
  /** Progress while generating, 0–100; -1 when the provider reports none */
  percent: number
  /** Length of the playback in seconds (already divided by the speed) */
  duration: number
  /** Generating: when it started. Playing: the moment (ms) position 0 was at, shifted by pauses */
  startMs: number
  /** When it was paused (ms), else 0 */
  pausedMs: number
  /** Last tick (ms), so the bar redraws the time */
  nowMs: number
  /** answer, selection, sample */
  what: string
  /** new, cache, excerpt */
  source: string
  cost: string
  unit: string
  /** The player process, so pause and stop only touch this session's audio */
  pid: string
}

export type VoiceProvider = { id: string; name: string; needs_key: boolean; has_key: boolean; key_command: string }

export type VoiceChoice = { id: string; name: string; info: string }

export type VoiceSettings = {
  loaded: boolean
  /** The engine could not be asked (e.g. no python3) */
  failed: boolean
  language: string
  provider: string
  providers: VoiceProvider[]
  speed: number
  speeds: number[]
  voice: string
  model: string
  voices: VoiceChoice[]
  note: string
  /** How code blocks are read: skip, short or all */
  code: string
}

export type VoiceAccount = {
  provider: string
  name: string
  unit: string
  today: number
  left: number
  minutes: number
  free: boolean
  missing: string
}

declare module 'claude-code' {
  interface PluginState {
    'voice-mod': {
      autoRead: boolean
      readOnSelect: boolean
      lastAnswer: string
      run: VoiceRun
      settings: VoiceSettings
      account: VoiceAccount
    }
  }
}
