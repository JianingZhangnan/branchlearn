"""Generate a private, read-only installation/rollback plan. No deploy switch."""
import hashlib
import json
import os
from pathlib import Path


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def main():
    workspace = Path(__file__).resolve().parent.parent
    root = workspace/".local-check/fixed-range-host-candidate"
    proof = json.loads((root/"candidate-verification.json").read_text())
    candidate = root/"language_server.candidate.exe"
    if digest(candidate) != proof["candidateSha256"]:
        raise ValueError("Candidate differs from verified artifact")
    source_proof = root/"source/source-verification.json"
    if digest(source_proof) != proof["sourceVerificationSha256"]:
        raise ValueError("Source proof changed")
    semantic = json.loads((root/"extracted/semantic-check.json").read_text())
    if len(semantic["results"]) != 23 or not all(r["pass"] for r in semantic["results"]):
        raise ValueError("Missing23 controlled checks")
    if (digest(root/"extracted/main.proposal.js") != semantic["proposalHostSha256"] or
            digest(root/"extracted/preload.proposal.js") != semantic["proposalSdkSha256"]):
        raise ValueError("Extracted fixture bytes changed")
    install = Path(os.environ["LOCALAPPDATA"])/"Programs/antigravity"
    sdk = Path.home()/".gemini/antigravity/lib/node_modules/sidecar_sdk"
    integration = json.loads((workspace/"scripts/host-step-integration-plan.json").read_text())
    locks = integration["baseline"]
    if proof["candidateSha256"] != integration["offlineFixedRangeCandidate"]["candidateSha256"]:
        raise ValueError("Candidate hash has not been pinned for review")
    if sdk.is_symlink() or sdk.is_junction():
        raise ValueError("SDK root reparse point; stop")
    controls = [("language_server", install/"resources/bin/language_server.exe", locks["languageServerSha256"]),
                ("app_asar", install/"resources/app.asar", locks["appAsarSha256"]),
                ("electron", install/"Antigravity.exe", locks["electronExeSha256"])]
    backup = root/"backup-before-deployment"
    backups = []
    for key, path, expected in controls:
        if path.is_symlink() or digest(path) != expected:
            raise ValueError(f"Baseline changed/reparse point: {key}")
        backups.append({"source": str(path), "backup": str(backup/key/path.name), "sha256": expected,
                        "bytes": path.stat().st_size, "restore": key == "language_server"})
    for path in sorted(sdk.rglob("*")):
        if path.is_symlink() or path.is_junction():
            raise ValueError("SDK reparse point; stop")
        if path.is_file():
            rel = path.relative_to(sdk)
            backups.append({"source": str(path), "backup": str(backup/"sdk"/rel), "sha256": digest(path),
                            "bytes": path.stat().st_size, "restore": True})
    if digest(sdk/"preload.js") != locks["sdkPreloadSha256"]:
        raise ValueError("Installed SDK baseline changed")
    report = {
        "format": 1, "mode": "dry-run-only", "canDeploy": False, "deploymentAuthorized": False,
        "installedFilesModified": False, "backupFilesCreated": False, "candidateExecuted": False,
        "candidateSha256": proof["candidateSha256"], "fullBackupManifest": backups,
        "backupManifestPolicy": "Copy all enumerated files plus plan/receipts. fsync each copy and manifest; verify size/SHA before any publication. Preserve complete SDK tree and original attributes/ACLs; no user data is part of replacement.",
        "wouldReplace": [
            {"source": str(candidate), "target": str(controls[0][1]), "expectedBefore": locks["languageServerSha256"], "expectedAfter": proof["candidateSha256"]},
            {"source": str(root/"extracted/preload.proposal.js"), "target": str(sdk/"preload.js"), "expectedBefore": locks["sdkPreloadSha256"], "expectedAfter": semantic["proposalSdkSha256"]}
        ],
        "blockedUntil": ["Independent QA reviews private candidate and source/CRC/PE/23-check receipts",
                         "Separate explicit approval for actual host deployment",
                         "All host/LS/CLI/sidecar owners coordinate normal shutdown and draft persistence; no force kill",
                         "Verify no owner can restart during two-file publication; hold exclusive deployment lock",
                         "Fresh version/hash/reparse checks, full backups and same-volume staging verified"],
        "futureInstallerTransaction": [
            "Create exclusive deployment lock and durable journal under private backup directory; record baseline/candidate manifests and status PREPARED. No restart allowed until DONE or ROLLED_BACK.",
            "Create and verify complete backups above. Stage LS next to installed LS and preload next to installed preload using normal permissions. Flush all staged/backup bytes and the journal before publication.",
            "Recheck baseline targets and stopped-owner condition. Atomically replace LS and then SDK preload, journaling each successful publication. Never overwrite an unknown or updated target.",
            "Verify exact two candidate target hashes and unchanged SDK/control files, then journal DONE. Keep backups. A crash between files resumes rollback before any host restart; never accept a mixed installation.",
            "QA normal restart; verify served main/SDK hashes AND actual renderer adoption/ack. SDK materializer overwrite/cache policy remains unproven: mismatched bytes stop acceptance and trigger rollback, not another blind patch.",
            "QA verifies same/cross conversation deep positioning, pending-page receipt, real drafts/context and multi-pane policy. Controlled fixture/static GET alone is insufficient."
        ],
        "futureRollbackTransaction": [
            "Coordinate normal shutdown/exclusive lock. Verify complete backup manifest and current targets; refuse unknown newer vendor updates.",
            "Journal ROLLING_BACK and stage original LS plus original complete SDK files on each target volume. Flush and verify all stages; atomically restore only known deployment-owned targets. Restore original attributes/ACLs.",
            "Hash-verify complete SDK tree and original LS against backups and unchanged Electron/app.asar controls; journal ROLLED_BACK. No transcript, ordinary note, archive/config, workspace, security setting or draft is deleted/restored by this installer.",
            "Normal restart and verify original served source/draft state. Preserve original backups/journal/receipts until independent QA confirms recovery."
        ],
        "runtimeLimits": proof["runtimeAcceptance"],
        "licenseNotices": "Retain source/comment-removal.private.json with this private candidate; it contains verbatim removed comment/license notices. Do not publish vendor binaries or source artifacts to git/PR."
    }
    path = root/"installer-dryrun.private.json"
    path.write_text(json.dumps(report, indent=2))
    print(json.dumps({"plan": str(path), "canDeploy": False, "installedFilesModified": False,
                      "backupFileCount": len(backups), "wouldReplaceCount": 2, "candidateSha256": proof["candidateSha256"]}))


if __name__ == "__main__":
    main()
