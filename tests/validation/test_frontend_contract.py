"""Execute actual frontend in a minimal host fixture; not real AGY acceptance."""
import json
import os
from pathlib import Path
import subprocess
import unittest


class FrontendContract(unittest.TestCase):
    def test_single_click_is_local_and_double_click_uses_original_source_without_preview(self):
        plugin = Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR',
                                      Path(__file__).resolve().parents[2] / 'agy-plugin'))
        script = r'''
import fs from 'node:fs';
import vm from 'node:vm';
const elements = new Map();
const ids=new Set([...fs.readFileSync(process.argv[1].replace(/app\.js$/,'index.html'),'utf8').matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]));
const el = id => {
  if(!ids.has(id))return null;
  if(!elements.has(id)) elements.set(id,{id,hidden:true,textContent:'',value:'',dataset:{},listeners:{},
    addEventListener(name,fn){this.listeners[name]=fn;}});
  return elements.get(id);
};
const requests=[],switches=[],selections=[];
let callbacks;
class Graph {
 constructor(canvas,select,open){callbacks={select,open};}
 select(id){selections.push(id);}
 render(){} reset(){} focus(){} fit(){} zoom(){}
}
const ui='a'.repeat(16),original='source-conversation';
const node={id:'1.2.3',title:'Invented title',created_at:'2026-01-01',assistant_step:41};
const sandbox={console,URL,URLSearchParams,document:{hidden:false,fullscreenElement:null,
  querySelector:()=>({content:ui}),getElementById:el,querySelectorAll:()=>[]},
  location:{search:'',href:'plugin://fixture/ui/'+ui+'/'},setTimeout:()=>0,clearTimeout:()=>{},
  window:{addEventListener:()=>{},BranchLearnGraph:Graph,BranchLearnPaintDiagnostics:class{capture(){}},
    sidecar:{conversationId:'current-conversation',getWorkspaceUris:async()=>[],
      ui:{toggleConversation:(...args)=>switches.push(args)},
      fetch:async(route,options)=>{requests.push({route,body:JSON.parse(options.body)});
        const value=route.endsWith('/tree')?{bound:true,nodes:[node],edges:[],revision:1,uiVersion:ui}:
          route.endsWith('/sourceTarget')?{sourceConversationId:original,userStep:37,assistantStep:41,
            nativeTurnStartStepIndex:37,mappingVerified:true,
            navigation:{exactPosition:false},uiVersion:ui}:{};
        return {ok:true,json:async()=>value};}}}};
vm.runInNewContext(fs.readFileSync(process.argv[1],'utf8'),sandbox);
await new Promise(setImmediate);await new Promise(setImmediate);
const initial=requests.length;
callbacks.select(node.id);
await new Promise(setImmediate);
if(requests.length!==initial)throw Error('Single click caused a backend request');
if(switches.length)throw Error('Single click navigated');
if(el('node-name').value!==node.title)throw Error('Title editing metadata missing');
if(el('node-title')!==null)throw Error('Repeated title row remains');
await el('open').listeners.click();
if(!requests.at(-1).route.endsWith('/openObsidian')||requests.at(-1).body.nodeId!==node.id)throw Error('Bottom button must open selected central note');
if('path' in requests.at(-1).body||'uri' in requests.at(-1).body)throw Error('Client supplied arbitrary desktop path');
const beforeDouble=requests.length;
await callbacks.open(node.id);
if(requests.length!==beforeDouble+1 || !requests.at(-1).route.endsWith('/sourceTarget'))throw Error('Wrong double-click request');
if(switches.length!==1||switches[0][0]!==original)throw Error('Wrong source conversation');
if('stepIndex' in switches[0][1]||'turnIndex' in switches[0][1])throw Error('Invented unsupported bridge options');
if(el('error').hidden||!el('error').textContent)throw Error('Exact-position gap hidden');
if(requests.some(x=>x.route.endsWith('/node')||x.route.endsWith('/open')))throw Error('Removed preview/OS open request');
console.log(JSON.stringify({requests:requests.map(x=>x.route),switches,selections,gapVisible:!el('error').hidden}));
'''
        result = subprocess.run(['node', '--input-type=module', '-e', script,
                                 str(plugin.resolve() / 'sidecars/tree/app.js')],
                                text=True, encoding='utf-8', capture_output=True, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        observed = json.loads(result.stdout)
        self.assertEqual(observed['selections'], ['1.2.3'])
        self.assertTrue(observed['gapVisible'])
