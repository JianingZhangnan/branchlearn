// Invented command receipts only. No filesystem mutation, picker or process launch.
import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';
const {ArchiveSettings}=await import(pathToFileURL(process.argv[2]));
const scenario=process.argv[3];
const owner='invented-owner';
const root='/invented/selected-root';
const nativePlan={format:2,config_exists:false,config_path:'/private/config.json',
  config_sha256:'a'.repeat(64),sessions:[{source:'/private/source',files:[]}],archive_root:root};
const summary={valid:true,needsMigration:true,sessionsCount:2,notesCount:4,filesCount:8,archiveRoot:root};
const calls=[];
let clock=10000,applyFailure=false,applyHold=null,pickerCancelled=true,previewHold=null;
const run=async(args,cwd,options={})=>{
  calls.push({args,options});
  if(args[0]==='pick-folder') return {cancelled:pickerCancelled,...(!pickerCancelled?{path:root}:{})};
  if(args[1]==='settings') return {archiveRoot:root};
  if(args[1]==='preview') {
    if(previewHold) await previewHold;
    return {summary,plan:nativePlan};
  }
  if(args[1]==='migrate-apply') {
    if(applyHold) await applyHold;
    if(applyFailure) throw Error('synthetic source/config hash drift');
    return {configured:true,archiveRoot:root};
  }
  throw Error('Unexpected command');
};
const make=(platform='linux')=>new ArchiveSettings({run,binary:process.execPath,native:process.execPath,
  home:'/private/application-home',platform,now:()=>clock});
const service=make();
const preview=()=>service.plan({conversationId:owner,archiveRoot:root},['/invented/workspace']);
const appliedCalls=()=>calls.filter(c=>c.args[1]==='migrate-apply');
if(scenario==='opaque_exact_plan_and_replay') {
  const receipt=await preview();
  assert.equal(receipt.sessionsCount,2);
  assert.equal(receipt.notesCount,4);
  assert.equal(typeof receipt.planId,'string');
  assert(receipt.planId.length>=32);
  assert(receipt.expiresAt>clock);
  assert(!JSON.stringify(receipt).includes('/private/'));
  for(const field of ['plan','config_path','source','backupDir']) assert.equal(receipt[field],undefined);
  await service.apply({conversationId:owner,planId:receipt.planId});
  assert.deepEqual(JSON.parse(appliedCalls()[0].options.stdin),nativePlan);
  assert.deepEqual(calls[0].args,['archive','preview',root,'--workspace','/invented/workspace']);
  await assert.rejects(service.apply({conversationId:owner,planId:receipt.planId}));
  assert.equal(appliedCalls().length,1);
} else if(scenario==='expiry_owner_and_restart') {
  let receipt=await preview();
  clock=receipt.expiresAt+1;
  await assert.rejects(service.apply({conversationId:owner,planId:receipt.planId}));
  receipt=await preview();
  await assert.rejects(service.apply({conversationId:'other-owner',planId:receipt.planId}));
  receipt=await preview();
  service.close();
  await assert.rejects(make().apply({conversationId:owner,planId:receipt.planId}));
  assert.equal(appliedCalls().length,0);
} else if(scenario==='client_paths_and_hash_failure_do_not_replan') {
  const receipt=await preview();
  for(const field of ['plan','backupDir','configPath','archiveRoot','source'])
    await assert.rejects(service.apply({conversationId:owner,planId:receipt.planId,[field]:'/invented/evil'}));
  assert.equal(appliedCalls().length,0);
  applyFailure=true;
  await assert.rejects(service.apply({conversationId:owner,planId:receipt.planId}),/preview|预览/);
  assert.equal(calls.filter(c=>c.args[1]==='preview').length,1,'A failed apply must not silently regenerate a plan');
  await assert.rejects(service.apply({conversationId:owner,planId:receipt.planId}));
  assert.equal(appliedCalls().length,1);
} else if(scenario==='concurrent_apply_keeps_other_confirmation_pending') {
  const first=await preview();
  const second=await service.plan({conversationId:'other-owner',archiveRoot:root},[]);
  let release;
  applyHold=new Promise(resolve=>release=resolve);
  const pending=service.apply({conversationId:owner,planId:first.planId});
  await assert.rejects(service.apply({conversationId:'other-owner',planId:second.planId}));
  release();await pending;applyHold=null;
  await service.apply({conversationId:'other-owner',planId:second.planId});
  assert.equal(appliedCalls().length,2);
} else if(scenario==='new_owner_preview_invalidates_old_confirmation') {
  const first=await preview(),second=await preview();
  await assert.rejects(service.apply({conversationId:owner,planId:first.planId}));
  assert.equal(appliedCalls().length,0);
  await service.apply({conversationId:owner,planId:second.planId});
  assert.equal(appliedCalls().length,1);
} else if(scenario==='out_of_order_preview') {
  let release;
  previewHold=new Promise(resolve=>release=resolve);
  const delayed=preview();
  // Attach rejection handling before completing the newer response.
  const rejected=assert.rejects(delayed);
  previewHold=null;
  const latest=await preview();
  release();await rejected;
  await service.apply({conversationId:owner,planId:latest.planId});
  assert.equal(appliedCalls().length,1);
} else if(scenario==='picker_cancel_and_nonwindows_fallback') {
  assert.equal((await service.settings()).nativePickerAvailable,false);
  const fallback=await service.browse();
  assert.equal(fallback.supported,false);
  assert.equal(calls.filter(c=>c.args[0]==='pick-folder').length,0);
  const windows=make('win32');
  assert.equal((await windows.settings()).nativePickerAvailable,true);
  assert.deepEqual(await windows.browse(),{cancelled:true});
  pickerCancelled=false;
  assert.deepEqual(await windows.browse(),{cancelled:false,path:root});
  assert.equal(calls.filter(c=>c.args[1]==='migrate-apply').length,0);
} else throw Error('Unknown scenario');
service.close();
console.log(JSON.stringify({pass:true,scenario}));
