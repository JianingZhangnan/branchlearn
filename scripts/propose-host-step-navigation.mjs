// Review-only source proposal for a known host bundle. This does not patch an
// executable, attach to a process, change installed files or deploy anything.
import { readFileSync, mkdirSync, writeFileSync } from "node:fs";
import { resolve, join } from "node:path";
import { createHash } from "node:crypto";
import { createHostStepBridge, navigateToStep } from "./host-step-bridge.mjs";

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
var BLNativeTimeline = (${createHostStepBridge.toString().replace(/\r\n/g, "\n")})(window);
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
  "navigateTo:l,children:m})=>{var n=nG()",
  "navigateTo:l,children:m})=>{var BLPane=(0,F.useRef)({}),BLStore=Gl();var n=nG()",
  "stable native navigator instance identity and existing native focus store",
);
host = replaceOnce(
  host,
  "var N=(0,F.useCallback)((V,W,Z)=>{var Y=D();",
  "var N=(0,F.useCallback)((V,W,Z,BLTicket)=>{if(BLTicket&&!BLNativeTimeline.valid(BLTicket))return;var BLStep=W,Y=D();",
  "guard stale native completion before any viewport side effect",
);
host = replaceOnce(
  host,
  'up(`Turn ${V+1} of ${x.current.turns?.length}`,"polite")}},[k,D,x,I])',
  'up(`Turn ${V+1} of ${x.current.turns?.length}`,"polite");BLNativeTimeline.complete(BLTicket,BLStep)}},[k,D,x,I])',
  "receipt only after native scroll and native highlight initiation (not paint)",
);
host = replaceOnce(
  host,
  "var V=A.current;if(V){var W=l6(h,V.startStepIndex);W&&(C(),N(V.turnIndex,V.startStepIndex,W))}",
  "var V=A.current;if(V){if(V.BLTicket&&!BLNativeTimeline.valid(V.BLTicket)){C();return}var W=l6(h,V.startStepIndex);W&&(C(),N(V.turnIndex,V.startStepIndex,W,V.BLTicket))}",
  "native pending-page completion retains original request ticket",
);
host = replaceOnce(
  host,
  "R=(0,F.useCallback)(V=>{var W=x.current.turns?.[V]?.startStepIndex;",
  "R=(0,F.useCallback)((V,BLTicket)=>{if(BLTicket){if(!BLNativeTimeline.valid(BLTicket))return!1}else BLNativeTimeline.interrupt(BLPane.current);var W=x.current.turns?.[V]?.startStepIndex;",
  "native user timeline actions supersede a bridge request; stale bridge dispatch is inert",
);
host = replaceOnce(
  host,
  "aa&&l(W);N(V,W,Z);return!0}var Y={turnIndex:V,startStepIndex:W};",
  "aa&&l(W);N(V,W,Z,BLTicket);return!0}var Y={turnIndex:V,startStepIndex:W,BLTicket};",
  "carry request identity through immediate and native paged paths",
);
host = replaceOnce(
  host,
  "a=(0,F.useMemo)(()=>q&&c?{turns:c,total:r,activeIndex:w,jumpTo:R",
  "var BLLatest=uk({turns:c,jump:R,viewport:D});(0,F.useLayoutEffect)(()=>q?BLNativeTimeline.register(BLPane.current,b,()=>{var vp=BLLatest.current.viewport(),state=BLStore.getState(),root=state.multiConvoLayout?.rootNode;return !!(state.conversation||root&&!(root.type===\"pane\"&&root.cascadeId===\"_new\"))&&h_a(state,b)&&!!vp?.isConnected&&vp.clientHeight>0},(step,ticket)=>{var current=BLLatest.current,index=current.turns?.findIndex(turn=>turn?.startStepIndex===step);return index>=0&&current.jump(index,ticket)}):void 0,[b,q,BLStore,BLLatest]);a=(0,F.useMemo)(()=>q&&c?{turns:c,total:r,activeIndex:w,jumpTo:R",
  "unique focused visible native pane only; stable registration reads current callbacks",
);
const sdkMethod = `      navigateToStep(conversationId, startStepIndex) {
        return (${navigateToStep.toString().replace(/\r\n/g, "\n")})(window, conversationId, startStepIndex);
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
const integrationPlan = readFileSync(new URL("./host-step-integration-plan.json", import.meta.url));
const plan = JSON.parse(integrationPlan);
if (plan.baseline.frontendSha256 !== HOST || plan.baseline.sdkPreloadSha256 !== SDK)
  throw new Error("Integration plan and proposal target differ");
writeFileSync(join(out, "integration-plan.json"), integrationPlan);
writeFileSync(
  join(out, "receipt.json"),
  JSON.stringify(
    {
      reviewOnly: true,
      hostSha256: HOST,
      sdkSha256: SDK,
      proposalHostSha256: hash(host),
      proposalSdkSha256: hash(sdk),
      bridgeSourceSha256: hash(readFileSync(new URL("./host-step-bridge.mjs", import.meta.url))),
      integrationPlanSha256: hash(integrationPlan),
      validationRequired: [
        "actual host packaging/signing/upstream integration",
        "same/cross-conversation drafts and context preservation",
        "deep-history paged target and native highlighted turn",
        "timeout/supersede/source-window validation",
        "actual host receipt is scroll/highlight initiation, not compositor paint",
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
