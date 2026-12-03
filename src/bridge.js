const path = require('node:path')
const fs = require('node:fs')
const { spawn } = require('node:child_process')
const { app } = require('electron')
const { t } = require('./i18n')

const BRIDGE_TIMEOUT_MS = 5 * 60 * 1000
const STDERR_TAIL_LINES = 10

const activeChildren = new Set()

let resolved = null

// The converter is the Rust sidecar in rust/bridge (one native binary,
// JSON request on stdin, JSON response on stdout). electron-builder ships it
// as resources/bin/; in development it is used straight from Cargo's output.
// The venv Python bridge is only a dev fallback for machines without a Cargo
// build, until python/ is removed.
function locateBridge () {
  const exe = process.platform === 'win32' ? 'markitdown-bridge.exe' : 'markitdown-bridge'
  if (app.isPackaged) {
    return { command: path.join(process.resourcesPath, 'bin', exe), args: [], kind: 'packaged exe' }
  }
  const cargo = path.join(__dirname, '..', 'rust', 'bridge', 'target', 'release', exe)
  if (fs.existsSync(cargo)) {
    return { command: cargo, args: [], kind: 'cargo release build (dev)' }
  }
  return {
    command: path.join(__dirname, '..', 'python', '.venv', 'Scripts', 'python.exe'),
    args: [path.join(__dirname, '..', 'python', 'bridge.py')],
    kind: 'venv python (dev)'
  }
}

// Memoized: the answer cannot change while the app runs, and convertFile()
// asks once per file. Resolved lazily because app.isPackaged needs the app.
function resolveBridge () {
  if (resolved === null) resolved = locateBridge()
  return resolved
}

function tail (text, lines) {
  return text.split(/\r?\n/).filter(Boolean).slice(-lines).join('\n')
}

// hooks.onSpawn receives a cancel() function that kills this conversion and
// resolves it with code CANCELED instead of BRIDGE_CRASH.
function convertFile (input, output, hooks = {}) {
  return new Promise(resolve => {
    const bridge = resolveBridge()
    const child = spawn(bridge.command, bridge.args, {
      stdio: ['pipe', 'pipe', 'pipe'],
      windowsHide: true,
      detached: false,
      shell: false
    })
    activeChildren.add(child)

    let settled = false
    let timedOut = false
    let canceled = false
    const stdoutChunks = []
    const stderrChunks = []

    const settle = result => {
      if (settled) return
      settled = true
      clearTimeout(timer)
      activeChildren.delete(child)
      resolve(result)
    }

    const timer = setTimeout(() => {
      timedOut = true
      child.kill()
    }, BRIDGE_TIMEOUT_MS)

    if (hooks.onSpawn) {
      hooks.onSpawn(() => {
        canceled = true
        child.kill()
      })
    }

    child.on('error', err => {
      settle({ ok: false, error: t('errSpawn', bridge.command, err.message), code: 'BRIDGE_CRASH' })
    })

    // EPIPE lands here when the child dies before reading its stdin; the
    // exit/error handlers already produce the meaningful result.
    child.stdin.on('error', () => {})

    child.stdout.on('data', chunk => stdoutChunks.push(chunk))
    child.stderr.on('data', chunk => stderrChunks.push(chunk))

    child.on('close', code => {
      const stdout = Buffer.concat(stdoutChunks).toString('utf8')
      const stderr = Buffer.concat(stderrChunks).toString('utf8')
      if (canceled) {
        settle({ ok: false, error: t('canceled'), code: 'CANCELED' })
        return
      }
      if (timedOut) {
        settle({ ok: false, error: t('errTimeout'), code: 'TIMEOUT' })
        return
      }
      if (code !== 0) {
        settle({ ok: false, error: t('errCrash', code, bridge.command, tail(stderr, STDERR_TAIL_LINES)), code: 'BRIDGE_CRASH' })
        return
      }
      try {
        settle(JSON.parse(stdout))
      } catch {
        settle({ ok: false, error: t('errUnreadable', bridge.command, tail(stderr, STDERR_TAIL_LINES)), code: 'BRIDGE_CRASH' })
      }
    })

    child.stdin.write(Buffer.from(JSON.stringify({ input, output }), 'utf8'))
    child.stdin.end()
  })
}

function killAll () {
  for (const child of activeChildren) child.kill()
  activeChildren.clear()
}

module.exports = { convertFile, resolveBridge, killAll }
