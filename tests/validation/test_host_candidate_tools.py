"""Synthetic safety boundaries for offline candidate tools; never launch a PE."""
import importlib.util
from pathlib import Path
import struct
import sys
import unittest
import zlib


MODULE_PATH = Path(__file__).resolve().parents[2] / 'scripts/build-host-fixed-range-candidate.py'
spec = importlib.util.spec_from_file_location('offline_candidate_builder', MODULE_PATH)
builder = importlib.util.module_from_spec(spec)
write_bytecode = sys.dont_write_bytecode
try:
    sys.dont_write_bytecode = True
    spec.loader.exec_module(builder)
finally:
    sys.dont_write_bytecode = write_bytecode


class OfflineCandidateTools(unittest.TestCase):
    def synthetic_pe(self):
        data = bytearray(8192)
        data[:2] = b'MZ'
        struct.pack_into('<I', data, 60, 128)
        data[128:132] = b'PE\0\0'
        struct.pack_into('<HH', data, 132, 0x8664, 1)
        struct.pack_into('<H', data, 148, 240)
        optional = 152
        struct.pack_into('<H', data, optional, 0x20b)
        struct.pack_into('<Q', data, optional + 24, 0x140000000)
        struct.pack_into('<I', data, optional + 60, 512)
        struct.pack_into('<8s4I', data, optional + 240,
                         b'.rdata\0\0', 7680, 4096, 7680, 512)
        return data

    def test_exact_capacity_stream_has_strict_eof_and_original_bytes(self):
        source = b'Invented offline source\n' * 5 + b' ' * 64
        for capacity in (256, 257, 258, 259):
            with self.subTest(capacity=capacity):
                encoded, _ = builder.exact_deflate(source, capacity)
                self.assertEqual(len(encoded), capacity)
                decoder = zlib.decompressobj(-15)
                self.assertEqual(decoder.decompress(encoded) + decoder.flush(), source)
                self.assertTrue(decoder.eof)
                self.assertEqual(decoder.unused_data, b'')
                self.assertEqual(decoder.unconsumed_tail, b'')

    def test_insufficient_capacity_or_unverified_padding_rejects(self):
        for source, capacity in ((b'invented source' + b' ' * 64, 2),
                                 (b'no verified trailing spaces', 256)):
            with self.subTest(capacity=capacity):
                with self.assertRaises(ValueError):
                    builder.exact_deflate(source, capacity)

    def test_certificate_directory_and_unknown_pe_layout_reject(self):
        original = self.synthetic_pe()
        self.assertEqual(builder.pe_layout(original)['securityDirectory'], (0, 0))
        certificate = bytearray(original)
        struct.pack_into('<II', certificate, 152 + 144, 4096, 128)
        unknown_magic = bytearray(original)
        struct.pack_into('<H', unknown_magic, 152, 0x10b)
        for changed in (certificate, unknown_magic):
            with self.assertRaises(ValueError):
                builder.pe_layout(changed)

    def test_each_go_protected_span_and_metadata_mutation_reject(self):
        baseline = self.synthetic_pe()
        layout = builder.pe_layout(baseline)
        baseline[1024:1040] = b'\xff Go fipsinfo \xff\0'
        baseline[1040:1072] = b'X' * 32
        to_address = lambda offset: 0x140000000 + 4096 + offset - 512
        spans = [(1536 + i * 64, 1600 + i * 64) for i in range(4)]
        values = [to_address(1024)]
        for begin, end in spans:
            values.extend((to_address(begin), to_address(end)))
        struct.pack_into('<9Q', baseline, 1072, *values)
        proof = builder.fips_preserved(baseline, baseline, layout, [(3000, 3010)])
        self.assertEqual(len(proof['protectedRegionsUnchanged']), 4)
        for offset in (1040, *(begin for begin, _ in spans)):
            changed = bytearray(baseline)
            changed[offset] ^= 1
            with self.subTest(offset=offset), self.assertRaises(ValueError):
                builder.fips_preserved(baseline, changed, layout, [(3000, 3010)])
        with self.assertRaises(ValueError):
            builder.fips_preserved(baseline, baseline, layout, [spans[0]])

    def test_loader_relocation_overlap_and_unknown_kind_reject(self):
        baseline = self.synthetic_pe()
        struct.pack_into('<II', baseline, 152 + 152, 4608, 12)
        struct.pack_into('<IIHH', baseline, 1024, 4096, 12, 0xa400, 0)
        layout = builder.pe_layout(baseline)
        proof = builder.relocation_check(baseline, layout, [(3000, 3010)])
        self.assertEqual(proof['dir64TargetsChecked'], 1)
        with self.assertRaises(ValueError):
            builder.relocation_check(baseline, layout, [(1536, 1544)])
        struct.pack_into('<H', baseline, 1032, 0x9400)
        with self.assertRaises(ValueError):
            builder.relocation_check(baseline, layout, [(3000, 3010)])
