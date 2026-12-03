"""Offline, exact-baseline research only. No install, process launch or deployment."""
import hashlib
import io
import json
from pathlib import Path
import struct
import sys
import zipfile
import zlib

BASELINE_SHA = "777e6d1cce5c93a9802d6dd47d708e330bbe1526cbc0b6a57db2b3cc0bf3023c"
ZIP_START, ZIP_END = 189077534, 195379319
SDK_START, SDK_LENGTH = 181424182, 15040
MAIN_SHA = "110e74988a8684d678b77d2bdea5ac2c49da0759a1cf051761ad05000af613a6"
SDK_SHA = "93fb4816c9b37e4ebbac965090db32e096aea5b475031a40c03f012797e4e3fc"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def pe_layout(data):
    require(data[:2] == b"MZ", "Invalid DOS header")
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    require(data[pe:pe+4] == b"PE\0\0", "Invalid PE header")
    machine, count = struct.unpack_from("<HH", data, pe+4)
    optional_size = struct.unpack_from("<H", data, pe+20)[0]
    opt = pe+24
    require(struct.unpack_from("<H", data, opt)[0] == 0x20B, "Expected PE32+")
    security = struct.unpack_from("<II", data, opt+112+4*8)
    require(security == (0, 0), "Unexpected certificate directory; stop")
    headers = struct.unpack_from("<I", data, opt+60)[0]
    sections = []
    for index in range(count):
        pos = opt+optional_size+index*40
        name, size, va, raw_size, raw = struct.unpack_from("<8s4I", data, pos)
        require(raw+raw_size <= len(data), "PE section outside file")
        sections.append({"name": name.rstrip(b"\0").decode("ascii"), "virtualSize": size,
                         "virtualAddress": va, "rawSize": raw_size, "rawOffset": raw})
    return {"machine": machine, "headerBytes": headers, "headerSha256": sha(data[:headers]),
            "securityDirectory": security, "sections": sections}


def exact_deflate(data, capacity):
    # Z_SYNC_FLUSH ends a non-final stream at a byte boundary. Legal empty
    # stored blocks fill capacity; the final stored block contains an existing
    # trailing source-space suffix. No trailing garbage/unused compressed data.
    require(data.endswith(b" "*64), "Missing verified trailing source padding")
    for tail in range(64):
        compressor = zlib.compressobj(9, zlib.DEFLATED, -15)
        prefix = compressor.compress(data[:-tail] if tail else data)
        prefix += compressor.flush(zlib.Z_SYNC_FLUSH)
        gap = capacity-len(prefix)-5-tail
        require(gap >= 0, "Insufficient compressed capacity; stop without changing vendor logic")
        if gap % 5:
            continue
        result = prefix + b"\x00\x00\x00\xff\xff"*(gap//5)
        result += b"\x01"+struct.pack("<HH", tail, 0xFFFF-tail)+b" "*tail
        decompressor = zlib.decompressobj(-15)
        decoded = decompressor.decompress(result)+decompressor.flush()
        require(len(result) == capacity and decoded == data and decompressor.eof
                and not decompressor.unused_data and not decompressor.unconsumed_tail,
                "Invalid exact-capacity DEFLATE")
        return result, {"level": 9, "emptyStoredBlocks": gap//5, "finalStoredSpaces": tail,
                        "prefixBytes": len(prefix), "compressedBytes": len(result),
                        "strictStreamEOF": True, "unusedBytes": 0}
    raise ValueError("No exact-capacity standard DEFLATE within64 tail trials; stop")


def fips_preserved(baseline, candidate, layout, changed):
    # Documented Go Linkinfo layout: Magic[16], Sum[32], Self uintptr,
    # Sects[4]{Start,End}. Validate Self against the actual PE address mapping;
    # never update the integrity checksum or its protected code/data.
    marker = b"\xff Go fipsinfo \xff\x00"
    require(baseline.count(marker) == 1, "Unknown Go integrity metadata; stop")
    pos = baseline.index(marker)
    pe = struct.unpack_from("<I", baseline, 0x3C)[0]
    image_base = struct.unpack_from("<Q", baseline, pe+24+24)[0]

    def file_offset(address):
        rva = address-image_base
        for section in layout["sections"]:
            if section["virtualAddress"] <= rva <= section["virtualAddress"]+section["rawSize"]:
                return section["rawOffset"]+rva-section["virtualAddress"]
        raise ValueError("Go integrity address outside PE file; stop")

    values = struct.unpack_from("<9Q", baseline, pos+48)
    require(file_offset(values[0]) == pos and baseline[pos:pos+120] == candidate[pos:pos+120],
            "Go integrity metadata mismatch; stop")
    require(any(baseline[pos+16:pos+48]), "Missing baseline Go integrity checksum")
    regions = []
    for start_va, end_va in zip(values[1::2], values[2::2]):
        start, end = file_offset(start_va), file_offset(end_va)
        require(start <= end and baseline[start:end] == candidate[start:end], "Go protected data changed; stop")
        require(not any(start < b and a < end for a, b in changed), "Candidate overlaps integrity-protected range; stop")
        regions.append({"start": start, "end": end, "sha256": sha(baseline[start:end])})
    return {"format": "Go Linkinfo Magic/Sum/Self/Sects[4] (64-bit)", "offset": pos,
            "metadataUnchanged": True, "storedChecksumUnchanged": baseline[pos+16:pos+48].hex(),
            "protectedRegionsUnchanged": regions, "securitySettingsChanged": False,
            "layoutReference": "https://github.com/golang/go/blob/master/src/crypto/internal/fips140/check/check.go",
            "scope": "Byte preservation and verified address mapping, not a runtime FIPS attestation"}


def relocation_check(data, layout, changed):
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    rva, size = struct.unpack_from("<II", data, pe+24+112+5*8)
    if not rva and not size:
        return {"directoryBytes": 0, "targetsInReplacementRanges": 0}

    def offset(target):
        for section in layout["sections"]:
            delta = target-section["virtualAddress"]
            if 0 <= delta < section["rawSize"]:
                return section["rawOffset"]+delta
        raise ValueError("Relocation address outside initialized PE data; stop")

    start = offset(rva)
    pos, count = start, 0
    require(start+size <= len(data), "Invalid relocation directory bounds")
    while pos < start+size:
        page, block_size = struct.unpack_from("<II", data, pos)
        require(block_size >= 8 and block_size % 2 == 0 and pos+block_size <= start+size,
                "Invalid relocation block")
        for item in struct.unpack_from(f"<{(block_size-8)//2}H", data, pos+8):
            kind, delta = item >> 12, item & 0xFFF
            if kind == 0:
                continue
            require(kind == 10, "Unknown PE relocation type; stop")
            target = offset(page+delta)
            require(not any(target < end and begin < target+8 for begin, end in changed),
                    "Loader relocation overlaps replaced byte stream; stop")
            count += 1
        pos += block_size
    return {"directoryBytes": size, "dir64TargetsChecked": count, "targetsInReplacementRanges": 0}


def main():
    workspace = Path(__file__).resolve().parent.parent
    root = workspace/".local-check/fixed-range-host-candidate"
    # Input is the previously verified PRIVATE baseline copy, never installation.
    baseline_path = root/"language_server.baseline.exe"
    baseline = baseline_path.read_bytes()
    require(len(baseline) == 215160320 and sha(baseline) == BASELINE_SHA, "Baseline mismatch")
    if sys.argv[1:] == ["--extract-baseline"]:
        pe_layout(baseline)
        original_zip = baseline[ZIP_START:ZIP_END]
        archive = zipfile.ZipFile(io.BytesIO(original_zip))
        require(archive.testzip() is None, "Invalid baseline ZIP")
        main_source = archive.read("main.js")
        sdk_source = baseline[SDK_START:SDK_START+SDK_LENGTH]
        require(sha(main_source) == MAIN_SHA and sha(sdk_source) == SDK_SHA, "Unexpected baseline source")
        (root/"main.baseline.js").write_bytes(main_source)
        (root/"preload.baseline.js").write_bytes(sdk_source)
        (root/"frontend.baseline.zip").write_bytes(original_zip)
        print(json.dumps({"mode": "extract-private-baseline", "installedFilesModified": False}))
        return
    require(not sys.argv[1:], "Only --extract-baseline or no arguments supported; no deployment mode")
    source = root/"source"
    verification = json.loads((source/"source-verification.json").read_text())
    receipt = json.loads((source/"receipt.json").read_text())
    require(receipt["fixedLengthSourceVerificationSha256"] == sha((source/"source-verification.json").read_bytes()),
            "Source proof receipt mismatch")
    new_main = (source/"main.proposal.js").read_bytes()
    new_sdk = (source/"preload.proposal.js").read_bytes()
    require(sha(new_main) == receipt["proposalHostSha256"] and sha(new_sdk) == receipt["proposalSdkSha256"],
            "Candidate source hash mismatch")
    require(all(x["astEqual"] for x in verification["results"]), "Missing AST proof")
    require(len(new_sdk) == SDK_LENGTH and len(new_main) == 13237691, "Changed Go string/source lengths")
    sdk = baseline[SDK_START:SDK_START+SDK_LENGTH]
    require(sha(sdk) == SDK_SHA and baseline.count(sdk) == 1, "SDK range/uniqueness mismatch")
    original_zip = baseline[ZIP_START:ZIP_END]
    archive = zipfile.ZipFile(io.BytesIO(original_zip))
    require(archive.testzip() is None and len(archive.infolist()) == 548, "Original ZIP invalid")
    info = archive.getinfo("main.js")
    require(sha(archive.read(info)) == MAIN_SHA and info.flag_bits == 0 and info.compress_type == 8
            and info.header_offset == 149627 and info.compress_size == 3958968, "Unexpected main metadata")
    changed_zip = bytearray(original_zip)
    local = info.header_offset
    require(changed_zip[local:local+4] == b"PK\x03\x04", "Local header mismatch")
    filename_len, extra_len = struct.unpack_from("<HH", changed_zip, local+26)
    data_start = local+30+filename_len+extra_len
    compressed, compression = exact_deflate(new_main, info.compress_size)
    changed_zip[data_start:data_start+info.compress_size] = compressed
    crc = zlib.crc32(new_main)
    struct.pack_into("<I", changed_zip, local+14, crc)
    # Walk the actual central directory, not a guessed filename occurrence.
    eocd = original_zip.rfind(b"PK\x05\x06")
    require(eocd == len(original_zip)-22, "Unexpected EOCD/comment")
    count, central_size, central_start = struct.unpack_from("<HII", original_zip, eocd+10)
    require(count == 548 and central_start+central_size == eocd, "Central directory bounds mismatch")
    pos, patched = central_start, []
    for _ in range(count):
        require(original_zip[pos:pos+4] == b"PK\x01\x02", "Central header mismatch")
        name_len, extra_len, comment_len = struct.unpack_from("<HHH", original_zip, pos+28)
        name = original_zip[pos+46:pos+46+name_len]
        if name == b"main.js":
            require(struct.unpack_from("<I", original_zip, pos+42)[0] == local, "Local/central disagreement")
            struct.pack_into("<I", changed_zip, pos+16, crc)
            patched.append(pos)
        pos += 46+name_len+extra_len+comment_len
    require(pos == eocd and len(patched) == 1, "Ambiguous central entry")
    require(len(changed_zip) == len(original_zip), "ZIP range length changed")
    candidate = bytearray(baseline)
    candidate[ZIP_START:ZIP_END] = changed_zip
    candidate[SDK_START:SDK_START+SDK_LENGTH] = new_sdk
    layout = pe_layout(baseline)
    require(pe_layout(candidate) == layout, "PE header/layout changed")
    allowed = [(SDK_START, SDK_START+SDK_LENGTH), (ZIP_START, ZIP_END)]
    integrity = fips_preserved(baseline, candidate, layout, allowed)
    relocations = relocation_check(baseline, layout, allowed)
    previous = 0
    for start, end in allowed:
        require(candidate[previous:start] == baseline[previous:start], "Changed bytes outside known ranges")
        require(any(s["rawOffset"] <= start < end <= s["rawOffset"]+s["rawSize"] for s in layout["sections"]),
                "Replacement not contained in a known PE section")
        previous = end
    require(candidate[previous:] == baseline[previous:] and len(candidate) == len(baseline), "Layout/file size changed")
    result_zip = zipfile.ZipFile(io.BytesIO(changed_zip))
    require(result_zip.testzip() is None, "Candidate ZIP CRC failure")
    inventory = []
    require(result_zip.namelist() == archive.namelist(), "ZIP entry order/name changed")
    for old, new in zip(archive.infolist(), result_zip.infolist()):
        old_data, new_data = archive.read(old), result_zip.read(new)
        # Every entry's sizes/offsets/method/flags and attributes stay identical;
        # only main.js CRC/data differ. Unrelated local compressed bytes stay too.
        for field in ["filename", "header_offset", "compress_size", "file_size", "compress_type", "flag_bits",
                      "extra", "comment", "date_time", "external_attr", "internal_attr", "create_system",
                      "create_version", "extract_version", "volume"]:
            require(getattr(old, field) == getattr(new, field), f"ZIP metadata changed: {old.filename}/{field}")
        expected = new_main if old.filename == "main.js" else old_data
        require(new_data == expected, f"Unrelated entry changed: {old.filename}")
        inventory.append({"name": old.filename, "sha256": sha(new_data), "bytes": len(new_data),
                          "unchanged": old.filename != "main.js", "crc32": new.CRC})
    # Within ZIP exactly main's compressed range and the two CRC fields differ.
    zip_allowed = sorted([(data_start, data_start+info.compress_size), (local+14, local+18),
                          (patched[0]+16, patched[0]+20)])
    previous = 0
    for start, end in zip_allowed:
        require(changed_zip[previous:start] == original_zip[previous:start], "Unexpected ZIP byte change")
        previous = end
    require(changed_zip[previous:] == original_zip[previous:], "Unexpected ZIP tail change")
    restored = bytearray(candidate)
    for start, end in allowed:
        restored[start:end] = baseline[start:end]
    require(sha(restored) == BASELINE_SHA, "Round-trip rollback hash mismatch")
    candidate_path = root/"language_server.candidate.exe"
    candidate_path.write_bytes(candidate)
    require(sha(candidate_path.read_bytes()) == sha(candidate), "Candidate write verification failed")
    (root/"frontend.candidate.zip").write_bytes(changed_zip)
    # Re-extract from final binary for the controlled fixture, not pre-build files.
    extracted = root/"extracted"
    extracted.mkdir(exist_ok=True)
    (extracted/"main.proposal.js").write_bytes(result_zip.read("main.js"))
    (extracted/"preload.proposal.js").write_bytes(candidate[SDK_START:SDK_START+SDK_LENGTH])
    (extracted/"receipt.json").write_text(json.dumps(receipt, indent=2))
    report = {"reviewOnly": True, "deploymentAuthorized": False, "installedFilesModified": False,
              "candidateExecuted": False, "baselineSha256": BASELINE_SHA, "candidateSha256": sha(candidate),
              "builderPython": sys.version, "zlibRuntime": zlib.ZLIB_RUNTIME_VERSION,
              "bytes": len(candidate), "allowedRanges": allowed, "allOtherBytesEqual": True,
              "peLayoutEqual": True, "pe": layout, "zipAllCRCValid": True, "zipAllMetadataEqualExceptMainCRC": True,
              "zipChangedRangesRelative": zip_allowed, "zipSha256": sha(changed_zip), "entryCount": len(inventory),
              "unrelatedEntryHashesUnchanged": 547, "entries": inventory, "compression": compression,
              "sourceVerificationSha256": sha((source/"source-verification.json").read_bytes()),
              "goIntegrity": integrity,
              "peRelocations": relocations,
              "rollbackRoundTripSha256": sha(restored), "goEmbedRangesAndLengthsUnchanged": True,
              "runtimeAcceptance": "NOT RUN: candidate startup/resource loading, SDK adoption, real draft/context preservation and exact native UI position require independent QA"}
    (root/"candidate-verification.json").write_text(json.dumps(report, indent=2))
    print(json.dumps({k: report[k] for k in ["candidateSha256", "bytes", "entryCount", "unrelatedEntryHashesUnchanged",
                     "compression", "rollbackRoundTripSha256", "runtimeAcceptance"]}))


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, zipfile.BadZipFile) as error:
        print(f"STOP: {error}", file=sys.stderr)
        sys.exit(1)
