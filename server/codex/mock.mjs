import { WebSocketServer } from 'ws'
import { createServer } from 'node:http'
import { mkdirSync } from 'node:fs'
import { homedir } from 'node:os'
import assert from 'node:assert/strict'

const dir = homedir() + '/.codex/app-server-control'
mkdirSync(dir, {recursive:true})
const server = createServer()
const wss = new WebSocketServer({server})
server.listen(dir + '/app-server-control.sock')
wss.once('connection', socket => {
  let starts = 0
  socket.on('message', bytes => {
    const {method, id, params} = JSON.parse(bytes)
    const send = message => socket.send(JSON.stringify(message))
    if (method === 'initialized') return
    assert.equal(method, [null,'initialize','thread/start','thread/name/set','turn/start'][id])
    if (id === 2) {
      assert.deepEqual(params.environments, [])
      assert.equal(params.sandbox, 'read-only')
      return send({id, result:{thread:{id:'test'}}})
    }
    if (id !== 4) return send({id, result:{}})
    assert.equal(++starts, 1)
    assert.doesNotMatch(params.input[0].text, /no work needed/)
    send({id, result:{turn:{id:'turn'}}})
    send({method:'item/completed', params:{threadId:'test', turnId:'turn',
      item:{type:'agentMessage', text:'You assigned me this task in Next. Should I work on it?'}}})
    send({method:'turn/completed', params:{threadId:'test', turn:{id:'turn',status:'completed'}}})
  })
  socket.on('close', () => server.close())
})
server.unref()
