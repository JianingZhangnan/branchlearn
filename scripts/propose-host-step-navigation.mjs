// Review-only source proposal for a known host bundle. This does not patch an
// executable, attach to a process, change installed files or deploy anything.
import { readFileSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve, join } from "node:path";
import { createHash } from "node:crypto";

const HOST = "110e74988a8684d678b77d2bdea5ac2c49da0759a1cf051761ad05000af613a6";
const SDK = "93fb4816c9b37e4ebbac965090db32e096aea5b475031a40c03f012797e4e3fc";
const hash = (bytes) => createHash("sha256").update(bytes).digest("hex");
const [hostFile, sdkFile] = process.argv.slice(2);
if (!hostFile || !sdkFile)
  throw new Error(
    "Supply extracted main.js and installed SDK preload.js for offline review",
  );
const hostBytes = readFileSync(hostFile),
  sdkBytes = readFileSync(sdkFile);
if (hash(hostBytes) !== HOST || hash(sdkBytes) !== SDK)
  throw new Error("Unknown host/SDK bytes; refusing to guess symbol mappings");
let host = hostBytes.toString("utf8"),
  sdk = sdkBytes.toString("utf8");
const edits = [];
function replaceOnce(source, from, to, label) {
  if (source.split(from).length !== 2)
    throw new Error(`Ambiguous/missing anchor: ${label}`);
  edits.push({ label, from, to });
  return source.replace(from, to);
}
// Pending requests stay inside the host module, not window globals. Only the
// existing source-window-validated sidecar dispatcher can create a request.
const helper = `
var BLNativeTimeline = (() => {
  const pending = new Map(), navigators = new Map();
  function reply(request, result) {
    clearTimeout(request.timer);
    if (pending.get(request.cid) === request) pending.delete(request.cid);
    request.source?.postMessage({type:"navigate-conversation-step-result",payload:{requestId:request.id,conversationId:request.cid,startStepIndex:request.step,...result}},"*");
  }
  function dispatch(cid) {
    const request = pending.get(cid), navigate = navigators.get(cid);
    if (!request || !navigate || request.dispatched) return;
    request.dispatched = true;
    try { if (!navigate(request.step)) reply(request,{ok:false,error:"exact-turn-start-not-found"}); }
    catch { reply(request,{ok:false,error:"native-navigation-failed"}); }
  }
  return {
    request(source, payload, open) {
      if (!payload || !/^[a-zA-Z0-9_-]{1,200}$/.test(payload.conversationId) ||
          !/^[a-zA-Z0-9_-]{1,100}$/.test(payload.requestId) ||
          !Number.isSafeInteger(payload.startStepIndex) || payload.startStepIndex < 0) return;
      const cid=payload.conversationId, old=pending.get(cid);
      if (old) reply(old,{ok:false,error:"superseded"});
      if (pending.size >= 32) return;
      const request={cid,id:payload.requestId,step:payload.startStepIndex,source,dispatched:false};
      pending.set(cid,request);
      request.timer=setTimeout(()=>reply(request,{ok:false,error:"native-navigation-timeout"}),5000);
      // Reuse normal host conversation switching: no message submission,
      // draft deletion, workspace mutation or fork action.
      open(cid); dispatch(cid);
    },
    register(cid, navigate) {
      navigators.set(cid,navigate); dispatch(cid);
      return ()=>{if(navigators.get(cid)===navigate)navigators.delete(cid);};
    },
    complete(cid, step) {
      const request=pending.get(cid);
      if(request?.step===step)reply(request,{ok:true});
    }
  };
})();
`;
host = replaceOnce(
  host,
  "function UOc(a=!0)",
  helper + "function UOc(a=!0)",
  "module-scoped pending requests",
);
host = replaceOnce(
  host,
  'var w=new Map([["toggle-conversation",',
  'var w=new Map([["navigate-conversation-step",(source,payload)=>BLNativeTimeline.request(source.sourceWindow,payload,b)],["toggle-conversation",',
  "reuse existing validated sidecar message dispatcher and IR conversation switch",
);
host = replaceOnce(
  host,
  "A={sourceUrl:SOc(C)};",
  "A={sourceUrl:SOc(C),sourceWindow:C.contentWindow};",
  "retain already validated source window for acknowledgement",
);
host = replaceOnce(
  host,
  "var N=(0,F.useCallback)((V,W,Z)=>{var Y=D();",
  "var N=(0,F.useCallback)((V,W,Z)=>{var BLStep=W,Y=D();",
  "preserve numeric step before native highlight code reuses W",
);
host = replaceOnce(
  host,
  'up(`Turn ${V+1} of ${x.current.turns?.length}`,"polite")}},[k,D,x,I])',
  'up(`Turn ${V+1} of ${x.current.turns?.length}`,"polite");BLNativeTimeline.complete(b,BLStep)}},[k,D,x,I,b])',
  "acknowledge only after native timeline N found the element and scrolled/highlighted it",
);
host = replaceOnce(
  host,
  "a=(0,F.useMemo)(()=>q&&c?{turns:c,total:r,activeIndex:w,jumpTo:R",
  "(0,F.useLayoutEffect)(()=>q&&c?BLNativeTimeline.register(b,step=>{var index=c.findIndex(turn=>turn?.startStepIndex===step);return index>=0&&R(index)}):void 0,[b,q,c,R]);a=(0,F.useMemo)(()=>q&&c?{turns:c,total:r,activeIndex:w,jumpTo:R",
  "exact original step to native turn index; R already invokes pager for deep history and N on load",
);
const sdkMethod = `      navigateToStep(conversationId, startStepIndex) {
        if (!/^[a-zA-Z0-9_-]{1,200}$/.test(conversationId) || !Number.isSafeInteger(startStepIndex) || startStepIndex < 0)
          return Promise.reject(new Error('Invalid original conversation step'));
        const requestId = Date.now().toString(36) + '_' + Math.random().toString(36).slice(2);
        return new Promise((resolve, reject) => {
          const finish = (error, result) => { clearTimeout(timer); window.removeEventListener('message', listener); error ? reject(error) : resolve(result); };
          const listener = event => {
            if (event.source !== window.parent || event.data?.type !== 'navigate-conversation-step-result') return;
            const result=event.data.payload;
            if (result?.requestId !== requestId || result.conversationId !== conversationId || result.startStepIndex !== startStepIndex) return;
            finish(result.ok ? null : new Error(result.error || 'Native step navigation failed'), result);
          };
          const timer=setTimeout(()=>finish(new Error('Host has no responding step-navigation bridge')),5500);
          window.addEventListener('message',listener);
          window.parent.postMessage({type:'navigate-conversation-step',payload:{requestId,conversationId,startStepIndex}},'*');
        });
      },
`;
sdk = replaceOnce(
  sdk,
  "      toggleConversation(conversationId, options) {",
  sdkMethod + "      toggleConversation(conversationId, options) {",
  "proposed SDK promise API (not currently installed capability)",
);
const out = resolve(".local-check/host-step-navigation-review-110e7498");
if (
  [resolve(hostFile), resolve(sdkFile)].some(
    (p) =>
      p === join(out, "main.proposal.js") ||
      p === join(out, "preload.proposal.js"),
  )
)
  throw new Error("Never overwrite input");
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "main.proposal.js"), host);
writeFileSync(join(out, "preload.proposal.js"), sdk);
writeFileSync(join(out, "edits.json"), JSON.stringify(edits, null, 2));
writeFileSync(
  join(out, "receipt.json"),
  JSON.stringify(
    {
      reviewOnly: true,
      hostSha256: HOST,
      sdkSha256: SDK,
      proposalHostSha256: hash(host),
      proposalSdkSha256: hash(sdk),
      validationRequired: [
        "actual host packaging/signing/upstream integration",
        "same/cross-conversation drafts and context preservation",
        "deep-history paged target and native highlighted turn",
        "timeout/cancel/source-window validation",
        "multiple panes for same conversation",
      ],
      productCapabilityDelivered: false,
      installedFilesModified: false,
    },
    null,
    2,
  ),
);
console.log(
  JSON.stringify({
    reviewOnly: true,
    output: out,
    installedFilesModified: false,
    productCapabilityDelivered: false,
  }),
);
