import assert from 'node:assert/strict'
import { randomUUID } from 'node:crypto'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js'
import { StreamableHTTPClientTransport } from '@modelcontextprotocol/sdk/client/streamableHttp.js'

const [command, ...args] = process.argv.slice(2)
assert(command, 'Provide the isolated serve script, ssh command or --loopback PORT')

function connectTrial() {
  if (command !== '--loopback') return new StdioClientTransport({command, args})
  const port = Number(args[0])
  assert(Number.isInteger(port) && port > 0 && port <= 65535)
  assert(process.env.GTD_MCP_TOKEN, 'Provide the temporary trial token')
  const url = new URL(`http://127.0.0.1:${port}/mcp`)
  const headers = {authorization:'Bearer ' + process.env.GTD_MCP_TOKEN}
  return new StreamableHTTPClientTransport(url, {requestInit:{headers}})
}

async function session(test) {
  const client = new Client({name:'headless-check', version:'1'})
  const transport = connectTrial()
  try {
    await client.connect(transport)
    const { tools } = await client.listTools()
    for (const name of ['get_access', 'capture_task', 'append_note']) assert.ok(tools.some(tool => tool.name === name))
    await test(async (name, params, error) => {
      const result = await client.callTool({name, arguments:params})
      assert.equal(Boolean(result.isError), Boolean(error), JSON.stringify(result))
      assert.equal(result.structuredContent.error, error)
      return result.structuredContent
    })
  } finally {
    await client.close()
  }
}

const input = {operation_id:randomUUID(), title:'Verify headless delegation', assigned_to:'Codex', next:true}
const task_id = 'agent-' + input.operation_id
const note = {task_id, operation_id:randomUUID(), body:'Captured before reconnect'}
await session(async call => {
  const list = await call('list_tasks', {})
  assert.equal(list.project_id,'kitchen')
  assert.equal(list.project,'Kitchen remodel')
  assert(list.tasks.some(t => t.task_id === 'window'))
  await call('get_task',{task_id:'notes'},'Missing')
  assert.equal((await call('capture_task',input)).task_id,task_id)
  await call('append_note',note)
})
const complete = {task_id,operation_id:randomUUID(),revision:1,next:true,result:'Confirmed after reconnect'}
await session(async call => {
  await call('capture_task', input)
  await call('append_note', note)
  const list = await call('list_tasks',{assigned_to:'Codex'})
  assert.equal(list.tasks.filter(t => t.task_id === task_id).length,1)
  const task = await call('get_task',{task_id})
  assert.equal(task.notes.length,1)
  assert.equal(task.notes[0].body,note.body)
  await call('complete_task',{...complete,next:false},'Stale')
  await call('complete_task',complete)
})
await session(async call => {
  await call('complete_task',complete)
  const list = await call('list_tasks',{assigned_to:'Codex',section:'completed'})
  assert(list.tasks.some(t => t.task_id === task_id))
  assert.equal((await call('get_task',{task_id})).result,complete.result)
  const {events} = await call('task_activity',{task_id})
  assert.deepEqual(events.map(e=>e.kind),['CompleteTask','AppendNote','CaptureTask'])
  console.log('Verified isolated MCP delegation over three sessions:',task_id)
})
