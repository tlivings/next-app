import { readFileSync, statSync, mkdirSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { ledger } from './ledger.mjs'
import { gateway, listen } from './events.mjs'
import { conversation } from './conversation.mjs'

process.umask(0o077)
const dir = join(homedir(), '.next-codex')
mkdirSync(dir, {recursive:true})
const db = ledger(join(dir, 'wake.sqlite'))
const [, , command, file] = process.argv

async function run() {
  const info = statSync(file)
  if (!info.isFile() || info.uid !== process.getuid() || info.mode & 0o077) {
    throw Error('Use a private credential file owned by you with mode 600')
  }
  const abort = new AbortController()
  const stop = () => { db.stop(); abort.abort() }
  process.on('SIGINT', stop)
  process.on('SIGTERM', stop)
  const poll = setInterval(() => { if (!db.active()) abort.abort() }, 200)
  try {
    const api = gateway(JSON.parse(readFileSync(file, 'utf8')), abort.signal)
    await listen(api, db, (task, check) => conversation(task, check, abort.signal), command === 'once')
  } catch (error) {
    if (!abort.signal.aborted) throw error
  } finally {
    clearInterval(poll)
    process.off('SIGINT', stop)
    process.off('SIGTERM', stop)
  }
}

try {
  switch (command) {
    case 'status': break
    case 'stop': db.stop(); break
    case 'acknowledge': db.acknowledge(); break
    case 'once':
    case 'start': await run(); break
    default: throw Error('Use start FILE, once FILE, status, stop or acknowledge')
  }
} catch (error) {
  console.error(error instanceof SyntaxError ? 'Invalid JSON' : error.message)
  process.exitCode = 1
} finally {
  console.log(db.status())
  db.close()
}
