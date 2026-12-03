"""Reviewable host installer. Default is read-only dry-run. NEVER starts/stops AGY.

Actual apply/rollback/recover require separate user approval outside this script,
an explicit action and the full pinned candidate SHA. No owner-check bypass flag.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

sys.dont_write_bytecode = True
from host_install_transaction import HostTransaction, digest, no_alias


def live_owners():
    if os.name != "nt":
        raise RuntimeError("This exact host baseline/owner guard supports Windows only")
    # Capture command lines only in memory to identify sidecars; emit names/PIDs
    # only, never command-line tokens. Unreadable potential owners fail closed.
    command = r"""
$ErrorActionPreference = 'Stop'
@(Get-CimInstance Win32_Process | Where-Object {
  $_.Name -match '^(Antigravity|agy|language_server.*|node|bun)\.exe$'
} | Select-Object Name,ProcessId,ExecutablePath,CommandLine) | ConvertTo-Json -Compress
"""
    result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", command],
                            capture_output=True, encoding="utf-8", timeout=30, check=True)
    rows = json.loads(result.stdout or "[]") or []
    if isinstance(rows, dict):
        rows = [rows]
    owners = []
    for row in rows:
        name = row["Name"].casefold()
        if name not in {"node.exe", "bun.exe"}:
            relevant = True
        else:
            line = (row.get("CommandLine") or "").casefold()
            relevant = not line or any(term in line for term in ["antigravity", "sidecar_sdk", "conversation-tree"])
        if relevant:
            owners.append({"name": row["Name"], "pid": row["ProcessId"]})
    return owners


def require_stopped():
    owners = live_owners()
    if owners:
        raise RuntimeError("Live host/LS/CLI/sidecar owners present; coordinate normal shutdown, never force kill")


def definition(candidate_dir):
    manifest = json.loads((Path(__file__).parent/"host-step-integration-plan.json").read_text())
    baseline, candidate = manifest["baseline"], manifest["offlineFixedRangeCandidate"]
    install = Path(os.environ["LOCALAPPDATA"])/"Programs/antigravity"
    sdk = Path.home()/".gemini/antigravity/lib/node_modules/sidecar_sdk"
    hashes = baseline["sdkFileHashes"]
    if set(hashes) != {"esm_resolver.js", "index.mjs", "package.json", "preload.js", "register_loader.js"}:
        raise ValueError("Unknown SDK inventory")
    files = {
        "ls": {"path": str(install/"resources/bin/language_server.exe"), "before": baseline["languageServerSha256"],
               "after": candidate["candidateSha256"], "source": str(candidate_dir/"language_server.candidate.exe")},
        "asar": {"path": str(install/"resources/app.asar"), "before": baseline["appAsarSha256"], "after": baseline["appAsarSha256"]},
        "electron": {"path": str(install/"Antigravity.exe"), "before": baseline["electronExeSha256"], "after": baseline["electronExeSha256"]},
    }
    for name, sha in sorted(hashes.items()):
        row = {"path": str(sdk/name), "before": sha, "after": sha}
        if name == "preload.js":
            row.update(after=candidate["sdkPreloadSha256"], source=str(candidate_dir/"extracted/preload.proposal.js"))
        files["sdk_"+name.replace(".", "_")] = row
    return {"files": files, "sdkRoot": str(sdk), "sdkNames": sorted(hashes), "installRoot": str(install)}, candidate


def verify_candidate(root, expected):
    no_alias(root)
    for name, sha in [("language_server.candidate.exe", expected["candidateSha256"]),
                      ("extracted/preload.proposal.js", expected["sdkPreloadSha256"]),
                      ("extracted/main.proposal.js", expected["frontendSha256"])]:
        no_alias(root/name)
        if digest(root/name) != sha:
            raise ValueError("Pinned candidate/source mismatch")
    report = json.loads((root/"candidate-verification.json").read_text())
    if (report["candidateSha256"] != expected["candidateSha256"] or not report["allOtherBytesEqual"]
            or not report["peLayoutEqual"] or not report["zipAllCRCValid"]
            or report["unrelatedEntryHashesUnchanged"] != 547
            or report["rollbackRoundTripSha256"] != report["baselineSha256"]):
        raise ValueError("Missing candidate invariant receipts")
    semantic = json.loads((root/"extracted/semantic-check.json").read_text())
    if (len(semantic["results"]) != 23 or not all(r["pass"] for r in semantic["results"])
            or semantic["proposalHostSha256"] != expected["frontendSha256"]
            or semantic["proposalSdkSha256"] != expected["sdkPreloadSha256"]):
        raise ValueError("Missing correlated23-fixture receipt")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--action", choices=["dry-run", "apply", "rollback", "recover"], default="dry-run")
    parser.add_argument("--candidate-dir", type=Path, default=Path(__file__).resolve().parent.parent/".local-check/fixed-range-host-candidate")
    parser.add_argument("--confirm-candidate", help="Full SHA required ONLY after separate actual-deployment approval")
    args = parser.parse_args()
    if os.name != "nt":
        raise RuntimeError("Actual host CLI supports only the pinned Windows baseline")
    root = args.candidate_dir.absolute()
    config, expected = definition(root)
    # One fixed per-user journal across worktrees prevents a second artifact
    # directory from hiding an unfinished transaction or taking another backup.
    state = Path.home()/".branchlearn/host-adapter/110e7498"
    engine = HostTransaction(config, state, require_stopped)
    if args.action == "dry-run":
        verify_candidate(root, expected)
        record = engine.load()
        owners = live_owners()
        files = []
        changed = []
        for key, row in config["files"].items():
            current = digest(row["path"])
            if current not in {row["before"], row["after"]}:
                changed.append(key)
            files.append({"key": key, **row, "currentSha256": current, "backup": str(state/"backup"/key)})
        # Read-only inventory validation also rejects extra SDK files. It does
        # not acquire/create a lock, journal, backup or stage.
        readonly = HostTransaction(config, state, lambda: None)
        readonly.check("either", record)
        pending = bool(record and (record["phase"] not in engine.TERMINAL
                                   or engine.journal.with_name("journal.json.new").exists()))
        residue = not record and state.exists() and any(state.iterdir())
        print(json.dumps({"action": "dry-run", "installedFilesModified": False, "restartAllowed": False,
                          "canApplyNow": not owners and not record and not residue and not changed
                              and all(r["currentSha256"] == r["before"] for r in files),
                          "separateApprovalRequired": True, "owners": owners, "unknownChanges": changed,
                          "recoveryRequired": pending or residue, "phase": record["phase"] if record else None,
                          "journal": str(engine.journal), "fullBackup8": files,
                          "replaceExactly": [r["key"] for r in files if r["before"] != r["after"]]}, indent=2))
        return
    if args.confirm_candidate != expected["candidateSha256"]:
        raise ValueError("Explicit full --confirm-candidate SHA required after separate approval")
    # No launch, stop, forced termination, registry, ACL or security-policy calls.
    if args.action == "apply":
        verify_candidate(root, expected)
        result = engine.apply()
    else:
        result = engine.rollback(recover=args.action == "recover")
    print(json.dumps({"action": args.action, **result, "hostRestarted": False,
                      "actualUIAcceptance": "pending independent QA"}))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(json.dumps({"ok": False, "restartAllowed": False, "error": str(error),
                          "next": "Inspect journal and known files; recover/rollback before any restart. No process was started/stopped."}), file=sys.stderr)
        sys.exit(1)
