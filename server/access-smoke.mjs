import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { Client } from '@modelcontextprotocol/sdk/client/index.js'
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js'

const dir = process.argv[2]
const command = resolve('target/debug/gtd-server')
const db = dir + '/access.db'
const key = dir + '/client.key'
const env = {GTD_DB:db}
const args = ['kitchen','--key-file',key,'--write']
execFileSync('../core/target/debug/examples/organization',[db])
execFileSync(command,[...args,'--register','Codex'],{env})
for(const launch of [['kitchen','--write'],['release','--key-file',key]]) {
  assert.throws(() => execFileSync(command,launch,{env,stdio:'pipe'}),/Access denied/)
}

function settings(name, permission, size='560x540', theme='light') {
  const file = dir + '/' + name
  const steps = permission ? [{t:0.7,type:'tap',key:permission === 'toggle' ? 'mcp-enabled' : 'client-1-'+permission}] : []
  writeFileSync(file+'.steps',JSON.stringify(steps))
  execFileSync('../desktop/target/debug/gtd',['--window','settings','--size',size,'--theme',theme,
    '--scale','1','--at','2','--tree',file+'.json','--snap',file+'.png','--script',file+'.steps'],
    {env:{...process.env,...env},stdio:'pipe'})
  const tree = readFileSync(file+'.json','utf8')
  assert.match(tree,/Kitchen remodel/)
  assert.match(tree,/Codex/)
  assert(!tree.includes(readFileSync(key,'utf8')))
}

const client=new Client({name:'live-access',version:'1'})
await client.connect(new StdioClientTransport({command,args,env}))
try {
  const read=()=>client.callTool({name:'list_tasks',arguments:{}})
  const write=()=>client.callTool({name:'append_note',arguments:{task_id:'window',body:'Verified access',operation_id:'check-access'}})
  assert.equal((await read()).structuredContent.project,'Kitchen remodel')
  settings('access')
  settings('paused','toggle')
  assert.equal((await read()).structuredContent.error,'Denied')
  assert.equal((await write()).structuredContent.error,'Denied')
  settings('resumed','toggle')
  assert.equal((await read()).structuredContent.project,'Kitchen remodel')
  settings('read','Read','360x540','dark')
  assert.equal((await write()).structuredContent.error,'Denied')
  assert.equal((await read()).structuredContent.project,'Kitchen remodel')
  settings('off','Off')
  assert.equal((await read()).structuredContent.error,'Denied')
  assert.equal((await write()).structuredContent.error,'Denied')
  assert.throws(()=>execFileSync(command,args,{env,stdio:'pipe'}),/Access denied/)
  settings('edit','Edit')
  assert.equal((await write()).structuredContent.note_id,'agent-check-access')
  settings('reopened',null,'560x540','dark')
  assert.match(readFileSync(dir+'/reopened.json','utf8'),/append note/)
  assert.equal(execFileSync('sqlite3',['-readonly',db,'select count(*) from seen'],{encoding:'utf8'}).trim(),'0')
  console.log('Settings changed live MCP access and preserved review')
} finally {await client.close()}
