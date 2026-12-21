import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import { resolve } from 'node:path'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'

const dir = process.argv[2]
const db = dir + '/tasks.db'
const command = resolve('target/debug/gtd-server')
const token = randomBytes(32).toString('hex')
const env = { GTD_DB: db }
const sql = query => execFileSync('sqlite3', ['-readonly', db, query], {encoding:'utf8'}).trim()
const stdio = (...args) => new StdioClientTransport({command, args:['kitchen', ...args], env})
const client = async transport => {
  const c = new Client({name:'delegation-check', version:'1'})
  await c.connect(transport)
  return c
}
async function call(c, name, args, error) {
  const result = await c.callTool({name, arguments:args})
  assert.equal(Boolean(result.isError), Boolean(error), JSON.stringify(result))
  assert.equal(result.structuredContent.error, error)
  return result.structuredContent
}
async function denied(c, name, args) {
  const result = await c.callTool({name, arguments:args}).catch(e => {
    assert.ok([-32602, -32601].includes(e.code), e.message)
    return {isError:true}
  })
  assert.equal(result.isError, true)
}

console.log(dir)
execFileSync('../core/target/debug/examples/organization', [db])
const capture = {operation_id:'check', title:'Verify delivery', next:true}
const reader = await client(stdio())
try {
  assert.equal((await call(reader,'get_access',{})).can_edit, false)
  assert.ok(!(await reader.listTools()).tools.some(tool => tool.name === 'append_note'))
  await denied(reader, 'capture_task', capture)
  assert.equal(sql("select count(*) from tasks where id='agent-check'"),'0')
  await denied(reader, 'list_tasks', {project_id:'release'})
  assert.deepEqual((await call(reader,'search',{query:'release'})).hits,[])
} finally { await reader.close() }

const writer = await client(stdio('--write'))
const task_id = 'agent-check'
const note = {task_id, operation_id:'progress', body:'Awaiting confirmation',sources:['receipt-1']}
const assign = {task_id, operation_id:'delegate', revision:1, assignment:'Codex'}
try {
  assert.equal((await call(writer,'get_access',{})).can_edit, true)
  await denied(writer,'acknowledge_activity',{task_id})
  await denied(writer,'capture_task',{...capture,actor:'local-owner'})
  await call(writer,'get_task',{task_id:'notes'},'Missing')
  await call(writer,'set_assignment',{...assign,task_id:'notes'},'Missing')
  await call(writer,'append_note',{...note,task_id:'notes'},'Missing')
  assert.deepEqual((await call(writer,'task_activity',{task_id:'notes'})).events,[])
  assert.equal((await call(writer,'capture_task',capture)).task_id,task_id)
  await call(writer,'capture_task',{...capture,title:'Changed'},'OperationConflict')
  await call(writer,'set_assignment',assign)
  await call(writer,'set_assignment',{...assign,operation_id:'stale'},'Stale')
  await call(writer,'rename_task',{task_id,operation_id:'rename',expected:capture.title,title:'Verify shipment'})
  await call(writer,'append_note',note)
} finally { await writer.close() }

const server = spawn(command,['kitchen','--write','--http','0'],{env:{...env,GTD_MCP_TOKEN:token}})
try {
  const [line] = await once(createInterface({input:server.stderr}),'line',{signal:AbortSignal.timeout(5000)})
  assert.match(line,/^Listening on http:\/\/127\.0\.0\.1:/)
  const url = new URL(line.toString().trim().replace('Listening on ',''))
  const headers = {authorization:'Bearer '+token}
  assert.equal((await fetch(url)).status,401)
  assert.equal((await fetch(url,{headers:{authorization:'Bearer wrong'}})).status,401)
  assert.equal((await fetch(url,{headers:{...headers,origin:'https://example.org'}})).status,403)
  const http = await client(new StreamableHTTPClientTransport(url,{requestInit:{headers}}))
  try {
    const run = (name,args,error) => call(http,name,args,error)
    await run('capture_task',capture)
    await run('append_note',note)
    const [work] = (await run('list_tasks',{assigned_to:'CODEX'})).tasks
    assert.equal(work.task_id,task_id)
    assert.equal(work.title,'Verify shipment')
    const [hit] = (await run('search',{query:'confirmation'})).hits
    assert.deepEqual((await run('get_note',{note_id:hit.id})).sources,note.sources)
    const complete = {task_id, operation_id:'finish', revision:work.revision,next:work.next,result:'Verified shipment receipt'}
    await run('complete_task',{...complete,task_id:'notes'},'Missing')
    await run('complete_task',{...complete,next:false},'Stale')
    await run('complete_task',{...complete,revision:1},'Stale')
    assert.equal(sql("select count(*) from tasks where id='agent-check' and completed_ms is null"),'1')
    const first = await run('complete_task',complete)
    assert.deepEqual(await run('complete_task',complete),first)
    assert.equal((await run('get_task',{task_id})).result,complete.result)
    assert.equal((await run('list_tasks',{section:'completed',assigned_to:'Codex'})).tasks[0].task_id,task_id)
    assert.equal((await run('list_tasks',{assigned_to:'Codex'})).tasks.length,0)
    assert.equal((await run('task_activity',{task_id})).events.length,5)
  } finally {await http.close()}
} finally {server.kill()}

assert.equal(sql("select count(*) from review_activity join changes using(sequence) where task_id='agent-check' and actor='local-agent'"),'5')
assert.equal(sql("select count(*) from seen"),'0')
assert.equal(sql("select note_count from task_detail where id='agent-check'"),'2')
assert.equal(sql('pragma integrity_check'),'ok')
console.log('Delegation passed over stdio and HTTP')
