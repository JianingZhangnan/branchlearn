"""Filesystem transaction engine; the CLI supplies immutable, version-locked targets.

No process is started/stopped. Independent tests may inject an isolated definition,
owner guard and crash checkpoint; the real CLI exposes none of these overrides.
"""
import contextlib
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import uuid


def digest(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def no_alias(path):
    for part in [Path(path), *Path(path).parents]:
        if part.is_symlink() or (hasattr(part, "is_junction") and part.is_junction()):
            raise ValueError(f"Filesystem alias refused: {part}")


def sync_dir(path):
    if os.name != "nt":
        fd = os.open(path, os.O_RDONLY)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)


def replace_file(source, target, preserve_metadata=True):
    if os.name == "nt":
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        if preserve_metadata and Path(target).exists():
            function = kernel.ReplaceFileW
            function.argtypes = [ctypes.c_wchar_p]*3 + [ctypes.c_uint32, ctypes.c_void_p, ctypes.c_void_p]
            function.restype = ctypes.c_int
            success = function(str(target), str(source), None, 0, None, None)
        else:
            function = kernel.MoveFileExW
            function.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p, ctypes.c_uint32]
            function.restype = ctypes.c_int
            success = function(str(source), str(target), 0x1 | 0x8)
        if not success:
            raise ctypes.WinError(ctypes.get_last_error())
    else:
        os.replace(source, target)
    # Windows ReplaceFile preserves the original target security metadata; no
    # ACL/permission/security-setting changes or IGNORE_MERGE_ERRORS flags.
    with Path(target).open("r+b") as stream:
        os.fsync(stream.fileno())
    sync_dir(Path(target).parent)


def write_sync(path, data):
    path = Path(path)
    no_alias(path)
    temporary = path.with_name(path.name+".new")
    no_alias(temporary)
    with temporary.open("wb") as stream:
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())
    replace_file(temporary, path, preserve_metadata=False)


def archive_state(source, target):
    no_alias(source)
    no_alias(target)
    if target.exists():
        raise ValueError("Transaction-history collision")
    if os.name == "nt":
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        move = kernel.MoveFileExW
        move.argtypes = [ctypes.c_wchar_p, ctypes.c_wchar_p, ctypes.c_uint32]
        move.restype = ctypes.c_int
        if not move(str(source), str(target), 0x8):
            raise ctypes.WinError(ctypes.get_last_error())
    else:
        os.rename(source, target)
    sync_dir(target.parent)


@contextlib.contextmanager
def exclusive_lock(path):
    no_alias(path)
    Path(path).parent.mkdir(parents=True, exist_ok=True)
    with Path(path).open("a+b") as stream:
        if stream.tell() == 0:
            stream.write(b"0")
            stream.flush()
            os.fsync(stream.fileno())
        stream.seek(0)
        if os.name == "nt":
            import msvcrt
            msvcrt.locking(stream.fileno(), msvcrt.LK_NBLCK, 1)
        else:
            import fcntl
            fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        try:
            yield
        finally:
            if os.name == "nt":
                stream.seek(0)
                msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)
            else:
                fcntl.flock(stream, fcntl.LOCK_UN)


class HostTransaction:
    TERMINAL = {"COMMITTED", "ROLLED_BACK"}
    PHASES = TERMINAL | {"PREPARING", "BACKED_UP", "STAGED", "APPLYING", "ROLLING_BACK"}

    def __init__(self, definition, state_dir, owner_guard, checkpoint=lambda event: None):
        self.definition = definition
        self.files = definition["files"]
        self.state = Path(state_dir)
        self.journal = self.state/"journal.json"
        self.owner_guard = owner_guard
        self.checkpoint = checkpoint
        self.targets = {key: {field: row[field] for field in ["path", "before", "after"]}
                        for key, row in self.files.items()}
        scope = {"files": self.targets, "sdkRoot": definition["sdkRoot"], "sdkNames": definition["sdkNames"]}
        self.definition_hash = hashlib.sha256(json.dumps(scope, sort_keys=True).encode()).hexdigest()
        if len(self.files) != 8 or sum(r["before"] != r["after"] for r in self.files.values()) != 2:
            raise ValueError("Exactly8 backups and2 replacement targets required")
        if not all(re.fullmatch(r"[a-zA-Z0-9_-]+", key) for key in self.files):
            raise ValueError("Invalid backup key")
        if len({os.path.normcase(os.path.abspath(row["path"])) for row in self.files.values()}) != 8:
            raise ValueError("Replacement/backup paths must be distinct")
        for row in self.files.values():
            for field in ["before", "after"]:
                if not re.fullmatch(r"[a-f0-9]{64}", row[field]):
                    raise ValueError("Missing pinned hash")
            no_alias(row["path"])
        no_alias(self.state)
        for row in self.files.values():
            target = Path(row["path"]).absolute()
            if (self.state.absolute() == target or target in self.state.absolute().parents
                    or self.state.absolute() in target.parents):
                raise ValueError("Transaction state overlaps a target")
        for container in [definition["sdkRoot"], definition.get("installRoot", definition["sdkRoot"])]:
            parent = Path(container).absolute()
            if self.state.absolute() == parent or parent in self.state.absolute().parents:
                raise ValueError("Transaction state must be outside the installation/SDK")

    def load(self):
        no_alias(self.journal)
        if not self.journal.exists():
            return None
        record = json.loads(self.journal.read_text())
        if (record.get("format") != 1 or record.get("definitionSha256") != self.definition_hash
                or record.get("phase") not in self.PHASES
                or record.get("files") != self.targets
                or type(record.get("backupComplete")) is not bool
                or (record.get("phase") not in {"PREPARING", "ROLLED_BACK"}
                    and not record["backupComplete"])
                or not re.fullmatch(r"[a-f0-9]{32}", record.get("id", ""))):
            raise ValueError("Unknown/mismatched transaction journal")
        return record

    def save(self, record, phase):
        record["phase"] = phase
        record["files"] = self.targets
        record.setdefault("backupComplete", False)
        if phase == "BACKED_UP":
            record["backupComplete"] = True
        write_sync(self.journal, json.dumps(record, indent=2).encode())
        self.checkpoint("journal:"+phase)

    def stage(self, row, record):
        path = Path(row["path"])
        return path.with_name(f".{path.name}.branchlearn-{record['id']}.stage")

    def check(self, mode, record=None):
        self.owner_guard()
        for row in self.files.values():
            no_alias(row["path"])
            current = digest(row["path"])
            allowed = {row["before"], row["after"]} if mode == "either" else {row[mode]}
            if current not in allowed:
                raise ValueError("Unknown target bytes; refuse overwrite/rollback")
        sdk = Path(self.definition["sdkRoot"])
        no_alias(sdk)
        allowed = set(self.definition["sdkNames"])
        if record and record["phase"] not in self.TERMINAL:
            for row in self.files.values():
                if Path(row["path"]).parent == sdk and row["before"] != row["after"]:
                    stage = self.stage(row, record)
                    allowed.update([stage.name, stage.name+".new"])
        actual = set()
        for child in sdk.iterdir():
            no_alias(child)
            if not child.is_file():
                raise ValueError("Unexpected SDK directory/entry")
            actual.add(child.name)
        if actual-set(allowed) or not set(self.definition["sdkNames"]).issubset(actual):
            raise ValueError("Extra/missing SDK files; refuse deployment")

    def verify_backups(self):
        if set(p.name for p in (self.state/"backup").iterdir()) != set(self.files):
            raise ValueError("Incomplete/extra backup entries")
        for key, row in self.files.items():
            path = self.state/"backup"/key
            no_alias(path)
            if digest(path) != row["before"]:
                raise ValueError("Missing/changed complete backup")

    def cleanup(self, record):
        for row in self.files.values():
            if row["before"] == row["after"]:
                continue
            stage = self.stage(row, record)
            for path in [stage, stage.with_name(stage.name+".new")]:
                no_alias(path)
                if path.exists():
                    if not path.is_file():
                        raise ValueError("Unknown stage object")
                    path.unlink()
                    sync_dir(path.parent)

    def result(self, record):
        return {"phase": record["phase"], "restartAllowed": record["phase"] in self.TERMINAL,
                "backupComplete": record["backupComplete"],
                "journal": str(self.journal), "transactionId": record["id"]}

    def apply(self):
        with exclusive_lock(self.state.parent/(self.state.name+".lock")):
            old = self.load()
            if old and old["phase"] == "COMMITTED":
                if self.journal.with_name("journal.json.new").exists():
                    raise ValueError("Pending journal write: recover before restart/reapply")
                self.check("after", old)
                self.verify_backups()
                return self.result(old)
            if old and old["phase"] == "ROLLED_BACK":
                self.check("before", old)
                if old["backupComplete"]:
                    self.verify_backups()
                archive_state(self.state, self.state.with_name(self.state.name+"-history-"+old["id"]))
            elif old is not None or (self.state/"journal.json.new").exists():
                raise ValueError("Existing transaction: inspect/recover/rollback; never overwrite backups")
            if self.state.exists() and any(self.state.iterdir()):
                raise ValueError("Nonempty transaction directory without journal")
            self.check("before")
            for row in self.files.values():
                if row["before"] != row["after"]:
                    no_alias(row["source"])
                    if digest(row["source"]) != row["after"]:
                        raise ValueError("Candidate changed")
            self.state.mkdir(exist_ok=True)
            sync_dir(self.state.parent)
            record = {"format": 1, "definitionSha256": self.definition_hash, "id": uuid.uuid4().hex,
                      "files": self.files, "phase": "PREPARING"}
            self.save(record, "PREPARING")
            backup = self.state/"backup"
            backup.mkdir()
            sync_dir(self.state)
            for key, row in self.files.items():
                self.check("before", record)
                write_sync(backup/key, Path(row["path"]).read_bytes())
                if digest(backup/key) != row["before"]:
                    raise ValueError("Source changed during backup")
                self.checkpoint("backup:"+key)
            self.verify_backups()
            self.save(record, "BACKED_UP")
            for key, row in self.files.items():
                if row["before"] != row["after"]:
                    self.check("before", record)
                    stage = self.stage(row, record)
                    if stage.exists() or stage.with_name(stage.name+".new").exists():
                        raise ValueError("Stage collision")
                    write_sync(stage, Path(row["source"]).read_bytes())
                    if digest(stage) != row["after"]:
                        raise ValueError("Staged candidate changed")
                    self.checkpoint("stage:"+key)
            self.save(record, "STAGED")
            self.save(record, "APPLYING")
            for key, row in self.files.items():
                if row["before"] != row["after"]:
                    self.check("either", record)
                    self.verify_backups()
                    stage = self.stage(row, record)
                    if digest(stage) != row["after"]:
                        raise ValueError("Stage changed before publication")
                    replace_file(stage, Path(row["path"]))
                    self.checkpoint("publish:"+key)
                    self.save(record, "APPLYING")
            self.check("after", record)
            self.cleanup(record)
            self.save(record, "COMMITTED")
            return self.result(record)

    def rollback(self, recover=False):
        with exclusive_lock(self.state.parent/(self.state.name+".lock")):
            record = self.load()
            if record is None:
                # Crash before the first durable journal cannot have published
                # any target. Accept only an empty state/owned initial temp.
                if not recover or (self.state.exists() and set(p.name for p in self.state.iterdir())-{"journal.json.new"}):
                    raise ValueError("No recoverable transaction")
                self.check("before")
                self.state.mkdir(exist_ok=True)
                sync_dir(self.state.parent)
                no_alias(self.state/"journal.json.new")
                record = {"format": 1, "definitionSha256": self.definition_hash, "id": uuid.uuid4().hex}
                self.save(record, "ROLLED_BACK")
                return self.result(record)
            if record["phase"] == "ROLLED_BACK":
                self.check("before", record)
                if record["backupComplete"]:
                    self.verify_backups()
                return self.result(record)
            if recover and record["phase"] == "COMMITTED":
                self.check("either", record)
                self.verify_backups()
                if (not self.journal.with_name("journal.json.new").exists()
                        and all(digest(row["path"]) == row["after"] for row in self.files.values())):
                    return self.result(record)
            if record["phase"] == "PREPARING":
                self.check("before", record)
                self.cleanup(record)
                self.save(record, "ROLLED_BACK")
                return self.result(record)
            self.check("either", record)
            self.verify_backups()
            self.save(record, "ROLLING_BACK")
            for key, row in self.files.items():
                self.check("either", record)
                if row["before"] != row["after"] and digest(row["path"]) != row["before"]:
                    stage = self.stage(row, record)
                    write_sync(stage, (self.state/"backup"/key).read_bytes())
                    replace_file(stage, Path(row["path"]))
                    self.checkpoint("restore:"+key)
                    self.save(record, "ROLLING_BACK")
            self.check("before", record)
            self.cleanup(record)
            self.save(record, "ROLLED_BACK")
            return self.result(record)
