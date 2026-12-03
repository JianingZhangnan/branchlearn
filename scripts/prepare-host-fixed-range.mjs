// Workspace-only source preparation for a fixed-range candidate; never installs.
import {readFileSync, writeFileSync, mkdirSync} from "node:fs";
import {resolve, join} from "node:path";
import {pathToFileURL} from "node:url";
import {createHash} from "node:crypto";
const [parserFile] = process.argv.slice(2);
if (!parserFile) throw new Error("Supply a private acorn 8.15.0 module path");
const parser = await import(pathToFileURL(resolve(parserFile)).href);
if (parser.version !== "8.15.0") throw new Error("Parser version mismatch");
const original = resolve(".local-check/host-step-navigation-review-110e7498");
const out = resolve(".local-check/fixed-range-host-candidate/source");
mkdirSync(out, {recursive: true});
const receipt = JSON.parse(readFileSync(join(original, "receipt.json")));
const edits = JSON.parse(readFileSync(join(original, "edits.json")));
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const removals = [], results = [];
for (const [name, target, expected] of [
  ["main", 13237691, receipt.proposalHostSha256],
  ["preload", 15040, receipt.proposalSdkSha256],
]) {
  const source = readFileSync(join(original, `${name}.proposal.js`), "utf8");
  if (sha(source) !== expected) throw new Error("Proposal receipt mismatch");
  const baseline = readFileSync(name === "main"
    ? ".local-check/fixed-range-host-candidate/main.baseline.js"
    : ".local-check/fixed-range-host-candidate/preload.baseline.js", "utf8");
  const baselineSha256 = name === "main" ? receipt.hostSha256 : receipt.sdkSha256;
  if (sha(baseline) !== baselineSha256) throw new Error("Original vendor source mismatch");
  let reconstructed = baseline;
  const selectedEdits = name === "main" ? edits.slice(0, -1) : edits.slice(-1);
  for (const edit of selectedEdits) {
    if (reconstructed.split(edit.from).length !== 2) throw new Error("Ambiguous declared bridge edit");
    reconstructed = reconstructed.replace(edit.from, edit.to);
  }
  if (reconstructed !== source) throw new Error("Undeclared vendor source change; stop");
  const comments = [];
  const digestAst = (text, collect) => {
    const ast = parser.parse(text, {ecmaVersion: "latest", sourceType: "script", onComment: collect});
    return sha(JSON.stringify(ast, (key, value) => key === "start" || key === "end" ? undefined : typeof value === "bigint" ? {$bigint: value.toString()} : value));
  };
  const beforeAst = digestAst(source, comments);
  global.gc?.();
  const bridgeStart = source.indexOf("var BLNativeTimeline =");
  const bridgeEnd = source.indexOf("function UOc(a=!0)", bridgeStart);
  const eligible = comments.filter(c =>
    !/sourceMappingURL|sourceURL|@cc_on/i.test(c.value) &&
    !(name === "main" && c.start >= bridgeStart && c.end <= bridgeEnd)
  ).map(c => {
    const text = source.slice(c.start, c.end);
    // Retain all line terminators and a separator: ASI and adjacent tokens stay
    // intact. AST equality below independently verifies this transformation.
    const replacement = text.replace(/[^\r\n\u2028\u2029]/g, "") || " ";
    return {...c, text, replacement, saved: Buffer.byteLength(text) - Buffer.byteLength(replacement)};
  });
  let needed = Buffer.byteLength(source) - target + 64;
  const chosen = [];
  // Prefer one minimal sufficient comment; otherwise take largest comments.
  // Removed attribution comments are retained verbatim in the private receipt.
  const single = eligible.filter(c => c.saved >= needed).sort((a, b) => a.saved - b.saved)[0];
  if (single) chosen.push(single);
  else for (const c of eligible.sort((a, b) => b.saved - a.saved)) {
    chosen.push(c); needed -= c.saved; if (needed <= 0) break;
  }
  let changed = source;
  for (const c of chosen.sort((a, b) => b.start - a.start)) {
    changed = changed.slice(0, c.start) + c.replacement + changed.slice(c.end);
    removals.push({file: name, start: c.start, end: c.end, text: c.text, replacement: c.replacement});
  }
  const padding = target - Buffer.byteLength(changed);
  if (padding < 64) throw new Error(`Insufficient comment space for ${name}; stop`);
  changed += " ".repeat(padding);
  if (Buffer.byteLength(changed) !== target || digestAst(changed) !== beforeAst)
    throw new Error(`AST/length mismatch for ${name}; stop`);
  global.gc?.();
  writeFileSync(join(out, `${name}.proposal.js`), changed);
  results.push({file: name, inputSha256: expected, outputSha256: sha(changed),
    originalVendorSha256: baselineSha256, declaredBridgeEditsOnly: true,
    bytes: target, astSha256: beforeAst, astEqual: true, paddingSpaces: padding,
    removedComments: chosen.map(c => ({start: c.start, end: c.end, savedBytes: c.saved, sha256: sha(c.text)}))});
}
const report = {reviewOnly: true, installedFilesModified: false, parser: `acorn@${parser.version}`,
  parserSourceSha256: sha(readFileSync(resolve(parserFile))),
  method: "parser comments only; line terminators retained; AST equality excluding offsets; trailing ASCII spaces", results};
writeFileSync(join(out, "comment-removal.private.json"), JSON.stringify(removals, null, 2));
writeFileSync(join(out, "source-verification.json"), JSON.stringify(report, null, 2));
receipt.proposalHostSha256 = results[0].outputSha256;
receipt.proposalSdkSha256 = results[1].outputSha256;
receipt.fixedLengthSourceVerificationSha256 = sha(JSON.stringify(report, null, 2));
writeFileSync(join(out, "receipt.json"), JSON.stringify(receipt, null, 2));
console.log(JSON.stringify({source: out, results}));
