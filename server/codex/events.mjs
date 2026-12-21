import { createHash } from 'node:crypto'

const version = '2026-07-28'
const name = 'task.assigned'
const meta = {
  'next/codexNotifications': true,
  'io.modelcontextprotocol/protocolVersion': version,
  'io.modelcontextprotocol/clientInfo': { name: 'next-codex', version: '1' },
  'io.modelcontextprotocol/clientCapabilities': { extensions: { 'io.modelcontextprotocol/events': {} } }
}

export function gateway({url, token}, signal) {
  const endpoint = new URL(url)
  if ((endpoint.protocol !== 'https:' && !(endpoint.protocol === 'http:' && endpoint.hostname === '127.0.0.1'))
      || endpoint.pathname !== '/agents/mcp' || endpoint.search || endpoint.hash
      || endpoint.username || endpoint.password || !/^[a-f0-9]{64}$/i.test(token)) {
    throw Error('Expected private Next invitation credentials')
  }
  async function post(method, params, requestSignal) {
    const headers = {
      'Content-Type': 'application/json', Accept: 'application/json, text/event-stream',
      Authorization: 'Bearer ' + token
    }
    if (method === 'events/stream') {
      Object.assign(headers, {'MCP-Protocol-Version': version, 'Mcp-Method': method, 'Mcp-Name': name})
      params._meta = meta
    }
    const response = await fetch(endpoint, {
      method: 'POST', redirect: 'error', signal: requestSignal, headers,
      body: JSON.stringify({ jsonrpc: '2.0', id: 1, method, params })
    })
    if (!response.ok) throw Error('Gateway refused request ' + response.status)
    return response
  }
  async function read(tool, args = {}) {
    const res = await post('tools/call', {name: tool, arguments: args},
      AbortSignal.any([signal, AbortSignal.timeout(8000)]))
    const {result} = await res.json()
    if (!result?.structuredContent || result.isError) throw Error('Cannot verify ' + tool)
    return result.structuredContent
  }
  async function* stream(cursor) {
    const controller = new AbortController()
    let timer
    function watchdog() {
      clearTimeout(timer)
      timer = setTimeout(() => controller.abort(), 60000)
    }
    try {
      watchdog()
      const res = await post('events/stream', {name, cursor, arguments: {}, heartbeatMs: 5000},
        AbortSignal.any([signal, controller.signal]))
      if (!res.headers.get('content-type')?.startsWith('text/event-stream')) {
        throw Error('Assignment stream unavailable. Check opt-in and saved cursor.')
      }
      let authorized = false
      let buffer = ''
      for await (const chunk of res.body.pipeThrough(new TextDecoderStream())) {
        buffer += chunk
        if (buffer.length > 262144) throw Error('Oversized event batch')
        let end
        while ((end = buffer.indexOf('\n')) !== -1) {
          const line = buffer.slice(0, end).trimEnd()
          buffer = buffer.slice(end + 1)
          if (!line.startsWith('data:') || !line.slice(5).trim()) continue
          const {method, params} = JSON.parse(line.slice(5))
          const kind = /^notifications\/events\/(active|event|heartbeat)$/.exec(method)?.[1]
          if (!['active','event','heartbeat'].includes(kind) || typeof params?.cursor !== 'string'
              || params._meta?.['io.modelcontextprotocol/subscriptionId'] !== 1) {
            throw Error('Assignment stream ended or access changed')
          }
          if (kind === 'active') authorized = params.codexNotifications === true
          if (!authorized) throw Error('Enable Codex notifications in Next Settings → Agents')
          watchdog()
          yield {...params, kind}
        }
      }
      throw Error('Assignment stream disconnected')
    } finally {
      clearTimeout(timer)
      controller.abort()
    }
  }
  return {
    source: createHash('sha256').update(url + token).digest('hex'),
    stream,
    async verify(event, previous) {
      const id = event.data.taskId
      const access = await read('get_access')
      if (access.handle !== 'codex') throw Error('Expected @codex invitation')
      const {task} = await read('get_task', { task_id: id })
      if (task.task_id !== id || task.assignment_source !== 'Task' || task.assignee_id !== access.handle
          || task.completed_ms !== null || task.dropped !== false) return null
      // Re-run the authority's eligibility check. A move away and back by an
      // agent can leave the same assignee but invalidate this owner operation.
      for await (const next of stream(previous)) {
        if (next.kind === 'active') continue
        return next.kind === 'event' && next.eventId === event.eventId && next.cursor === event.cursor
          && next.data.taskId === id ? task : null
      }
    }
  }
}

export async function listen(api, db, notify, once = false) {
  let cursor = db.start(api.source)
  try {
    for await (const event of api.stream(cursor)) {
      db.check()
      if (event.kind !== 'event') {
        db.advance(event.cursor)
        cursor = event.cursor
        if (event.kind === 'active') console.log('Listening for @codex assignments')
        continue
      }
      if (!cursor || event.name !== name || !event.data?.sourceId
          || event.eventId !== name + '/' + event.data.sourceId
          || typeof event.data.taskId !== 'string'
          || !/^[a-zA-Z0-9_-]{1,128}$/.test(event.data.taskId)) throw Error('Unexpected assignment')
      const previous = cursor
      cursor = event.cursor
      const task = await api.verify(event, previous)
      if (!task) {
        db.advance(cursor)
        continue
      }
      if (!db.reserve(event.eventId, cursor, Date.now())) {
        console.log('Skipped duplicate or rate-limited assignment')
        continue
      }
      const thread = await notify(task, db.check)
      db.finish(event.eventId)
      console.log('Question delivered', thread)
      if (once) return
    }
  } finally {
    db.release()
  }
}
