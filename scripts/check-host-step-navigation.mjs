// Controlled adaptation fixture, outside tests/ (owned by independent QA).
// Executes the GENERATED bridge/SDK and the hash-pinned host's actual xxd,
// h_a and UOc functions. No browser, installed host, draft or config is opened.
import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import vm from "node:vm";
import { createHostStepBridge } from "./host-step-bridge.mjs";

const base = process.argv[4] || ".local-check/host-step-navigation-review-110e7498";
const [hostFile = `${base}/main.proposal.js`, sdkFile = `${base}/preload.proposal.js`] = process.argv.slice(2);
const host = readFileSync(hostFile, "utf8"), sdk = readFileSync(sdkFile, "utf8");
const receipt = JSON.parse(readFileSync(`${base}/receipt.json`, "utf8"));
const sha = s => createHash("sha256").update(s).digest("hex");
assert.equal(sha(host), receipt.proposalHostSha256);
assert.equal(sha(sdk), receipt.proposalSdkSha256);
assert.equal(sha(readFileSync(new URL("./host-step-bridge.mjs", import.meta.url))), receipt.bridgeSourceSha256);
assert.equal(sha(readFileSync(new URL("./host-step-integration-plan.json", import.meta.url))), receipt.integrationPlanSha256);
assert(host.includes(`(${createHostStepBridge.toString().replace(/\r\n/g, "\n")})(window)`));
const between = (text, start, end) => {
  const p = text.indexOf(start);
  assert(p >= 0 && text.indexOf(start, p + 1) < 0, `unique start ${start}`);
  const q = text.indexOf(end, p + start.length);
  assert(q > p, `end ${end}`);
  return text.slice(p, q);
};
const helper = between(host, "var BLNativeTimeline =", "function UOc(a=!0)");
const native = between(host, "var xxd=", "function yxd(");
const focus = between(host, "function h_a(a,b,c){var d=a.multiConvoLayout", "function i_a(");
const dispatcher = between(host, "function UOc(a=!0)", ";const VOc=");
const switcher = between(host, "var IR=()=>", ",FQb=");
const router = between(host, "var BPb=()=>", ";function uR(");
const sdkMethod = between(sdk, "      navigateToStep(conversationId, startStepIndex) {", "      toggleConversation(conversationId, options) {");

class Clock {
  now = 0; next = 0; jobs = new Map();
  setTimeout = (fn, ms) => { const id = ++this.next; this.jobs.set(id, {at: this.now + ms, fn}); return id; };
  clearTimeout = id => this.jobs.delete(id);
  requestAnimationFrame = fn => this.setTimeout(fn, 16);
  cancelAnimationFrame = this.clearTimeout;
  advance(ms) {
    const end = this.now + ms;
    for (;;) {
      const job = [...this.jobs].filter(([, j]) => j.at <= end).sort((a, b) => a[1].at - b[1].at || a[0] - b[0])[0];
      if (!job) break;
      this.now = job[1].at; this.jobs.delete(job[0]); job[1].fn();
    }
    this.now = end;
  }
}
function environment() {
  const clock = new Clock(), log = [], replies = [], listeners = new Set(), panes = [], dispatches = [];
  // Writes throw: fixture navigation may not edit a draft, composer or context.
  const drafts = Object.freeze({a: "unsent A", b: "未发送 B"});
  const forbidden = new Proxy({}, {set() { throw new Error("draft/context write"); }});
  const protectedDrafts = new Proxy(drafts, {set() {throw new Error("draft write");}, deleteProperty() {throw new Error("draft delete");}});
  const state = {drafts: protectedDrafts, composer: forbidden,
    sidePanel: {conversationPanes: {}}, multiConvoLayout: {rootNode: {type: "pane", id: "a", cascadeId: "a"}, focusedPaneId: "a"}};
  const store = {getState: () => state};
  let renderer;
  const F = Object.fromEntries(["useRef", "useMemo", "useCallback", "useState", "useLayoutEffect", "useEffect"].map(k => [k, (...args) => renderer[k](...args)]));
  F.createElement = (_type, props) => props.value;
  const window = {...clock, setTimeout: clock.setTimeout, clearTimeout: clock.clearTimeout,
    requestAnimationFrame: clock.requestAnimationFrame, cancelAnimationFrame: clock.cancelAnimationFrame,
    addEventListener: (_type, cb) => listeners.add(cb), removeEventListener: (_type, cb) => listeners.delete(cb)};
  const noop = () => () => {};
  const routes = [], actions = [];
  const sandbox = {window, document: {querySelectorAll: () => [{contentWindow: source}]},
    setTimeout: clock.setTimeout, clearTimeout: clock.clearTimeout, F,
    nG: noop, Gl: () => store, vxd: {Provider: {}},
    uk(value) { const ref = F.useRef(value); ref.current = value; return ref; },
    l6: (sections, step) => sections.elements.get(step), Ef: () => false, wp: () => false,
    up: () => log.push("announce"), wxd: () => 0,
    tB(root, cid) { return root?.type === "pane" ? (root.cascadeId === cid ? root : undefined) : root?.children.map(c => sandbox.tB(c, cid)).find(Boolean); },
    vo: () => ({projectsStateProvider: {getState: () => []}, updateProject() {throw new Error("unexpected project edit");}}),
    APb: () => undefined, EQb: (_state, cid) => `project-${cid}`, $i: () => false, $o: () => undefined,
    k_a: payload => ({factory: "k_a", payload}), nBa: payload => ({factory: "nBa", payload}),
    jo: () => route => {routes.push({params: route.params, search: route.search({q: "old search", tab: "overview"})}); log.push(`open:${route.params.cascadeId}`);},
    rk: () => ({get: () => undefined}), $l: () => ({buildLocation: () => ({pathname: "/fixture"})}), xPb: noop, rPb: () => false,
    SOc: () => "plugin://fixture", Y0: noop, Z0: noop, GR: noop, zPb: noop, DQb: noop,
    TR: noop, lRb: noop, kRb: noop, CP: () => [], oR: noop, qRb: noop, eQ: noop,
    Hl: () => action => {assert(["k_a", "nBa"].includes(action.factory)); actions.push(action);}, OOc: noop,
    draft: forbidden, composer: forbidden, context: forbidden, console,
  };
  const source = {postMessage: message => { log.push(`ack:${message.payload.ok}`); replies.push(message.payload); }};
  vm.createContext(sandbox);
  vm.runInContext(helper + focus + native + router + ";" + switcher + ";", sandbox);
  // Capture the actual validated sidecar dispatcher, using its actual iframe
  // source-window check. Other installed sidecar actions remain uninvoked.
  renderer = {useEffect: fn => fn(), useRef: value => ({current: value}), useCallback: fn => fn};
  vm.runInContext(dispatcher + ";UOc();", sandbox);
  const bridge = vm.runInContext("BLNativeTimeline", sandbox);
  const register = bridge.register;
  bridge.register = (owner, cid, ready, navigate) => register(owner, cid, ready, (step, ticket) => {
    dispatches.push({step, ticket, navigate}); return navigate(step, ticket);
  });
  let requestId = 0;
  function request(cid, step, suppliedSource = source, id = `request_${++requestId}`) {
    for (const cb of listeners) cb({source: suppliedSource, data: {type: "navigate-conversation-step", payload: {
      conversationId: cid, startStepIndex: step, requestId: id,
    }}});
    return id;
  }
  function setLayout(entries, focused) {
    state.multiConvoLayout = {rootNode: entries.length === 1 ? entries[0] : {type: "split", children: entries}, focusedPaneId: focused};
  }
  function mount(cid, {steps = [0, 2, 80], loaded = [0], visible = true} = {}) {
    const cells = [], effects = []; let index = 0;
    const hooks = {
      useRef(value) { const i = index++; return cells[i] ??= {current: value}; },
      useMemo(fn, deps) {
        const i = index++, old = cells[i];
        if (!old || deps.some((d, j) => !Object.is(d, old.deps[j]))) cells[i] = {deps, value: fn()};
        return cells[i].value;
      },
      useCallback(fn, deps) { return this.useMemo(() => fn, deps); },
      useState(value) { const i = index++; if (!cells[i]) cells[i] = {value}; return [cells[i].value, v => {cells[i].value = v;}]; },
      useLayoutEffect(fn, deps) {
        const i = index++, old = cells[i];
        if (!old || deps.some((d, j) => !Object.is(d, old.deps[j]))) effects.push(() => {old?.cleanup?.(); cells[i] = {deps, cleanup: fn()};});
      },
      useEffect(fn, deps) { this.useLayoutEffect(fn, deps); },
    };
    const element = step => ({getBoundingClientRect: () => ({top: step + 20}),
      querySelector() { return this; }, animate() { log.push(`highlight:${cid}:${step}`); return {cancel() {}}; }});
    const sections = {elements: new Map(loaded.map(s => [s, element(s)])), startStepIndexByElement: new Map()};
    const viewport = {isConnected: true, clientHeight: visible ? 400 : 0, scrollTop: 0,
      getBoundingClientRect: () => ({top: 0}), scrollTo() { log.push(`scroll:${cid}`); }};
    const props = {enabled: true, conversationId: cid, turns: steps.map(startStepIndex => ({startStepIndex})),
      fetchTurns() {}, trajectorySlice: {}, sections, autoScrollRef: {current: {viewportRef: {current: viewport}, stopAutoScroll() { log.push(`stop-auto:${cid}`); }}},
      navigateTo: step => log.push(`page:${cid}:${step}`), children: null};
    const pane = {props, viewport, sections,
      render() { renderer = hooks; index = 0; this.value = sandbox.xxd(props); effects.splice(0).forEach(fn => fn()); },
      load(step) { sections.elements.set(step, element(step)); props.trajectorySlice = {}; this.render(); },
      unmount() { for (const c of cells) c?.cleanup?.(); viewport.isConnected = false; },
    };
    panes.push(pane); pane.render(); return pane;
  }
  return {clock, log, replies, source, request, mount, setLayout, state, drafts, bridge, sandbox, listeners, panes, dispatches, routes, actions};
}

const results = [];
async function check(name, fn) { await fn(); results.push({name, pass: true}); }
const ok = e => assert.equal(e.replies.at(-1)?.ok, true);
const error = (e, text) => assert.equal(e.replies.at(-1)?.error, text);
await check("same conversation: ack strictly follows native scroll/highlight", () => {
  const e = environment(); e.mount("a"); e.request("a", 0); assert.equal(e.replies.length, 0); e.clock.advance(16); ok(e);
  assert(e.log.indexOf("scroll:a") < e.log.indexOf("highlight:a:0"));
  assert(e.log.indexOf("highlight:a:0") < e.log.indexOf("ack:true"));
  assert.deepEqual(e.drafts, {a: "unsent A", b: "未发送 B"});
});
await check("deep history: native pager then pending-load N scroll/highlight receipt", () => {
  const e = environment(), p = e.mount("a"); e.request("a", 80); e.clock.advance(16);
  assert(e.log.includes("page:a:80")); assert.equal(e.replies.length, 0);
  p.load(80); ok(e); assert(e.log.includes("highlight:a:80")); e.clock.advance(6000); assert.equal(e.replies.length, 1);
});
await check("cross conversation: old/inactive mounted target cannot service before native focus", () => {
  const e = environment(); e.mount("a"); const b = e.mount("b"); e.request("b", 80); e.clock.advance(32);
  assert(!e.log.includes("page:b:80")); assert.equal(e.replies.length, 0);
  e.setLayout([{type: "pane", id: "b", cascadeId: "b"}], "b"); e.clock.advance(16);
  assert(e.log.includes("page:b:80")); b.load(80); ok(e);
  assert.equal(e.routes[0].params.cascadeId, "b"); assert.equal(e.routes[0].search.project, "project-b");
  assert(!("q" in e.routes[0].search)); assert.equal(e.actions.length, 2);
  assert.deepEqual(e.drafts, {a: "unsent A", b: "未发送 B"});
});
await check("unknown exact start is rejected, never rounded to a neighboring turn", () => {
  const e = environment(); e.mount("a"); e.request("a", 79); e.clock.advance(16); error(e, "exact-turn-start-not-found");
});
await check("same-step supersede: old ticket cannot acknowledge successor", () => {
  const e = environment(), p = e.mount("a"); e.request("a", 80); e.clock.advance(16);
  const stale = e.dispatches[0]; e.request("a", 80); error(e, "superseded");
  assert.equal(stale.navigate(80, stale.ticket), false);
  e.bridge.complete(stale.ticket, 80); assert.equal(e.replies.length, 1);
  p.load(80); assert.equal(e.replies.length, 1); assert(!e.log.includes("scroll:a"));
  e.clock.advance(16); ok(e); assert.equal(e.replies.length, 2);
  // Even after the successor succeeds, old callbacks cannot claim it.
  e.bridge.complete(stale.ticket, 80); assert.equal(e.replies.length, 2);
});
await check("cross-CID request supersedes globally because host foreground is shared", () => {
  const e = environment(), a = e.mount("a"); e.request("a", 80); e.clock.advance(16); e.request("b", 0);
  error(e, "superseded"); a.load(80); assert(!e.log.includes("scroll:a"));
  e.setLayout([{type: "pane", id: "b", cascadeId: "b"}], "b"); e.mount("b"); e.clock.advance(16); ok(e);
});
await check("timeout: late native page cannot scroll/highlight or emit second receipt", () => {
  const e = environment(), p = e.mount("a"); e.request("a", 80); e.clock.advance(5000); error(e, "native-navigation-timeout");
  p.load(80); e.clock.advance(1000); assert.equal(e.replies.length, 1); assert(!e.log.includes("scroll:a"));
});
await check("unmount/remount: pinned request fails instead of rebinding stale completion", () => {
  const e = environment(), old = e.mount("a"); e.request("a", 80); e.clock.advance(16); old.unmount();
  error(e, "navigation-pane-unmounted"); e.mount("a", {loaded: [80]}); e.clock.advance(32); assert.equal(e.replies.length, 1);
  e.request("a", 80); e.clock.advance(16); ok(e);
});
await check("same-CID visible multi-pane fails closed, never Map-overwrites a pane", () => {
  const e = environment(); e.mount("a"); e.mount("a"); e.request("a", 0); e.clock.advance(16);
  error(e, "ambiguous-native-panes"); assert(!e.log.includes("scroll:a"));
});
await check("hidden stale same-CID pane excluded; current callback survives native rerender", () => {
  const e = environment(); e.mount("a", {visible: false}); const p = e.mount("a"); p.props.turns = [{startStepIndex: 80}]; p.render();
  e.request("a", 80); e.clock.advance(16); p.load(80); ok(e);
});
await check("pending native page survives turns/callback refresh without unregister/rebind", () => {
  const e = environment(), p = e.mount("a"); e.request("a", 80); e.clock.advance(16);
  p.props.turns = [...p.props.turns]; p.props.navigateTo = () => {throw new Error("must not dispatch again");}; p.render();
  assert.equal(e.replies.length, 0); p.load(80); ok(e); assert.equal(e.dispatches.length, 1);
});
await check("a newly ambiguous pane set invalidates pending completion before scroll", () => {
  const e = environment(), p = e.mount("a"); e.request("a", 80); e.clock.advance(16); e.mount("a");
  p.load(80); assert(!e.log.includes("scroll:a")); e.clock.advance(16); error(e, "ambiguous-native-panes");
});
await check("missing foreground evidence and disconnected viewports cannot service", () => {
  const e = environment(), p = e.mount("a"); e.state.multiConvoLayout.rootNode = {type: "pane", cascadeId: "_new"};
  e.request("a", 0); e.clock.advance(32); assert.equal(e.dispatches.length, 0);
  e.setLayout([{type: "pane", id: "a", cascadeId: "a"}], "a"); p.viewport.isConnected = false;
  e.clock.advance(5000); error(e, "native-navigation-timeout"); assert(!e.log.includes("scroll:a"));
});
await check("different-CID multi-pane: only native focused pane is eligible", () => {
  const e = environment(); e.mount("a"); e.mount("b");
  e.setLayout([{type: "pane", id: "a", cascadeId: "a"}, {type: "pane", id: "b", cascadeId: "b"}], "b");
  e.request("b", 0); e.clock.advance(16); ok(e); assert(!e.log.includes("scroll:a"));
});
await check("focus loss invalidates pending native completion", () => {
  const e = environment(), p = e.mount("a"); e.request("a", 80); e.clock.advance(16);
  e.setLayout([{type: "pane", id: "b", cascadeId: "b"}], "b"); p.load(80); assert(!e.log.includes("scroll:a"));
  e.clock.advance(16); error(e, "navigation-target-deactivated");
});
await check("native user timeline navigation supersedes bridge pager request", () => {
  const e = environment(), p = e.mount("a"); e.request("a", 80); e.clock.advance(16); p.value.jumpTo(0);
  error(e, "native-user-navigation"); const count = e.log.filter(x => x === "scroll:a").length;
  p.load(80); assert.equal(e.log.filter(x => x === "scroll:a").length, count); assert.equal(e.replies.length, 1);
});
await check("existing host source-window validation rejects non-sidecar sender", () => {
  const e = environment(); e.mount("a"); e.request("a", 0, {postMessage() {throw new Error("untrusted reply");}});
  e.clock.advance(6000); assert.equal(e.log.length, 0); assert.equal(e.replies.length, 0);
});
await check("duplicate dispatchers/request IDs open and acknowledge only once", () => {
  const e = environment(); e.mount("a"); const id = e.request("a", 0); e.request("a", 0, e.source, id); e.clock.advance(16);
  e.request("a", 0, e.source, id); e.clock.advance(6000); assert.equal(e.replies.length, 1);
  assert.equal(e.log.filter(x => x === "open:a").length, 1);
});
await check("invalid payload is inert; native switch failure acknowledged once", () => {
  const e = environment(); e.request("a", -1); e.clock.advance(6000); assert.equal(e.log.length, 0);
  e.bridge.request(e.source, {requestId: "bad_cid", startStepIndex: 0}, () => {throw new Error("invalid cid opened");});
  e.bridge.request(e.source, {conversationId: "a", startStepIndex: 0}, () => {throw new Error("invalid id opened");});
  e.bridge.request(e.source, {requestId: "throws", conversationId: "a", startStepIndex: 0}, () => {throw new Error("switch");});
  error(e, "conversation-switch-failed"); e.clock.advance(6000); assert.equal(e.replies.length, 1);
});
await check("native pager failure or closed source cannot produce success/repeated execution", () => {
  const e = environment(), p = e.mount("a"); p.props.navigateTo = () => {throw new Error("pager");}; p.render();
  e.request("a", 80); e.clock.advance(16); error(e, "native-navigation-failed");
  p.load(80); assert(!e.log.includes("scroll:a")); assert.equal(e.replies.length, 1);
  const closed = {postMessage() {throw new Error("closed");}};
  e.bridge.request(closed, {requestId: "closed", conversationId: "a", startStepIndex: 0}, () => {});
  e.clock.advance(6000); assert.equal(e.replies.length, 1);
});
await check("SDK validates parent + request/CID/step correlation, resolves once and cleans listener", async () => {
  const clock = new Clock(), listeners = new Set(); let sent;
  const parent = {postMessage: message => {sent = message;}};
  const window = {parent, setTimeout: clock.setTimeout, clearTimeout: clock.clearTimeout,
    addEventListener: (_, cb) => listeners.add(cb), removeEventListener: (_, cb) => listeners.delete(cb)};
  const method = vm.runInNewContext(`({${sdkMethod}}).navigateToStep`, {window, Date, Math});
  const promise = method("a", 80); let resolved = false; promise.then(() => {resolved = true;});
  const payload = {...sent.payload, ok: true};
  for (const [source, result] of [[{}, payload], [parent, {...payload, requestId: "wrong"}], [parent, {...payload, conversationId: "b"}], [parent, {...payload, startStepIndex: 0}]])
    for (const cb of listeners) cb({source, data: {type: "navigate-conversation-step-result", payload: result}});
  await Promise.resolve(); assert.equal(resolved, false);
  for (const cb of listeners) cb({source: parent, data: {type: "navigate-conversation-step-result", payload}});
  await promise; assert.equal(listeners.size, 0); assert.equal(clock.jobs.size, 0);
  const rejected = method("a", 2); const handled = assert.rejects(rejected, /no responding/); clock.advance(5500); await handled;
  assert.equal(listeners.size, 0); await assert.rejects(method("a", -1), /Invalid/);
  await assert.rejects(method(undefined, 0), /Invalid/);
});
await check("SDK host error and post failure both reject and release timeout/listener", async () => {
  const clock = new Clock(), listeners = new Set(); let sent;
  const parent = {postMessage: message => {sent = message;}};
  const window = {parent, setTimeout: clock.setTimeout, clearTimeout: clock.clearTimeout,
    addEventListener: (_, cb) => listeners.add(cb), removeEventListener: (_, cb) => listeners.delete(cb)};
  const method = vm.runInNewContext(`({${sdkMethod}}).navigateToStep`, {window, Date, Math});
  const promise = method("a", 0), handled = assert.rejects(promise, /superseded/);
  for (const cb of listeners) cb({source: parent, data: {type: "navigate-conversation-step-result", payload: {...sent.payload, ok: false, error: "superseded"}}});
  await handled; assert.equal(listeners.size, 0); assert.equal(clock.jobs.size, 0);
  parent.postMessage = () => {throw new Error("closed parent");};
  await assert.rejects(method("a", 0), /closed parent/); assert.equal(listeners.size, 0); assert.equal(clock.jobs.size, 0);
});
await check("end-to-end generated SDK -> validated host -> native pager -> correlated Promise", async () => {
  const e = environment(), listeners = new Set(); e.mount("a");
  const parent = {postMessage: ({payload: p}) => e.request(p.conversationId, p.startStepIndex, e.source, p.requestId)};
  const window = {parent, setTimeout: e.clock.setTimeout, clearTimeout: e.clock.clearTimeout,
    addEventListener: (_, cb) => listeners.add(cb), removeEventListener: (_, cb) => listeners.delete(cb)};
  const originalReply = e.source.postMessage;
  e.source.postMessage = message => {originalReply(message); for (const cb of listeners) cb({source: parent, data: message});};
  const method = vm.runInNewContext(`({${sdkMethod}}).navigateToStep`, {window, Date, Math});
  const same = method("a", 0); e.clock.advance(16); assert.equal((await same).receipt, "native-scroll-highlight");
  const cross = method("b", 80); e.clock.advance(32); assert.equal(e.replies.length, 1);
  e.setLayout([{type: "pane", id: "b", cascadeId: "b"}], "b"); const b = e.mount("b"); e.clock.advance(16);
  assert.equal(e.replies.length, 1); b.load(80); assert.equal((await cross).startStepIndex, 80);
  assert.equal(listeners.size, 0); assert.deepEqual(e.drafts, {a: "unsent A", b: "未发送 B"});
});
const report = {reviewOnly: true, productCapabilityDelivered: false, installedFilesModified: false,
  proposalHostSha256: sha(host), proposalSdkSha256: sha(sdk),
  checkerSourceSha256: sha(readFileSync(new URL(import.meta.url))),
  bridgeSourceSha256: receipt.bridgeSourceSha256, integrationPlanSha256: receipt.integrationPlanSha256,
  fixture: "actual generated UOc + xxd + h_a + IR + BPb; controlled React lifecycle, native pager/viewport, router/reducer spies and clock",
  limits: ["No actual host compositor/React integration", "Native IR/BPb execute but router/reducers/persistence are controlled: no draft writes or draft actions observed, real draft preservation still unverified", "Same-CID multiple visible navigators intentionally rejected"], results};
writeFileSync(`${base}/semantic-check.json`, JSON.stringify(report, null, 2));
console.log(JSON.stringify({checks: results.length, pass: true, report: `${base}/semantic-check.json`, productCapabilityDelivered: false}));
