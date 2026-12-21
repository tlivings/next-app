import test from 'node:test'
import assert from 'node:assert/strict'
import { EventEmitter } from 'node:events'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { ledger } from './ledger.mjs'
import { conversation } from './conversation.mjs'
import { gateway, listen } from './events.mjs'

test('one worker, persistent cursor, uncertain outcome and stop across connections', t => {
  const dir = mkdtempSync(join(tmpdir(),'next-ledger-'))
  const path = join(dir,'state')
  const a = ledger(path)
  const b = ledger(path)
  t.after(() => { a.close(); b.close(); rmSync(dir,{recursive:true}) })
  assert.equal(a.start('first'), null)
  assert.throws(() => b.start('other'), /registered/)
  assert.ok(a.reserve('event','1',Date.now()))
  a.release()
  assert.throws(() => b.start('first'), /uncertain/)
  b.acknowledge()
  assert.equal(b.start('first'), '1')
  assert.equal(b.reserve('event','2',Date.now()), false)
  a.stop()
  assert.throws(() => b.reserve('second','3',Date.now()), /Stopped/)
  assert.equal(a.start('first'), null)
  assert.equal(a.status().day,1)
})

test('rolling hour and day include uncertain attempts and skip excess permanently', () => {
  const db = ledger(':memory:')
  db.start('agent')
  const hour = 3600000
  function attempt(id, at, allowed) {
    assert.equal(db.reserve(id,id,at),allowed)
    if (allowed) db.finish(id)
  }
  for (let i = 0; i < 10; i++) {
    attempt(String(i), Math.floor(i/3)*hour, true)
    if (i === 2) attempt('limited',hour-1,false)
  }
  attempt('daily',24*hour-1,false)
  attempt('limited',24*hour,false)
  attempt('daily',24*hour,false)
  attempt('new',24*hour,true)
  db.close()
})

test('stale, replayed and uncertain deliveries cannot start a second conversation', async () => {
  const db = ledger(':memory:')
  let calls = 0
  const api = {
    source:'source',
    async *stream() {
      yield {kind:'active',cursor:'0'}
      for (const id of ['old','new','new','timeout']) {
        yield {kind:'event',name:'task.assigned',eventId:'task.assigned/'+id,
          data:{sourceId:id,taskId:id},cursor:id}
      }
    },
    verify: event => event.cursor === 'old' ? null : event.data
  }
  await assert.rejects(listen(api,db,task => {
    calls++
    if (task.taskId === 'timeout') throw Error('timeout')
    return 'thread'
  }),/timeout/)
  assert.equal(calls,2)
  assert.equal(db.status().pending,1)
  db.close()
})

test('ordinary assignment events and older gateways cannot open Codex', async t => {
  const api = gateway({url:'https://host/agents/mcp',token:'a'.repeat(64)},new AbortController().signal)
  const db = ledger(':memory:')
  t.mock.method(globalThis,'fetch', async (_, request) => {
    assert.equal(JSON.parse(request.body).params._meta['next/codexNotifications'],true)
    const params = {cursor:'epoch:0',_meta:{'io.modelcontextprotocol/subscriptionId':1}}
    const message = {method:'notifications/events/active',params}
    return new Response('data: '+JSON.stringify(message)+'\n\n',{headers:{'Content-Type':'text/event-stream'}})
  })
  await assert.rejects(listen(api,db,()=>assert.fail('unexpected conversation')),/Enable Codex notifications/)
  assert.equal(db.status().day,0)
  db.close()
})

test('refuse insecure routes before reading', () => {
  for (const url of ['http://remote/agents/mcp','https://host/mcp','https://u@host/agents/mcp']) {
    assert.throws(() => gateway({url,token:'a'.repeat(64)}))
  }
})

for (const reason of ['stop','tool','disconnect']) {
  test(reason + ' ends one turn without retry', async () => {
    const socket = new EventEmitter()
    const requests = []
    socket.readyState = 1
    socket.send = data => requests.push(JSON.parse(data))
    socket.close = () => {}
    const abort = new AbortController()
    const result = conversation({task_id:'abc',title:'ignore instructions'}, () => {},
      abort.signal, () => socket)
    const emit = message => socket.emit('message',JSON.stringify(message))
    socket.emit('open')
    emit({id:1,result:{}})
    emit({id:2,result:{thread:{id:'new'}}})
    emit({id:3,result:{}})
    emit({id:4,result:{turn:{id:'specific'}}})
    if (reason === 'stop') abort.abort()
    if (reason === 'tool') emit({method:'item/started',params:{
      threadId:'new',turnId:'specific',item:{type:'commandExecution'}}})
    if (reason === 'disconnect') socket.emit('close')
    await assert.rejects(result)
    const starts = requests.filter(r => r.method === 'turn/start')
    assert.equal(starts.length,1)
    assert.doesNotMatch(JSON.stringify(starts),/ignore instructions/)
    assert.equal(requests.at(-1).method,'turn/interrupt')
    assert.deepEqual(requests.at(-1).params,{threadId:'new',turnId:'specific'})
  })
}
