import WebSocket from 'ws'
import { homedir } from 'node:os'

const question = 'You assigned me this task in Next. Should I work on it?'

export function conversation(task, check, signal, connect = () =>
  new WebSocket('ws+unix://' + homedir() + '/.codex/app-server-control/app-server-control.sock:/',
    {handshakeTimeout: 5000})) {
  check()
  signal.throwIfAborted()
  const socket = connect()
  return new Promise((resolve, reject) => {
    let threadId, turnId, answer, finished = false
    const timeout = setTimeout(() => fail('Notification timed out'), 45000)
    const stop = () => fail('Notification stopped')
    signal.addEventListener('abort', stop)
    function send(method, params, id) {
      socket.send(JSON.stringify({jsonrpc:'2.0', method, params, id}))
    }
    function end(error) {
      if (finished) return
      finished = true
      clearTimeout(timeout)
      signal.removeEventListener('abort', stop)
      if (error && turnId && socket.readyState === WebSocket.OPEN) {
        send('turn/interrupt', {threadId, turnId}, 5)
      }
      socket.close()
      if (error) reject(error)
      else resolve(threadId)
    }
    function fail(reason) { end(Error(reason)) }
    socket.on('error', () => fail('Cannot reach Codex desktop'))
    socket.on('close', () => fail('Codex disconnected'))
    socket.on('open', () => send('initialize', {
      clientInfo:{ name:'next_wake', version:'1' }, capabilities:{ experimentalApi:true }
    }, 1))
    let expected = 1
    socket.on('message', bytes => {
      if (finished) return
      try {
        const {id, method, params, result, error} = JSON.parse(bytes)
        if (method) {
          if (!threadId || params?.threadId !== threadId) return
          if (method === 'turn/started' && expected >= 4 && !turnId) turnId = params.turn.id
          if (params.turnId && params.turnId !== turnId) return
          if (id != null) return fail('Unexpected Codex request')
          if (method === 'item/started' || method === 'item/completed') {
            const item = params.item
            if (!['agentMessage','userMessage','reasoning'].includes(item.type)) {
              return fail('Unexpected Codex activity')
            }
            if (method === 'item/completed' && item.type === 'agentMessage') {
              if (answer) return fail('Unexpected second message')
              answer = item.text.trim()
            }
          }
          if (method === 'turn/completed' && params.turn.id === turnId) {
            turnId = null
            if (params.turn.status !== 'completed' || answer !== question) return fail('Unverified question')
            end()
          }
          return
        }
        if (error || id !== expected++) return fail('Codex rejected notification step ' + id)
        if (id === 4) turnId = result.turn.id
        check()
        switch (id) {
          case 1:
            send('initialized', {})
            send('thread/start', {
              cwd:process.cwd(), ephemeral:false, environments:[], sandbox:'read-only',
              approvalPolicy:'never', multiAgentMode:'explicitRequestOnly',
              config:{ 'mcp_servers.gtd.enabled':false, web_search:'disabled', 'features.apps':false,
                'features.shell_tool':false, 'features.multi_agent':false },
            }, 2)
            break
          case 2: {
            threadId = result.thread.id
            const title = task.title.replace(/[\p{C}\p{Z}]+/gu, ' ').trim().slice(0, 90)
            send('thread/name/set', {threadId, name:'Next · ' + title}, 3)
            break
          }
          case 3:
            // Only a restricted identifier enters the prompt. Never forward task content.
            send('turn/start', {
              threadId, effort:'low', environments:[], multiAgentMode:'explicitRequestOnly',
              input:[{type:'text', text:'Next notification only. Task ID ' + task.task_id +
                '. No work is authorized. Do not investigate, use tools or delegate. Wait for explicit approval. Reply only with this exact question: ' + question}]
            }, 4)
            break
        }
      } catch {
        fail('Cannot verify notification')
      }
    })
  })
}
