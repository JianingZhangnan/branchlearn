// Isolated caller semantics from actual app source; not actual renderer acceptance.
import assert from "node:assert/strict";
import {readFileSync, writeFileSync} from "node:fs";
import vm from "node:vm";
const app = readFileSync(new URL("../agy-plugin/sidecars/tree/app.js", import.meta.url), "utf8");
const start = app.indexOf("  async function openNode("), end = app.indexOf("  async function mutate(", start);
assert(start > 0 && end > start);
const fn = app.slice(start, end);
const target = {mappingVerified: true, sourceConversationId: "source", nativeTurnStartStepIndex: 80};
const ack = {ok: true, receipt: "native-scroll-highlight", conversationId: "source", startStepIndex: 80, requestId: "request_1", paneSequence: 1};
const defer = () => {let resolve, reject; const promise = new Promise((a,b) => {resolve=a; reject=b;}); return {promise,resolve,reject};};
function environment({api = async () => target, navigate = async () => ack} = {}) {
  const errors = [], calls = [], timers = new Set(), element = {hidden: false};
  let cid = "owner";
  const ui = {toggleConversation(...args) {calls.push(["fallback", ...args]);}};
  if (navigate) ui.navigateToStep = (...args) => {calls.push(["step", ...args]); return navigate(...args);};
  const context = {window: {sidecar: {ui}}, api, selected: "1", current: () => cid,
    error: e => errors.push(e.message), $: () => element,
    setTimeout: cb => {timers.add(cb); return cb;}, clearTimeout: cb => timers.delete(cb)};
  vm.createContext(context);
  vm.runInContext(`let navigationGeneration=0,navigationDestination="";${fn};globalThis.open=openNode;`, context);
  return {open: context.open, errors, calls, element, timers, setCID(value) {cid=value;}};
}
const checks = [];
const tick = () => new Promise(resolve => setImmediate(resolve));
async function check(name, fn) {await fn(); checks.push(name);}
await check("only verified correlated native scroll/highlight receipt completes", async () => {
  const e=environment(); assert.equal((await e.open("1")).requestId, ack.requestId);
  assert.equal(e.calls[0][1], "source"); assert.equal(e.calls[0][2], 80);
  assert.equal(e.element.hidden, true); assert.equal(e.timers.size, 0);
});
await check("old SDK conversation-only fallback never completes exact position", async () => {
  const e=environment({navigate: null}); assert.equal(await e.open("1"), undefined);
  assert.equal(e.calls[0][0], "fallback"); assert.equal(e.calls[0][2].openSidePanel, false);
  assert.equal(e.errors.length, 1);
});
await check("invalid source mapping cannot call any navigation", async () => {
  for(const value of [{...target,mappingVerified:false},{...target,sourceConversationId:1},{...target,nativeTurnStartStepIndex:-1}]) {
    const e=environment({api:async()=>value}); await e.open("1"); assert.equal(e.calls.length,0); assert.equal(e.errors.length,1);
  }
});
await check("wrong CID/step/receipt/request/pane or false status cannot complete", async () => {
  for(const value of [{...ack,conversationId:"wrong"},{...ack,startStepIndex:2},{...ack,receipt:"switched"},{...ack,requestId:""},{...ack,paneSequence:0},{...ack,ok:false}]) {
    const e=environment({navigate:async()=>value}); assert.equal(await e.open("1"),undefined); assert.equal(e.errors.length,1); assert.equal(e.element.hidden,false);
  }
});
await check("host rejection does not fallback or clear failure", async () => {
  const e=environment({navigate:async()=>{throw new Error("superseded");}}); await e.open("1");
  assert.equal(e.calls.length,1); assert.equal(e.errors[0],"superseded"); assert.equal(e.element.hidden,false);
});
await check("app timeout rejects a hanging/late SDK without later success", async () => {
  const delayed=defer(),e=environment({navigate:()=>delayed.promise}); const result=e.open("1"); await tick();
  for(const cb of e.timers) cb(); await result; delayed.resolve(ack); await tick();
  assert.equal(e.errors.length,1); assert.equal(e.element.hidden,false); assert.equal(e.timers.size,0);
});
await check("stale sourceTarget response never initiates navigation", async () => {
  const delayed=defer(),e=environment({api:()=>delayed.promise}); const result=e.open("1"); e.setCID("other"); delayed.resolve(target); await result;
  assert.equal(e.calls.length,0); assert.equal(e.errors.length,0);
});
await check("superseded open cannot claim a newer open or report old failure", async () => {
  const first=defer();let count=0;const e=environment({navigate:()=>++count===1?first.promise:Promise.resolve(ack)});
  const old=e.open("1");await tick();assert.equal((await e.open("2")).receipt,ack.receipt);
  first.reject(new Error("old timeout"));await old;assert.equal(e.errors.length,0);
});
await check("expected cross-conversation arrival accepts ACK; unrelated context rejects", async () => {
  for(const cid of ["source","third"]) {
    const delayed=defer(),e=environment({navigate:()=>delayed.promise}); const result=e.open("1");await tick();e.setCID(cid);delayed.resolve(ack);
    assert.equal(!!(await result),cid==="source");assert.equal(e.errors.length,0);
  }
});
const path=".local-check/sidebar-navigation-check.json";
writeFileSync(path,JSON.stringify({checks,actualRendererValidated:false},null,2));
console.log(JSON.stringify({pass:true,checks:checks.length,report:path}));
