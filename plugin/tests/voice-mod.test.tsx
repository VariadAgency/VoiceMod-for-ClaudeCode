import { expect, mock, test } from 'claude-code/testing'
import type { On } from 'claude-code'

const BAR = {
  plugin: 'voice-mod',
  component: 'AbovePrompt',
  surface: 'terminal',
  props: {
    hasSurvey: false,
    isCollapsed: false,
    isWorking: false,
    maxRows: 4,
    bodyColumns: 140,
    scroll: { offset: 0, bodyRows: 4 },
    view: {},
  },
} as const

const PANE = {
  plugin: 'voice-mod',
  surface: 'terminal',
  component: 'Pane',
  requestId: 'voice-mod-settings',
  props: {
    title: 'Voice Mod',
    isFocused: true,
    bodyColumns: 100,
    placement: 'inline',
    scroll: { offset: 0, bodyRows: 16 },
    view: {},
  },
} as const

type Spawned = { argv: readonly string[]; input?: string }

const ok = (stdout = '') => ({
  value: { exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
})

/** Stands in for the machine: no real process, keychain, clipboard or audio. */
function fakeMachine(on: On, options: { selection?: string; hold?: Promise<void> } = {}) {
  const spawned: Spawned[] = []
  const runs: string[][] = []
  mock.clock(on, { now: 1_000 })
  mock.store(on)
  on('process.hookEnv', () => ({ value: { CLAUDE_PLUGIN_ROOT: '/plugin' } }))
  on('process.run', (_, e) => {
    runs.push([...e.argv])
    return ok()
  })
  on('session.info', () => ({ value: { transcriptPath: '/t/session.jsonl' } as never }))
  on('ui.selection', () => ({
    value: options.selection ? { text: options.selection, element: 'row' } : undefined,
  }))
  on('process.spawn', async function* (_, e) {
    spawned.push({ argv: e.argv, input: e.input })
    yield { stream: 'stdout' as const, text: 'PROGRESS 50\n' }
    if (options.hold) await options.hold
    yield { stream: 'stdout' as const, text: 'PLAYING 2.00 new 12 credits 4242\n' }
    return { value: { code: 0, signal: null } }
  })
  return { spawned, runs }
}

type Found = { props: Record<string, unknown> } | undefined
type Ui = { find: (q: { type: string; key: string }) => Promise<Found> }

async function label(ui: Ui) {
  return (await ui.find({ type: 'Button', key: 'read' }))?.props.label
}

test('the bar offers reading aloud; read on select starts off', async ($, on) => {
  fakeMachine(on)
  const ui = await $.ui.mount(BAR)

  expect(await label(ui)).toBe('▶ Read aloud')
  expect((await ui.find({ type: 'Button', key: 'select' }))?.props.label).toBe('Select: off')
  expect((await ui.find({ type: 'Button', key: 'auto' }))?.props.label).toBe('Auto: off')

  await ui.press({ key: 'auto' })
  expect((await ui.find({ type: 'Button', key: 'auto' }))?.props.label).toBe('Auto: on')
  await ui.unmount()
})

test('a selection is read, and a double press starts the engine only once', async ($, on) => {
  const { spawned } = fakeMachine(on, { selection: 'Only this line, please.' })
  const ui = await $.ui.mount(BAR)

  await Promise.all([ui.press({ key: 'read' }), ui.press({ key: 'read' })])

  expect(spawned.length).toBe(1)
  expect(spawned[0]?.argv.slice(0, 2)).toEqual(['/plugin/bin/voice-mod', '--machine'])
  expect(spawned[0]?.argv).toEqual(expect.arrayContaining(['--selection', '--origin=selection']))
  expect(spawned[0]?.input).toBe('Only this line, please.')
  expect(await label(ui)).toBe('■ Stop')
  expect(await ui.find({ type: 'Text', text: /Playing 0:00 \/ 0:02 · selection · new, 12 credits/ })).toBeDefined()
  await ui.unmount()
})

test('stop only touches this session’s player', async ($, on) => {
  const { runs } = fakeMachine(on, { selection: 'Some text to read.' })
  const ui = await $.ui.mount(BAR)

  await ui.press({ key: 'read' })
  await ui.press({ key: 'read' })

  expect(runs).toContainEqual(['/plugin/bin/voice-mod', '--machine', '--stop', '--pid=4242'])
  expect(await label(ui)).toBe('▶ Read aloud')
  await ui.unmount()
})

test('without a selection the last answer of this session’s transcript is read', async ($, on) => {
  const { spawned } = fakeMachine(on)
  const ui = await $.ui.mount(BAR)

  await ui.press({ key: 'read' })

  expect(spawned[0]?.argv).toEqual(
    expect.arrayContaining(['--last', '--transcript=/t/session.jsonl', '--origin=answer']),
  )
  await ui.unmount()
})

test('pressing again while generating cancels, and the late audio is not played', async ($, on) => {
  let release = () => {}
  const hold = new Promise<void>(resolve => {
    release = resolve
  })
  const { spawned, runs } = fakeMachine(on, { selection: 'A long passage.', hold })
  const ui = await $.ui.mount(BAR)

  const first = ui.press({ key: 'read' })
  for (let i = 0; i < 50 && !String(await label(ui)).startsWith('⏳'); i++) {
    await Promise.resolve()
  }
  expect(String(await label(ui))).toContain('Generating selection … 50 %')

  await ui.press({ key: 'read' })
  release()
  await first

  expect(spawned.length).toBe(1)
  expect(runs.some(r => r.some(a => a.startsWith('--cancel=r')))).toBe(true)
  // the engine finished anyway and started playing just before the cancel landed: that player is stopped
  for (let i = 0; i < 50 && !runs.some(r => r.includes('--pid=4242')); i++) await Promise.resolve()
  expect(runs).toContainEqual(['/plugin/bin/voice-mod', '--machine', '--stop', '--pid=4242'])
  expect(await label(ui)).toBe('▶ Read aloud')
  await ui.unmount()
})

test('the settings window lists providers, voices and the key hint, in German', async ($, on) => {
  const calls: string[][] = []
  mock.clock(on, { now: 1_000 })
  mock.store(on)
  on('process.hookEnv', () => ({ value: { CLAUDE_PLUGIN_ROOT: '/plugin' } }))
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('process.run', (_, e) => {
    calls.push([...e.argv])
    const settings = {
      language: 'de', provider: 'openai', speed: 1.25, speeds: [1, 1.25, 1.5], voice: 'coral', model: 'gpt-4o-mini-tts',
      note: '', code: 'short',
      providers: [
        { id: 'elevenlabs', name: 'ElevenLabs', needs_key: true, has_key: true, key_command: '' },
        { id: 'openai', name: 'OpenAI', needs_key: true, has_key: false, key_command: '! voice-mod --store-key openai' },
      ],
      voices: [{ id: 'coral', name: 'Coral', info: '' }, { id: 'nova', name: 'Nova', info: '' }],
    }
    return ok(e.argv.includes('--settings') ? JSON.stringify(settings) : e.argv.includes('--set') ? 'SAVED' : '')
  })

  const bar = await $.ui.mount(BAR)
  await bar.press({ key: 'settings' })
  const pane = await $.ui.mount(PANE)

  expect(await pane.find({ type: 'Text', text: /^Anbieter$/ })).toBeDefined()
  expect((await pane.find({ type: 'Button', key: 'provider-openai' }))?.props.label).toBe('● OpenAI (kein Key)')
  expect(await pane.find({ type: 'Text', text: /Noch kein Key.*--store-key openai/ })).toBeDefined()
  expect(await pane.find({ type: 'Text', text: /1,25×/ })).toBeDefined()

  await pane.press({ key: 'voice-1' })
  expect(calls.some(c => c.includes('--set') && c.includes('voice=nova'))).toBe(true)

  expect((await pane.find({ type: 'Button', key: 'code-short' }))?.props.label).toBe('● nur kurze (Befehle)')
  await pane.press({ key: 'code-all' })
  expect(calls.some(c => c.includes('--set') && c.includes('code=all'))).toBe(true)
  await pane.unmount()
  await bar.unmount()
})

test('a broken engine shows a hint instead of loading forever', async ($, on) => {
  mock.clock(on, { now: 1_000 })
  mock.store(on)
  on('process.hookEnv', () => ({ value: { CLAUDE_PLUGIN_ROOT: '/plugin' } }))
  on('ui.open', () => ({ value: { isPlaced: true } }))
  on('process.run', () => ({
    value: { exitCode: 1, stdout: '', stderr: 'python3: not found', isStdoutTruncated: false, isStderrTruncated: false },
  }))

  const bar = await $.ui.mount(BAR)
  await bar.press({ key: 'settings' })
  const pane = await $.ui.mount(PANE)

  expect(await pane.find({ type: 'Text', text: /did not answer/ })).toBeDefined()
  await pane.unmount()
  await bar.unmount()
})

test('on Windows the engine is the .exe next to the plugin', async ($, on) => {
  const spawned: string[][] = []
  mock.clock(on, { now: 1_000 })
  mock.store(on)
  on('process.hookEnv', () => ({ value: { CLAUDE_PLUGIN_ROOT: 'C:\\Users\\me\\.claude\\plugins\\voice-mod' } }))
  on('process.run', () => ok())
  on('session.info', () => ({ value: { transcriptPath: 'C:\\t.jsonl' } as never }))
  on('ui.selection', () => ({ value: { text: 'Hello from Windows.', element: 'row' } }))
  on('process.spawn', async function* (_, e) {
    spawned.push([...e.argv])
    yield { stream: 'stdout' as const, text: 'PLAYING 1.00 new 0 chars 7\n' }
    return { value: { code: 0, signal: null } }
  })
  const ui = await $.ui.mount(BAR)

  await ui.press({ key: 'read' })

  expect(spawned[0]?.[0]).toBe('C:\\Users\\me\\.claude\\plugins\\voice-mod\\bin\\voice-mod.exe')
  await ui.unmount()
})
