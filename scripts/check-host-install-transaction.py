"""Isolated tiny-file fault checks. Never uses the CLI's actual host definition."""
import hashlib
import json
import os
from pathlib import Path
import tempfile
import sys

sys.dont_write_bytecode = True
import host_install_transaction as transaction


class Crash(BaseException):
    pass


def sha(data):
    return hashlib.sha256(data).hexdigest()


class Fixture:
    def __init__(self):
        root = Path(__file__).resolve().parent.parent/".local-check"
        root.mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(prefix="installer-isolated-", dir=root)
        self.root = Path(self.temp.name)
        sdk = self.root/"sdk"
        sdk.mkdir()
        self.live = False
        self.events = []
        self.before, self.after, files = {}, {}, {}
        for index in range(8):
            key = f"file{index}"
            path = (sdk if index >= 3 else self.root)/key
            old = ("original "+key).encode()
            new = ("candidate "+key).encode() if index in [0, 6] else old
            path.write_bytes(old)
            row = {"path": str(path), "before": sha(old), "after": sha(new)}
            if old != new:
                source = self.root/(key+".candidate")
                source.write_bytes(new)
                row["source"] = str(source)
            files[key] = row
            self.before[key], self.after[key] = old, new
        self.definition = {"files": files, "sdkRoot": str(sdk), "sdkNames": [f"file{i}" for i in range(3, 8)]}
        self.state = self.root/"transaction"

    def guard(self):
        if self.live:
            raise RuntimeError("synthetic live owner")

    def engine(self, checkpoint=None):
        return transaction.HostTransaction(self.definition, self.state, self.guard,
                                           checkpoint or self.events.append)

    def assert_bytes(self, expected):
        assert all(Path(row["path"]).read_bytes() == expected[key]
                   for key, row in self.definition["files"].items())

    def close(self):
        self.temp.cleanup()


checks = []
fixture = Fixture()
try:
    real_sync, real_replace = os.fsync, transaction.replace_file
    synced = set()

    def audit_sync(fd):
        real_sync(fd)
        stat = os.fstat(fd)
        synced.add((stat.st_dev, stat.st_ino))

    def audit_replace(source, target, preserve_metadata=True):
        if str(target) in {r["path"] for r in fixture.definition["files"].values()}:
            fixture.engine().verify_backups()
            for key in fixture.definition["files"]:
                stat = (fixture.state/"backup"/key).stat()
                assert (stat.st_dev, stat.st_ino) in synced
            record = fixture.engine().load()
            assert record["phase"] in {"APPLYING", "ROLLING_BACK"}
            stat = fixture.engine().journal.stat()
            assert (stat.st_dev, stat.st_ino) in synced
        return real_replace(source, target, preserve_metadata)

    os.fsync, transaction.replace_file = audit_sync, audit_replace
    try:
        assert fixture.engine().apply()["restartAllowed"]
        fixture.assert_bytes(fixture.after)
        first_id = fixture.engine().load()["id"]
        assert fixture.engine().apply()["transactionId"] == first_id  # idempotent
        apply_events = fixture.events[:]
        assert fixture.engine().rollback()["restartAllowed"]
        fixture.assert_bytes(fixture.before)
        assert fixture.engine().apply()["transactionId"] != first_id
        assert (fixture.state.with_name("transaction-history-"+first_id)/"backup").is_dir()
        fixture.engine().rollback()
    finally:
        os.fsync, transaction.replace_file = real_sync, real_replace
    checks.append("apply/rollback/idempotence/reapply preserves8 fsynced backups and durable journal before each publish")
finally:
    fixture.close()

# Every durable apply checkpoint, including both file-publication/journal gaps.
for crash_at in range(1, len(apply_events)+1):
    fixture = Fixture()
    count = 0
    try:
        def stop(event):
            global count
            count += 1
            if count == crash_at:
                raise Crash()
        try:
            fixture.engine(stop).apply()
        except Crash:
            pass
        result = fixture.engine().rollback(recover=True)
        assert result["restartAllowed"]
        fixture.assert_bytes(fixture.after if result["phase"] == "COMMITTED" else fixture.before)
    finally:
        fixture.close()
checks.append(f"recover at every apply checkpoint ({len(apply_events)})")

fixture = Fixture()
try:
    fixture.engine().apply()
    fixture.events.clear()
    fixture.engine().rollback()
    rollback_events = fixture.events[:]
finally:
    fixture.close()
for crash_at in range(1, len(rollback_events)+1):
    fixture = Fixture()
    count = 0
    try:
        fixture.engine().apply()
        def stop(event):
            global count
            count += 1
            if count == crash_at:
                raise Crash()
        try:
            fixture.engine(stop).rollback()
        except Crash:
            pass
        assert fixture.engine().rollback(recover=True)["restartAllowed"]
        fixture.assert_bytes(fixture.before)
    finally:
        fixture.close()
checks.append(f"recover at every rollback checkpoint ({len(rollback_events)})")

fixture = Fixture()
try:
    fixture.engine().apply()
    # Interrupted first rollback-intent journal: the old COMMITTED record must
    # not override the visible unfinished write and incorrectly permit restart.
    (fixture.state/"journal.json.new").write_bytes(b'{"phase":"ROLLING_')
    assert fixture.engine().rollback(recover=True)["phase"] == "ROLLED_BACK"
    fixture.assert_bytes(fixture.before)
    checks.append("committed + partial rollback-intent journal recovers originals")
finally:
    fixture.close()

for partial in ["initial-journal", "backup", "stage", "later-journal"]:
    fixture = Fixture()
    original = transaction.write_sync
    journal_count = 0
    try:
        def interrupted(path, data):
            global journal_count
            path = Path(path)
            if path.name == "journal.json":
                journal_count += 1
            trigger = ((partial == "initial-journal" and path.name == "journal.json" and journal_count == 1)
                       or (partial == "later-journal" and path.name == "journal.json" and journal_count == 4)
                       or (partial == "backup" and path.parent.name == "backup")
                       or (partial == "stage" and path.name.endswith(".stage")))
            if trigger:
                path.with_name(path.name+".new").write_bytes(data[:max(1, len(data)//2)])
                raise Crash()
            return original(path, data)
        transaction.write_sync = interrupted
        try:
            fixture.engine().apply()
        except Crash:
            pass
        finally:
            transaction.write_sync = original
        assert fixture.engine().rollback(recover=True)["restartAllowed"]
        fixture.assert_bytes(fixture.before)
        checks.append("recover partial write: "+partial)
    finally:
        transaction.write_sync = original
        fixture.close()

for reason in ["live-owner", "unknown-source", "extra-sdk"]:
    fixture = Fixture()
    try:
        if reason == "live-owner":
            fixture.live = True
        elif reason == "unknown-source":
            Path(fixture.definition["files"]["file0"]["source"]).write_bytes(b"unreviewed")
        else:
            (Path(fixture.definition["sdkRoot"])/"unexpected").write_bytes(b"user content")
        try:
            fixture.engine().apply()
        except (ValueError, RuntimeError):
            pass
        else:
            raise AssertionError("unsafe precondition accepted")
        fixture.assert_bytes(fixture.before)
        checks.append("refuse without target mutation: "+reason)
    finally:
        fixture.close()

for reason in ["unknown-target", "changed-backup", "live-owner", "unknown-journal"]:
    fixture = Fixture()
    try:
        def stop(event):
            if event == "publish:file0":
                raise Crash()
        try:
            fixture.engine(stop).apply()
        except Crash:
            pass
        if reason == "unknown-target":
            Path(fixture.definition["files"]["file1"]["path"]).write_bytes(b"new vendor/user bytes")
        elif reason == "changed-backup":
            (fixture.state/"backup/file0").write_bytes(b"damaged backup")
        elif reason == "live-owner":
            fixture.live = True
        else:
            record = fixture.engine().load()
            record["definitionSha256"] = "0"*64
            fixture.engine().journal.write_text(json.dumps(record))
        snapshot = {key: Path(row["path"]).read_bytes() for key, row in fixture.definition["files"].items()}
        try:
            fixture.engine().rollback(recover=True)
        except (ValueError, RuntimeError):
            pass
        else:
            raise AssertionError("unsafe recovery accepted")
        fixture.assert_bytes(snapshot)
        checks.append("refuse recovery without overwriting unknown changes: "+reason)
    finally:
        fixture.close()

report = {"actualHostApplyExecuted": False, "actualHostProcessesTouched": False, "checks": checks,
          "limits": "Tiny isolated files exercise transaction/Win32 APIs; actual host installation/adoption remain unexecuted"}
path = Path(__file__).resolve().parent.parent/".local-check/host-install-transaction-check.json"
path.write_text(json.dumps(report, indent=2))
print(json.dumps({"pass": True, "checks": len(checks), "applyCrashCheckpoints": len(apply_events), "report": str(path)}))
