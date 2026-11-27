import { atom, read, update } from 'claude-code'
import type { EngineInterface, Register, Timer } from 'claude-code'

import type { VoiceAccount, VoiceRun, VoiceSettings } from '../types'

// The speech engine (bin/voice-mod) generates, caches, plays and stores the settings.
// This module draws the bar above the prompt and the settings window, and drives the engine.

const SETTINGS_PANE = 'voice-mod-settings'

const IDLE: VoiceRun = {
  phase: 'idle', percent: 0, duration: 0, startMs: 0, pausedMs: 0, nowMs: 0,
  what: '', source: '', cost: '', unit: '', pid: '',
}
const NO_SETTINGS: VoiceSettings = {
  loaded: false, failed: false, language: 'en', provider: '', providers: [], speed: 1, speeds: [], voice: '',
  model: '', voices: [], note: '', code: 'short',
}
const NO_ACCOUNT: VoiceAccount = {
  provider: '', name: '', unit: '', today: 0, left: -1, minutes: -1, free: false, missing: '',
}

const autoRead = atom({ plugin: 'voice-mod', key: 'autoRead' } as const, false)
const readOnSelect = atom({ plugin: 'voice-mod', key: 'readOnSelect' } as const, false)
const lastAnswer = atom({ plugin: 'voice-mod', key: 'lastAnswer' } as const, '')
const run = atom({ plugin: 'voice-mod', key: 'run' } as const, IDLE)
const settings = atom({ plugin: 'voice-mod', key: 'settings' } as const, NO_SETTINGS)
const account = atom({ plugin: 'voice-mod', key: 'account' } as const, NO_ACCOUNT)

// ---------- texts ----------

const EN = {
  read: '▶ Read aloud',
  stop: '■ Stop',
  pause: '⏸ Pause',
  resume: '▶ Resume',
  generating: (what: string, progress: string) => `⏳ Generating ${what} … ${progress} (0 cancels)`,
  playing: 'Playing',
  paused: 'Paused',
  answer: 'answer',
  selection: 'selection',
  sample: 'sample',
  fromCache: 'from cache',
  excerpt: 'excerpt from cache',
  newCost: (n: string, unit: string) => `new, ${n} ${unit}`,
  newFree: 'new, free',
  select: (on: boolean) => `Select: ${on ? 'on' : 'off'}`,
  auto: (on: boolean) => `Auto: ${on ? 'on' : 'off'}`,
  settings: '⚙ Settings',
  today: 'today',
  left: 'left',
  minutes: 'min',
  free: 'free',
  noPermission: 'balance needs the key permission “User: read”',
  units: { credits: 'credits', chars: 'chars' } as Record<string, string>,
  busy: 'Something is already being generated.',
  cancelled: 'Cancelled. The audio is cached, playing it later is free.',
  paneTitle: 'Voice Mod · Settings',
  loading: 'Loading settings …',
  failed: 'The speech engine did not answer. A firewall may be blocking voice-mod; details are in its log (voice-mod cache folder).',
  provider: 'Provider',
  noKey: ' (no key)',
  keyHint: (cmd: string) => `No key yet. Copy your key, close this window (Esc) and type into the prompt:  ${cmd}`,
  speed: 'Speed',
  slower: '− slower',
  faster: '+ faster',
  voice: 'Voice',
  noVoices: 'No voices found.',
  playSample: '▶ Play sample',
  code: 'Code blocks',
  codeModes: { skip: 'skip', short: 'short ones (commands)', all: 'read all' } as Record<string, string>,
  model: 'Model',
  escCloses: 'Esc closes',
  commandHelp: 'Voice Mod: read aloud (pause, resume, stop, auto, select, settings)',
  stopped: 'Stopped.',
  pausedNow: 'Paused.',
  resumedNow: 'Resumed.',
  autoState: (on: boolean) => `Auto read ${on ? 'on' : 'off'}.`,
  selectState: (on: boolean) => `Read on select ${on ? 'on' : 'off'}.`,
  settingsOpened: 'Settings opened.',
  started: 'Reading aloud.',
}

const DE: typeof EN = {
  read: '▶ Vorlesen',
  stop: '■ Stop',
  pause: '⏸ Pause',
  resume: '▶ Weiter',
  generating: (what, progress) => `⏳ Erzeuge ${what} … ${progress} (0 bricht ab)`,
  playing: 'Spielt',
  paused: 'Pausiert',
  answer: 'Antwort',
  selection: 'Markierung',
  sample: 'Hörprobe',
  fromCache: 'aus Speicher',
  excerpt: 'Ausschnitt aus Speicher',
  newCost: (n, unit) => `neu, ${n} ${unit}`,
  newFree: 'neu, kostenlos',
  select: on => `Markieren: ${on ? 'an' : 'aus'}`,
  auto: on => `Auto: ${on ? 'an' : 'aus'}`,
  settings: '⚙ Einstellungen',
  today: 'heute',
  left: 'übrig',
  minutes: 'Min',
  free: 'kostenlos',
  noPermission: 'Rest braucht Key-Recht „User: Read“',
  units: { credits: 'Credits', chars: 'Zeichen' },
  busy: 'Es wird gerade schon etwas erzeugt.',
  cancelled: 'Abgebrochen. Das Audio ist gespeichert, später abspielen kostet nichts.',
  paneTitle: 'Voice Mod · Einstellungen',
  loading: 'Lade Einstellungen …',
  failed: 'Der Vorlese-Motor antwortet nicht. Evtl. blockiert eine Firewall voice-mod; Details im Log (Cache-Ordner von voice-mod).',
  provider: 'Anbieter',
  noKey: ' (kein Key)',
  keyHint: cmd => `Noch kein Key. Key kopieren, Fenster schließen (Esc) und ins Eingabefeld tippen:  ${cmd}`,
  speed: 'Tempo',
  slower: '− langsamer',
  faster: '+ schneller',
  voice: 'Stimme',
  noVoices: 'Keine Stimmen gefunden.',
  playSample: '▶ Hörprobe',
  code: 'Codeblöcke',
  codeModes: { skip: 'überspringen', short: 'nur kurze (Befehle)', all: 'alle vorlesen' },
  model: 'Modell',
  escCloses: 'Esc schließt',
  commandHelp: 'Voice Mod: vorlesen (pause, resume, stop, auto, select, settings)',
  stopped: 'Gestoppt.',
  pausedNow: 'Pausiert.',
  resumedNow: 'Weiter.',
  autoState: on => `Auto-Vorlesen ${on ? 'an' : 'aus'}.`,
  selectState: on => `Markieren liest vor: ${on ? 'an' : 'aus'}.`,
  settingsOpened: 'Einstellungen geöffnet.',
  started: 'Lese vor.',
}

async function texts($: EngineInterface): Promise<typeof EN> {
  return (await read($, settings)).language === 'de' ? DE : EN
}

// ---------- module state ----------

// Set before the first await: a second press cannot slip through.
let busy = false
// The generation this session is waiting for; lines of an older, cancelled one are ignored.
let currentRun = ''
let runCounter = 0
// The selection last read, by a key press or by the watcher, so it is not read twice.
let handledSelection = ''
// A session without a person (claude -p, SDK) never speaks.
let interactive = true
let clock: Timer | undefined
let selectionWatch: Timer | undefined
let enginePath = ''

// ---------- helpers ----------

function mmss(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds))
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}

function grouped(n: number, separator: string): string {
  return String(Math.round(n)).replace(/\B(?=(\d{3})+(?!\d))/g, separator)
}

function speedLabel(x: number, decimal: string): string {
  const r = Math.round(x * 100) / 100
  return `${Number.isInteger(r) ? r.toFixed(1) : String(r)}×`.replace('.', decimal)
}

async function engine($: EngineInterface): Promise<string> {
  if (!enginePath) {
    try {
      const env = await $.process.hookEnv()
      const root = env.CLAUDE_PLUGIN_ROOT ?? ''
      const windows = /^[A-Za-z]:[\\/]/.test(root) || root.includes('\\')
      enginePath = !root ? 'voice-mod' : windows ? `${root}\\bin\\voice-mod.exe` : `${root}/bin/voice-mod`
    } catch {
      enginePath = 'voice-mod'
    }
  }
  return enginePath
}

/** Runs the engine once and returns its last output line. */
async function call($: EngineInterface, args: string[]): Promise<string> {
  try {
    const r = await $.process.run([await engine($), '--machine', ...args], { timeoutMs: 15_000 })
    const lines = (r.stdout || r.stderr).trim().split('\n')
    return lines[lines.length - 1] ?? ''
  } catch (err) {
    $.ui.toast(`Voice Mod: ${String(err)}`)
    return ''
  }
}

async function callJson($: EngineInterface, args: string[]): Promise<unknown> {
  try {
    const r = await $.process.run([await engine($), ...args], { timeoutMs: 30_000 })
    return r.exitCode === 0 ? JSON.parse(r.stdout) : undefined
  } catch {
    return undefined
  }
}

// ---------- clock for the time display ----------

function stopClock() {
  clock?.cancel()
  clock = undefined
}

function startClock($: EngineInterface) {
  stopClock()
  clock = $.clock.every(1000, () => {
    void (async () => {
      const r = await read($, run)
      const nowMs = await $.clock.now()
      if (r.phase === 'idle') {
        stopClock()
      } else if (r.phase === 'playing' && (nowMs - r.startMs) / 1000 >= r.duration + 0.5) {
        stopClock()
        // only end the clip this tick looked at, not one that started meanwhile
        await update($, run, x => (x.phase === 'playing' && x.startMs === r.startMs ? IDLE : x))
      } else if (r.phase !== 'paused') {
        await update($, run, x => ({ ...x, nowMs }))
      }
    })()
  })
}

// ---------- account & settings ----------

async function loadAccount($: EngineInterface) {
  const a = (await callJson($, ['--account'])) as VoiceAccount | undefined
  if (a) await update($, account, () => a)
}

async function loadSettings($: EngineInterface) {
  const s = (await callJson($, ['--settings'])) as Omit<VoiceSettings, 'loaded' | 'failed'> | undefined
  if (s) {
    await update($, settings, () => ({ ...s, loaded: true, failed: false }))
  } else {
    await update($, settings, x => ({ ...x, loaded: true, failed: true }))
  }
}

async function setOption($: EngineInterface, pair: string) {
  const line = await call($, ['--set', pair])
  if (line.startsWith('ERROR')) $.ui.toast(`Voice Mod: ${line.slice(6)}`)
  await loadSettings($)
  if (pair.startsWith('provider=')) await loadAccount($)
}

async function stepSpeed($: EngineInterface, direction: number) {
  const s = await read($, settings)
  const speeds = s.speeds.length ? s.speeds : [1]
  let i = speeds.findIndex(x => Math.abs(x - s.speed) < 0.01)
  if (i < 0) i = Math.max(0, speeds.indexOf(1))
  const next = speeds[Math.min(speeds.length - 1, Math.max(0, i + direction))] ?? 1
  await setOption($, `speed=${next}`)
}

async function openSettings($: EngineInterface) {
  const tx = await texts($)
  await $.ui.open({ id: SETTINGS_PANE, title: tx.paneTitle, focus: true, closeOnEscape: true, rows: 18 })
  await loadSettings($)
}

function accountLine(a: VoiceAccount, tx: typeof EN, separator: string): string {
  if (!a.provider) return ''
  if (a.free) return `${a.name} · ${tx.free}`
  const unit = tx.units[a.unit] ?? a.unit
  const today = `${a.name} · ${tx.today} ${grouped(a.today, separator)} ${unit}`
  if (a.left >= 0) {
    return `${today} · ${tx.left} ${grouped(a.left, separator)} ${unit} ≈ ${grouped(a.minutes, separator)} ${tx.minutes}`
  }
  return a.missing === 'permission' ? `${today} · ${tx.noPermission}` : today
}

// ---------- reading ----------

async function onLine($: EngineInterface, line: string) {
  const [word, ...rest] = line.trim().split(' ')
  if (word === 'PROGRESS') {
    const percent = Number(rest[0])
    await update($, run, r => ({ ...r, phase: 'generating' as const, percent: Number.isFinite(percent) ? percent : -1 }))
  } else if (word === 'PLAYING') {
    const nowMs = await $.clock.now()
    const cost = rest[2] ?? '0'
    await update($, run, r => ({
      ...r, phase: 'playing' as const, duration: Number(rest[0]) || 0, startMs: nowMs, pausedMs: 0, nowMs,
      source: rest[1] ?? '', cost, unit: rest[3] ?? '', pid: rest[4] ?? '',
    }))
    startClock($)
    if (rest[1] === 'new' && Number(cost) > 0) {
      await update($, account, a => ({
        ...a,
        today: a.today + Number(cost),
        left: a.left >= 0 ? Math.max(0, a.left - Number(cost)) : a.left,
      }))
      void loadAccount($)
    }
  } else if (word === 'BUSY') {
    $.ui.toast(`Voice Mod: ${(await texts($)).busy}`)
  } else if (word === 'ERROR') {
    $.ui.toast(`Voice Mod: ${rest.join(' ')}`)
  }
}

type EngineStream = ReturnType<EngineInterface['process']['spawn']>

async function speak($: EngineInterface, text: string, args: string[], what: string) {
  const nowMs = await $.clock.now()
  runCounter += 1
  const token = `r${nowMs}x${runCounter}`
  currentRun = token
  await update($, run, () => ({ ...IDLE, phase: 'generating' as const, what, startMs: nowMs, nowMs }))
  startClock($)
  let pending = ''
  let failure = ''
  try {
    const stream = $.process.spawn({ argv: [await engine($), '--machine', `--run=${token}`, ...args], input: text })
    for (;;) {
      const step = await stream.next()
      if (step.done) break
      const piece = step.value
      if (piece.stream === 'stderr') {
        failure += piece.text
        if (currentRun !== token) {
          void finishCancelled($, stream, pending)
          return
        }
        continue
      }
      pending += piece.text
      let i = pending.indexOf('\n')
      while (i >= 0) {
        if (currentRun !== token) {
          // cancelled: let the engine finish so the audio is cached (and paid only once), never play it
          void finishCancelled($, stream, pending)
          return
        }
        await onLine($, pending.slice(0, i))
        pending = pending.slice(i + 1)
        i = pending.indexOf('\n')
      }
    }
    if (pending.trim() && currentRun === token) await onLine($, pending)
  } catch (err) {
    failure = String(err)
  }
  if (currentRun === token && (await read($, run)).phase === 'generating') {
    if (failure.trim()) $.ui.toast(`Voice Mod: ${failure.trim().split('\n').pop()}`)
    await update($, run, () => IDLE)
  }
}

/** Reads a cancelled engine to its end; if it still started playing, stops exactly that player. */
async function finishCancelled($: EngineInterface, stream: EngineStream, pending: string) {
  let rest = pending
  try {
    for (;;) {
      const step = await stream.next()
      if (step.done) break
      if (step.value.stream === 'stdout') rest += step.value.text
    }
  } catch {
    // the engine ended
  }
  for (const line of rest.split('\n')) {
    const parts = line.trim().split(' ')
    if (parts[0] === 'PLAYING' && parts[5]) await call($, ['--stop', `--pid=${parts[5]}`])
  }
}

async function cancelGeneration($: EngineInterface) {
  const token = currentRun
  currentRun = ''
  stopClock()
  await update($, run, () => IDLE)
  if (token) await call($, [`--cancel=${token}`])
  $.ui.toast(`Voice Mod: ${(await texts($)).cancelled}`)
}

async function stopPlayback($: EngineInterface) {
  const r = await read($, run)
  stopClock()
  if (r.pid) await call($, ['--stop', `--pid=${r.pid}`])
  await update($, run, () => IDLE)
}

async function pause($: EngineInterface) {
  const r = await read($, run)
  if (r.phase !== 'playing') return
  const nowMs = await $.clock.now()
  if ((await call($, ['--pause', `--pid=${r.pid}`])) === 'PAUSED') {
    await update($, run, x => ({ ...x, phase: 'paused' as const, pausedMs: nowMs, nowMs }))
  } else {
    await update($, run, () => IDLE) // another session took over the speaker
  }
}

async function resume($: EngineInterface) {
  const r = await read($, run)
  if (r.phase !== 'paused') return
  const nowMs = await $.clock.now()
  if ((await call($, ['--resume', `--pid=${r.pid}`])) === 'RESUMED') {
    await update($, run, x => ({
      ...x, phase: 'playing' as const, startMs: x.startMs + (nowMs - x.pausedMs), pausedMs: 0, nowMs,
    }))
    startClock($)
  } else {
    await update($, run, () => IDLE)
  }
}

async function togglePause($: EngineInterface) {
  if ((await read($, run)).phase === 'paused') await resume($)
  else await pause($)
}

/** The main button: cancel a generation, stop what plays, else read the selection or the last answer. */
async function pressRead($: EngineInterface) {
  if (busy) {
    // a press is being handled, or this session is generating: only a generation can be cancelled
    if ((await read($, run)).phase === 'generating') await cancelGeneration($)
    return
  }
  busy = true
  try {
    const tx = await texts($)
    const r = await read($, run)
    if (r.phase === 'generating') {
      await cancelGeneration($)
      return
    }
    if (r.phase === 'playing' || r.phase === 'paused') {
      await stopPlayback($)
      return
    }
    const selected = (await $.ui.selection())?.text ?? ''
    if (selected.trim()) {
      handledSelection = selected
      await speak($, selected, ['--selection', '--origin=selection'], tx.selection)
      return
    }
    const answer = await read($, lastAnswer)
    if (answer.trim()) {
      await speak($, answer, ['--origin=answer'], tx.answer)
    } else {
      const { transcriptPath } = await $.session.info()
      await speak($, '', ['--last', `--transcript=${transcriptPath}`, '--origin=answer'], tx.answer)
    }
  } finally {
    busy = false
  }
}

async function playSample($: EngineInterface) {
  if (busy) return
  busy = true
  try {
    await speak($, '', ['--sample', '--origin=sample'], (await texts($)).sample)
  } finally {
    busy = false
  }
}

/** Read on select: watch the selection and read it once it has been still for a moment. */
function watchSelection($: EngineInterface) {
  selectionWatch?.cancel()
  let first = true
  let seen = ''
  let changedAt = 0
  selectionWatch = $.clock.every(700, () => {
    void (async () => {
      if (!(await read($, readOnSelect)) && !first) return
      const current = (await $.ui.selection())?.text ?? ''
      const nowMs = await $.clock.now()
      if (first) {
        first = false
        seen = current
        handledSelection = current
        return
      }
      if (current !== seen) {
        seen = current
        changedAt = nowMs
        return
      }
      if (!current.trim() || current === handledSelection || nowMs - changedAt < 500) return
      if (busy || (await read($, run)).phase === 'generating') return
      handledSelection = current
      busy = true
      try {
        await speak($, current, ['--selection', '--origin=select'], (await texts($)).selection)
      } finally {
        busy = false
      }
    })()
  })
}

async function toggleAuto($: EngineInterface): Promise<boolean> {
  const on = !(await read($, autoRead))
  await update($, autoRead, () => on)
  await $.store.set('autoRead', on)
  return on
}

async function toggleSelect($: EngineInterface): Promise<boolean> {
  const on = !(await read($, readOnSelect))
  await update($, readOnSelect, () => on)
  await $.store.set('readOnSelect', on)
  return on
}

// ---------- hooks ----------

export const register: Register = on => {
  on('session.start', async ($, e, next) => {
    interactive = e.isInteractive
    if (!interactive) return next(e)
    await $.command.register({
      name: 'speak',
      aliases: ['vorlesen'],
      description: EN.commandHelp,
      argumentHint: '[pause|resume|stop|auto|select|settings]',
      immediate: true,
    })
    if ((await $.store.get('autoRead')) === true) await update($, autoRead, () => true)
    if ((await $.store.get('readOnSelect')) === true) await update($, readOnSelect, () => true)
    await update($, run, () => IDLE) // after a reload an old display would stay up
    watchSelection($)
    void loadSettings($)
    void loadAccount($)
    return next(e)
  })

  on('session.end', async ($, e, next) => {
    selectionWatch?.cancel()
    stopClock()
    const r = await read($, run)
    if (r.pid && (r.phase === 'playing' || r.phase === 'paused')) await call($, ['--stop', `--pid=${r.pid}`])
    return next(e)
  })

  on('turn.complete', async ($, e, next) => {
    const result = await next(e)
    if (interactive && !e.agentId && e.reason === 'answer' && e.answer.trim()) {
      await update($, lastAnswer, () => e.answer)
      if ((await read($, autoRead)) && !busy && (await read($, run)).phase !== 'generating') {
        void speak($, e.answer, ['--origin=auto'], (await texts($)).answer)
      }
    }
    return result
  })

  on('command.run', { command: 'speak' }, async ($, e) => {
    const tx = await texts($)
    const arg = e.args.trim().toLowerCase()
    if (arg === 'stop') {
      if ((await read($, run)).phase === 'generating') await cancelGeneration($)
      else await stopPlayback($)
      return { text: tx.stopped }
    }
    if (arg === 'pause') {
      await pause($)
      return { text: tx.pausedNow }
    }
    if (arg === 'resume' || arg === 'weiter') {
      await resume($)
      return { text: tx.resumedNow }
    }
    if (arg === 'auto') return { text: tx.autoState(await toggleAuto($)) }
    if (arg === 'select' || arg === 'markieren') return { text: tx.selectState(await toggleSelect($)) }
    if (arg.startsWith('setting') || arg.startsWith('einst')) {
      await openSettings($)
      return { text: tx.settingsOpened }
    }
    void pressRead($)
    return { text: tx.started }
  })

  // The bar above the prompt
  on('ui.render', { component: 'AbovePrompt' }, async ($, e, next) => {
    if (e.props.hasSurvey || !interactive) return next(e)
    const { Box, Button, Text } = $.ui.resolve(e)
    const tx = await texts($)
    const s = await read($, settings)
    const sep = s.language === 'de' ? '.' : ','
    const r = await read($, run)
    const auto = await read($, autoRead)
    const select = await read($, readOnSelect)
    const acc = accountLine(await read($, account), tx, sep)

    const active = r.phase === 'playing' || r.phase === 'paused'
    const position = r.phase === 'paused' ? (r.pausedMs - r.startMs) / 1000 : (r.nowMs - r.startMs) / 1000
    const unit = tx.units[r.unit] ?? r.unit
    const origin = r.source === 'new'
      ? (Number(r.cost) > 0 ? tx.newCost(grouped(Number(r.cost), sep), unit) : tx.newFree)
      : r.source === 'excerpt' ? tx.excerpt : tx.fromCache
    const progress = r.percent >= 0 ? `${r.percent} %` : `${Math.max(0, Math.round((r.nowMs - r.startMs) / 1000))} s`
    const mainLabel = r.phase === 'generating' ? tx.generating(r.what, progress) : active ? tx.stop : tx.read

    return (
      <Box flexWrap="wrap" columnGap={3}>
        <Button key="read" label={mainLabel} hotkey="0" plain onPress={() => pressRead($)} />
        {active && (
          <Button
            key="pause"
            label={r.phase === 'paused' ? tx.resume : tx.pause}
            hotkey="9"
            plain
            onPress={() => togglePause($)}
          />
        )}
        {active && (
          <Text dimColor>
            {`${r.phase === 'paused' ? tx.paused : tx.playing} ${mmss(Math.min(position, r.duration))} / ${mmss(r.duration)} · ${r.what} · ${origin}`}
          </Text>
        )}
        <Button key="select" label={tx.select(select)} hotkey="m" plain dimColor={!select} onPress={() => toggleSelect($)} />
        <Button key="auto" label={tx.auto(auto)} hotkey="a" plain dimColor={!auto} onPress={() => toggleAuto($)} />
        <Button key="settings" label={tx.settings} hotkey="e" plain dimColor onPress={() => openSettings($)} />
        {acc !== '' && <Text dimColor>{acc}</Text>}
      </Box>
    )
  })

  // The settings window
  on('ui.render', { component: 'Pane', requestId: SETTINGS_PANE }, async ($, e) => {
    const { Box, Button, Text } = $.ui.resolve(e)
    const tx = await texts($)
    const s = await read($, settings)
    if (!s.loaded || s.failed) {
      return (
        <Box>
          <Text dimColor>{s.failed ? tx.failed : tx.loading}</Text>
        </Box>
      )
    }
    const sep = s.language === 'de' ? '.' : ','
    const acc = accountLine(await read($, account), tx, sep)
    const current = s.providers.find(p => p.id === s.provider)
    const chosen = s.voices.find(v => v.id === s.voice)
    const count = new Map<string, number>()
    for (const v of s.voices) count.set(v.name, (count.get(v.name) ?? 0) + 1)

    return (
      <Box flexDirection="column" rowGap={1}>
        <Box flexWrap="wrap" columnGap={3}>
          <Text bold>{tx.provider}</Text>
          {s.providers.map((p, i) => (
            <Button
              key={`provider-${p.id}`}
              label={`${p.id === s.provider ? '● ' : '○ '}${p.name}${p.needs_key && !p.has_key ? tx.noKey : ''}`}
              hotkey={String(i + 1)}
              plain
              dimColor={p.id !== s.provider}
              onPress={() => setOption($, `provider=${p.id}`)}
            />
          ))}
        </Box>
        {current && current.needs_key && !current.has_key && (
          <Text color="warning">{tx.keyHint(current.key_command)}</Text>
        )}
        {s.note !== '' && <Text dimColor>{s.note}</Text>}
        <Box columnGap={2}>
          <Text bold>{tx.speed}</Text>
          <Button key="slower" label={tx.slower} hotkey="l" plain onPress={() => stepSpeed($, -1)} />
          <Text>{speedLabel(s.speed, s.language === 'de' ? ',' : '.')}</Text>
          <Button key="faster" label={tx.faster} hotkey="f" plain onPress={() => stepSpeed($, 1)} />
        </Box>
        <Box flexWrap="wrap" columnGap={2}>
          <Text bold>{tx.code}</Text>
          {['skip', 'short', 'all'].map(mode => (
            <Button
              key={`code-${mode}`}
              label={`${s.code === mode ? '● ' : '○ '}${tx.codeModes[mode] ?? mode}`}
              plain
              dimColor={s.code !== mode}
              onPress={() => setOption($, `code=${mode}`)}
            />
          ))}
        </Box>
        <Box flexDirection="column">
          <Text bold>{`${tx.voice}${chosen ? `: ${chosen.name}${chosen.info ? ` – ${chosen.info}` : ''}` : ''}`}</Text>
          <Box flexWrap="wrap" columnGap={2}>
            {s.voices.length === 0 && <Text dimColor>{tx.noVoices}</Text>}
            {s.voices.map((v, i) => (
              <Button
                key={`voice-${i}`}
                label={`${v.id === s.voice ? '● ' : ''}${v.name}${(count.get(v.name) ?? 0) > 1 && v.info ? ` (${v.info})` : ''}`}
                plain
                dimColor={v.id !== s.voice}
                onPress={() => setOption($, `voice=${v.id}`)}
              />
            ))}
          </Box>
        </Box>
        <Box flexWrap="wrap" columnGap={3}>
          <Button key="sample" label={tx.playSample} hotkey="p" plain onPress={() => playSample($)} />
          <Text dimColor>{[s.model ? `${tx.model} ${s.model}` : '', acc, tx.escCloses].filter(Boolean).join(' · ')}</Text>
        </Box>
      </Box>
    )
  })
}
