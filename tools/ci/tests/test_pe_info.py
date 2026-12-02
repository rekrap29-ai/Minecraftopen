import os
import struct
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))

import pe_info  # noqa: E402


def make_pe(machine=pe_info.MACHINE_X64, plus=True, imports=("KERNEL32.dll", "VCRUNTIME140.dll")):
    """Build the smallest PE that carries an import table."""
    pe_off = 0x40
    opt_size = 240 if plus else 224
    section_rva, section_raw = 0x1000, 0x400
    # .idata: descriptors (one per import + terminator) followed by the names
    desc_len = 20 * (len(imports) + 1)
    names = b""
    name_offsets = []
    for name in imports:
        name_offsets.append(desc_len + len(names))
        names += name.encode() + b"\0"
    idata = b""
    for off in name_offsets:
        idata += struct.pack("<IIIII", 0x1234, 0, 0, section_rva + off, 0x1234)
    idata += b"\0" * 20 + names

    dos = bytearray(pe_off)
    dos[0:2] = b"MZ"
    struct.pack_into("<I", dos, 0x3C, pe_off)
    coff = b"PE\0\0" + struct.pack("<HHIIIHH", machine, 1, 0, 0, 0, opt_size, 0x22)
    opt = bytearray(opt_size)
    struct.pack_into("<H", opt, 0, 0x20B if plus else 0x10B)
    dd = 112 if plus else 96
    struct.pack_into("<II", opt, dd + 8, section_rva, len(idata))
    section = struct.pack(
        "<8sIIIIIIHHI", b".idata", len(idata), section_rva, len(idata), section_raw, 0, 0, 0, 0, 0
    )
    header = bytes(dos) + coff + bytes(opt) + section
    header = header.ljust(section_raw, b"\0")
    return header + idata


class PeInfoTests(unittest.TestCase):
    def test_reads_x64_and_imports(self):
        info = pe_info.parse_pe(make_pe())
        self.assertTrue(info.is_x64)
        self.assertEqual(info.imports, ["kernel32.dll", "vcruntime140.dll"])
        self.assertEqual(info.vc_runtime_imports, ["vcruntime140.dll"])

    def test_detects_a_32_bit_build(self):
        info = pe_info.parse_pe(make_pe(machine=pe_info.MACHINE_X86, plus=False))
        self.assertFalse(info.is_x64)

    def test_detects_arm64(self):
        info = pe_info.parse_pe(make_pe(machine=pe_info.MACHINE_ARM64))
        self.assertFalse(info.is_x64)

    def test_rejects_non_executables(self):
        with self.assertRaises(ValueError):
            pe_info.parse_pe(b"#!/bin/sh\necho hi\n" + b"\0" * 100)

    def test_vc_runtime_filter_ignores_system_dlls(self):
        info = pe_info.parse_pe(
            make_pe(imports=("api-ms-win-crt-runtime-l1-1-0.dll", "msvcp140.dll", "VCRUNTIME140_1.dll", "user32.dll"))
        )
        self.assertEqual(info.vc_runtime_imports, ["msvcp140.dll", "vcruntime140_1.dll"])


if __name__ == "__main__":
    unittest.main()
