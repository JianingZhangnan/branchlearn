// Synthetic child streams only; never starts a native helper or controls a UI.
import assert from 'node:assert/strict';
import { EventEmitter } from 'node:events';
import { PassThrough } from 'node:stream';
import { pathToFileURL } from 'node:url';
const { NativeNavigation } = await import(pathToFileURL(process.argv[2]));
const scenario = process.argv[3];
const owner = 'synthetic-owner', destination = 'synthetic-source';
const requestId = '1'.repeat(32);
const data = { conversationId: owner, nodeId: '3.1', requestId };
const context = { sessionDir: '/invented/session', cwd: process.cwd() };
const target = { sourceConversationId: destination, userStep: 101 };
const children = [];
const nav = new NativeNavigation({ binary: process.execPath, platform: 'win32', env: () => ({}),
  spawnChild(binary, args, options) {
    const child = new EventEmitter();
    child.stdout = new PassThrough(); child.stderr = new PassThrough(); child.stdin = new PassThrough();
    child.args = args; child.options = options; children.push(child);
    return child;
  } });
const emit = (event) => children.at(-1).stdout.write(JSON.stringify({ requestId, ...event }) + '\n');
const binding = { state: 'bound', conversationId: destination, hwnd: 17, pid: 42,
  processCreated: '123456789012345678',ownerConversationId:owner,inputPolicy:'pointer-motion-allowed-v1' };
const bound = (extra={}) => emit({...binding,...extra});
const receipt = (extra = {}) => emit({ state: 'complete', ok: true, receipt: 'native-uia-source-visible',
  conversationId: destination, userStep: 101, layoutRestored: true, layout: 'split', ...extra });
const close = () => { children.at(-1).stdout.end(); children.at(-1).emit('close', 0); };
const tick = () => new Promise(resolve => setImmediate(resolve));
if (scenario === 'reject_client_target') {
  for (const key of ['hwnd', 'pid', 'ordinal', 'total', 'sourceConversationId', 'userStep', 'assistantStep']) {
    await assert.rejects(nav.begin({ ...data, [key]: 999 }, context, target), /resolved from the archive/);
  }
  assert.equal(children.length, 0);
} else if (scenario === 'bound_and_owner') {
  const starting = nav.begin(data, context, target); bound();
  assert.equal((await starting).sourceConversationId, destination);
  assert.deepEqual(children[0].args, ['run', context.sessionDir, '3.1', '--owner', owner, '--request', requestId]);
  assert.equal(children[0].options.windowsHide, true);
  const metadata=nav.status(data);
  assert.equal(metadata.boundWindow.hwnd,17);
  assert.equal(metadata.boundWindow.ownerConversationId,owner);
  assert.match(metadata.helperSha256,/^[a-f0-9]{64}$/);
  assert.throws(() => nav.status({ ...data, conversationId: 'unrelated' }), /Unknown/);
  receipt(); await tick();
  assert.equal(nav.status({ ...data, conversationId: destination }).state, 'complete');
  close();
  await assert.rejects(nav.begin(data, context, target), /reused/);
} else if (['wrong_step_or_restore', 'maximized_receipt', 'missing_layout'].includes(scenario)) {
  const starting = nav.begin(data, context, target); bound(); await starting;
  receipt(scenario === 'maximized_receipt' ? { layout: 'maximized' } :
    scenario === 'missing_layout' ? { layout: undefined } : { userStep: 100, layoutRestored: false }); await tick();
  const status = nav.status(data);
  assert.equal(status.state, 'failed');
  assert.equal(status.reason, 'helper-position-receipt-mismatch'); close();
} else if (scenario === 'wrong_request') {
  const starting = nav.begin(data, context, target);
  emit({ state: 'bound', requestId: '2'.repeat(32), conversationId: destination, hwnd: 1, pid: 2, processCreated: '3' });
  await assert.rejects(starting); assert.equal(nav.status(data).state, 'failed'); close();
} else if (scenario === 'exit_without_receipt') {
  const starting = nav.begin(data, context, target); bound(); await starting; close();
  assert.equal(nav.status(data).state, 'failed');
  assert.equal(nav.status(data).reason, 'helper-exited-without-receipt');
} else if (scenario === 'cancel_prevents_success') {
  const starting = nav.begin(data, context, target); bound(); await starting;
  nav.cancel(data); receipt(); await tick();
  assert.equal(nav.status(data).state, 'failed');
  assert.equal(children[0].stdin.writableEnded, true); close();
} else if (scenario === 'supersede_waits_for_exit') {
  const starting = nav.begin(data, context, target); bound(); await starting;
  const secondData = { ...data, requestId: '2'.repeat(32) };
  const second = nav.begin(secondData, context, target);
  await tick(); assert.equal(children.length, 1); assert.equal(children[0].stdin.writableEnded, true);
  close(); await tick(); assert.equal(children.length, 2);
  bound({requestId:secondData.requestId});
  await second;
  emit({ state: 'failed', requestId: secondData.requestId, error: 'synthetic-stop', layoutRestored: true }); close();
} else if (scenario === 'obsolete_input_policy' || scenario==='wrong_binding_owner') {
  const starting=nav.begin(data,context,target);
  bound(scenario==='obsolete_input_policy'?{inputPolicy:'get-last-input-info'}:{ownerConversationId:'unrelated'});
  await assert.rejects(starting,/定位组件|update/i);
  assert.equal(nav.status(data).reason,'helper-input-policy-mismatch');
  assert.equal(children[0].stdin.writableEnded,true);close();
} else if (scenario === 'input_classification_diagnostic') {
  const starting=nav.begin(data,context,target);bound();await starting;
  emit({state:'failed',error:'navigation cancelled: mouse wheel',failedPhase:'verify-position',layoutRestored:true,
    inputObservation:{policy:'pointer-motion-allowed-v1',pointerMoves:18,intervention:'mouse-wheel'}});
  await tick();const status=nav.status(data);
  assert.equal(status.phase,'verify-position');assert.equal(status.inputObservation.intervention,'mouse-wheel');
  assert.equal(status.inputObservation.pointerMoves,18);assert(status.error.includes('已取消'));close();
} else if (scenario === 'close_prevents_new_work') {
  await nav.close(); await assert.rejects(nav.begin(data, context, target)); assert.equal(children.length, 0);
} else throw new Error('unknown scenario');
await nav.close();
console.log(JSON.stringify({ pass: true, scenario }));
