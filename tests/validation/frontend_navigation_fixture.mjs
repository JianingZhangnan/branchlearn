// Invented host fixture. Never opens a real app or conversation.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';
const [appFile, scenario] = process.argv.slice(2);
const deferred = () => { let resolve,reject; const promise=new Promise((a,b)=>{resolve=a;reject=b;}); return {promise,resolve,reject}; };
const settle = async () => { await new Promise(setImmediate);await new Promise(setImmediate); };
const target = (cid='original-source',step=37) => ({sourceConversationId:cid,userStep:step,
  assistantStep:step+4,nativeTurnStartStepIndex:step,mappingVerified:true,navigation:{exactPosition:false}});
const receipt = (cid='original-source',step=37) => ({ok:true,receipt:'native-scroll-highlight',
  conversationId:cid,startStepIndex:step,requestId:'fixture-request',paneSequence:1});
async function start(options={}) {
  const elements=new Map(),timers=new Map(),requests=[],calls=[],switches=[];
  let nextTimer=0,callbacks;
  const ids=new Set([...fs.readFileSync(appFile.replace(/app\.js$/,'index.html'),'utf8').matchAll(/\bid="([^"]+)"/g)].map(m=>m[1]));
  const el=id=>{if(!ids.has(id))return null;if(!elements.has(id))elements.set(id,{id,hidden:true,textContent:'',value:'',dataset:{},
    listeners:{},attributes:{},open:false,showModal(){this.open=true;},close(){this.open=false;},getAttribute(k){return this.attributes[k]??null;},
    setAttribute(k,v){this.attributes[k]=v;},removeAttribute(k){delete this.attributes[k];},
    addEventListener(name,fn){this.listeners[name]=fn;}});return elements.get(id);};
  class Graph {constructor(_,select,open){callbacks={select,open};}select(){}render(){}reset(){}focus(){}fit(){}zoom(){}}
  const ui='a'.repeat(16),sidecar={conversationId:'owner-conversation',getWorkspaceUris:async()=>[],
    ui:{toggleConversation:(...args)=>switches.push(args)},fetch:async(route,init)=>{
      const body=JSON.parse(init.body);requests.push({route,body});
      const value=route.endsWith('/tree')?{bound:true,nodes:[{id:'1',title:'Invented title'}],edges:[],revision:1,uiVersion:ui}:
        route.endsWith('/sourceTarget')?await(options.source?.(body.nodeId)??target()):
        await(options.api?.(route,body)??{});
      return {ok:true,json:async()=>value};
    }};
  if(options.navigate)sidecar.ui.navigateToStep=(...args)=>{calls.push(args);return options.navigate(...args);};
  const sandbox={console,URL,URLSearchParams,setTimeout:(fn,delay)=>{const id=++nextTimer;timers.set(id,{fn,delay});return id;},
    clearTimeout:id=>timers.delete(id),crypto:{getRandomValues:array=>{array.fill(17);return array;}},
    document:{hidden:false,fullscreenElement:null,querySelector:selector=>selector==='meta[name="branchlearn-ui-version"]'?({content:ui}):null,
      getElementById:el,querySelectorAll:()=>[]},location:{search:'',href:'plugin://fixture/ui/'+ui+'/'},
    window:{addEventListener(){},BranchLearnGraph:Graph,BranchLearnPaintDiagnostics:class{capture(){}},sidecar}};
  vm.runInNewContext(fs.readFileSync(appFile,'utf8'),sandbox);
  await settle();
  return {el,timers,requests,calls,switches,sidecar,get callbacks(){return callbacks;}};
}

if(scenario.startsWith('settings_')) {
  const browse=deferred();
  const f=await start({api:async(route,body)=>{
    if(route.endsWith('/archiveSettings')) return {archiveRoot:'/original/root',configured:true,nativePickerAvailable:true};
    if(route.endsWith('/archivePlan')) return {needsMigration:true,sessionsCount:2,notesCount:4,filesCount:9,
      destinationPreview:body.archiveRoot,planId:'synthetic-token',expiresAt:Date.now()+300000};
    if(route.endsWith('/archiveBrowse')) return browse.promise;
    return {};
  }});
  const dialog=f.el('archive-settings'),input=f.el('archive-root');
  await f.el('settings-bound').listeners.click();
  assert.equal(dialog.open,true);
  assert.equal(input.value,'/original/root');
  assert.match(f.el('archive-preview').textContent,/2.*4.*9/);
  if(scenario==='settings_manual_cancel') {
    input.value='/new/typed';f.el('archive-root').listeners.input();
    f.el('archive-cancel').listeners.click();
    assert.equal(dialog.open,false);
    assert(!f.requests.some(r=>r.route.endsWith('/archiveApply')));
  } else {
    if(scenario==='settings_preview_during_browse') {
      input.value='/manual/input-before-browse';f.el('archive-root').listeners.input();
    }
    const pending=f.el('archive-browse').listeners.click();await settle();
    if(scenario==='settings_preview_during_browse') {
      // A preview already queued by manual input may complete while the native
      // picker is open; no new user input, dialog or conversation change occurs.
      const previewTimer=[...f.timers.values()].find(t=>t.delay===350);
      assert(previewTimer);
      await previewTimer.fn();
      browse.resolve({cancelled:false,path:'/valid/picker-selection'});await pending;
      assert.equal(input.value,'/valid/picker-selection');
    } else {
    if(scenario==='settings_old_browse_after_reopen') {
      f.el('archive-cancel').listeners.click();
      await f.el('settings-bound').listeners.click();
    } else if(scenario==='settings_old_browse_after_cid_change') {
      f.sidecar.conversationId='another-current-conversation';
    } else throw Error('Unknown settings scenario');
    input.value='/latest/user-input';f.el('archive-root').listeners.input();
    browse.resolve({cancelled:false,path:'/obsolete/picker-selection'});await pending;
    assert.equal(input.value,'/latest/user-input','Late native result must preserve newer dialog/CID/input');
    }
    assert(!f.requests.some(r=>r.route.endsWith('/archiveApply')));
  }
} else if(scenario.startsWith('native_')) {
  let f;
  const source={...target(),navigation:{nativeHelperAvailable:true}};
  const r={ok:true,receipt:'native-uia-source-visible',requestId:'11'.repeat(16),
    conversationId:'original-source',userStep:37,layoutRestored:true,layout:'split'};
  f=await start({source:()=>source,api:async(route,body)=>{
    if(route.endsWith('/sourceNavigate')) return {state:'bound',requestId:body.requestId,sourceConversationId:'original-source'};
    if(route.endsWith('/navigationStatus')) {
      if(scenario==='native_unrelated_cid') f.sidecar.conversationId='unrelated-conversation';
      const receipt=scenario==='native_bad_step'?{...r,userStep:38}:
        scenario==='native_bad_restore'?{...r,layoutRestored:false}:
        scenario==='native_maximized'?{...r,layout:'maximized'}:
        scenario==='native_missing_layout'?{...r,layout:undefined}:r;
      return {state:'complete',receipt};
    }
    return {};
  }});
  assert.equal(f.el('h1'),null,'Header must actually be absent in this DOM fixture');
  f.el('canvas').setAttribute('aria-label','original canvas label');
  await f.callbacks.open('1');
  assert.equal(f.calls.length,0);assert.equal(f.el('canvas').getAttribute('aria-label'),'original canvas label');
  assert.equal(f.switches[0][0],'original-source');assert.equal(f.switches[0][1].openSidePanel,true);
  if(['native_bad_step','native_bad_restore','native_maximized','native_missing_layout'].includes(scenario)) {
    assert.equal(f.el('error').hidden,false);
    assert(f.requests.some(req=>req.route.endsWith('/navigationCancel')));
  } else if(scenario==='native_unrelated_cid') {
    assert(f.requests.some(req=>req.route.endsWith('/navigationCancel')),'Unrelated CID must cancel pending native navigation');
  } else assert.equal(f.el('error').hidden,true);
} else if(scenario==='supported_success') {
  const f=await start({navigate:async()=>receipt()});
  await f.callbacks.open('1');
  assert.deepEqual(f.calls,[['original-source',37]]);
  assert.equal(f.switches.length,0);assert.equal(f.el('error').hidden,true);
} else if(scenario==='unsupported_fallback') {
  const f=await start();const count=f.requests.length;
  f.callbacks.select('1');await settle();assert.equal(f.requests.length,count);
  await f.callbacks.open('1');assert.equal(f.calls.length,0);
  assert.equal(f.switches.length,1);assert.equal(f.switches[0][0],'original-source');
  assert.equal(f.switches[0][1].openSidePanel,false);
  assert.equal('stepIndex' in f.switches[0][1],false);assert.equal(f.el('error').hidden,false);
} else if(scenario==='sdk_rejection') {
  const f=await start({navigate:async()=>{throw Error('native paging failed');}});
  await f.callbacks.open('1');assert.equal(f.switches.length,0);assert.equal(f.el('error').hidden,false);
} else if(scenario==='malformed_receipt') {
  for(const bad of [{...receipt(),ok:false},{...receipt(),conversationId:'wrong'},
    {...receipt(),startStepIndex:38},{...receipt(),receipt:'ok-only'},
    {...receipt(),requestId:''},{...receipt(),paneSequence:0},{}]) {
    const f=await start({navigate:async()=>bad});await f.callbacks.open('1');
    assert.equal(f.el('error').hidden,false);assert.equal(f.switches.length,0);
  }
} else if(scenario==='timeout') {
  const f=await start({navigate:()=>new Promise(()=>{})});
  const pending=f.callbacks.open('1');await settle();
  const timeout=[...f.timers.values()].find(t=>t.delay===6000);assert(timeout);timeout.fn();
  await pending;assert.equal(f.el('error').hidden,false);assert.equal(f.switches.length,0);
  assert.equal([...f.timers.values()].some(t=>t.delay===6000),false);
} else if(scenario==='unverified_source') {
  for(const bad of [{...target(),mappingVerified:false},{...target(),nativeTurnStartStepIndex:'37'},
    {...target(),nativeTurnStartStepIndex:-1},{...target(),sourceConversationId:'../wrong'}]) {
    const f=await start({source:()=>bad,navigate:async()=>receipt()});await f.callbacks.open('1');
    assert.equal(f.calls.length,0);assert.equal(f.switches.length,0);assert.equal(f.el('error').hidden,false);
  }
} else if(scenario==='superseded_source') {
  const old=deferred();const f=await start({source:id=>id==='old'?old.promise:target('new-source',71),
    navigate:async(cid,step)=>receipt(cid,step)});
  const first=f.callbacks.open('old');await settle();await f.callbacks.open('new');
  old.resolve(target());await first;assert.deepEqual(f.calls,[['new-source',71]]);
} else if(scenario==='late_old_failure') {
  const old=deferred();const f=await start({source:id=>target(id==='old'?'old-source':'new-source'),
    navigate:cid=>cid==='old-source'?old.promise:Promise.resolve(receipt(cid))});
  const first=f.callbacks.open('old');await settle();await f.callbacks.open('new');
  old.reject(Error('stale failure'));await first;assert.equal(f.el('error').hidden,true);
} else if(scenario==='conversation_change') {
  const old=deferred();const f=await start({source:()=>old.promise,navigate:async()=>receipt()});
  const pending=f.callbacks.open('1');await settle();f.sidecar.conversationId='unrelated-conversation';
  old.resolve(target());await pending;assert.equal(f.calls.length,0);assert.equal(f.switches.length,0);
} else if(scenario==='unrelated_conversation_late_failure') {
  const old=deferred();const f=await start({navigate:()=>old.promise});
  const pending=f.callbacks.open('1');await settle();
  f.sidecar.conversationId='unrelated-conversation';
  old.reject(Error('obsolete failure from the previous conversation'));
  await pending;assert.equal(f.el('error').hidden,true);assert.equal(f.switches.length,0);
} else throw Error('Unknown scenario');
console.log(JSON.stringify({scenario,pass:true,scope:'controlled frontend contract, not actual navigation'}));
