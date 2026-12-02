"""Minimal PE (Windows executable) reader: CPU type and imported DLL names.

Used to prove that a build really is a Windows x64 program and that every
Visual C++ runtime DLL it imports is shipped next to it, so the portable
folder does not depend on the player having installed the VC++ redistributable.
Pure standard library so it can be tested on any OS.
"""

from __future__ import annotations

import re
import struct
from dataclasses import dataclass, field

MACHINE_X64 = 0x8664
MACHINE_ARM64 = 0xAA64
MACHINE_X86 = 0x014C

# DLLs of the Visual C++ runtime. These are NOT part of Windows and must be shipped.
VC_RUNTIME = re.compile(r"^(vcruntime|msvcp|concrt|vccorlib|vcomp)[0-9_]*\.dll$", re.I)


@dataclass
class PeInfo:
    machine: int
    is_pe32_plus: bool
    imports: list[str] = field(default_factory=list)

    @property
    def is_x64(self) -> bool:
        return self.machine == MACHINE_X64 and self.is_pe32_plus

    @property
    def vc_runtime_imports(self) -> list[str]:
        return sorted({name for name in self.imports if VC_RUNTIME.match(name)})


def _cstring(data: bytes, offset: int) -> str:
    end = data.index(b"\0", offset)
    return data[offset:end].decode("ascii", "replace")


def parse_pe(data: bytes) -> PeInfo:
    if data[:2] != b"MZ":
        raise ValueError("not a Windows executable (missing MZ header)")
    (pe_off,) = struct.unpack_from("<I", data, 0x3C)
    if data[pe_off : pe_off + 4] != b"PE\0\0":
        raise ValueError("not a Windows executable (missing PE signature)")

    machine, n_sections, _ts, _sym, _nsym, opt_size, _chars = struct.unpack_from(
        "<HHIIIHH", data, pe_off + 4
    )
    opt = pe_off + 24
    (magic,) = struct.unpack_from("<H", data, opt)
    if magic == 0x20B:
        is_plus, dirs = True, opt + 112
    elif magic == 0x10B:
        is_plus, dirs = False, opt + 96
    else:
        raise ValueError(f"unknown optional header magic 0x{magic:x}")

    info = PeInfo(machine=machine, is_pe32_plus=is_plus)

    sections = []
    sec_off = opt + opt_size
    for i in range(n_sections):
        _name, vsize, vaddr, rawsize, rawptr = struct.unpack_from(
            "<8sIIII", data, sec_off + i * 40
        )
        sections.append((vaddr, max(vsize, rawsize), rawptr))

    def to_offset(rva: int) -> int:
        for vaddr, size, rawptr in sections:
            if vaddr <= rva < vaddr + size:
                return rawptr + (rva - vaddr)
        raise ValueError(f"RVA 0x{rva:x} is outside every section")

    import_rva, import_size = struct.unpack_from("<II", data, dirs + 8)
    if import_rva == 0 or import_size == 0:
        return info

    desc = to_offset(import_rva)
    while True:
        orig_first, _ts, _fwd, name_rva, first = struct.unpack_from("<IIIII", data, desc)
        if orig_first == 0 and name_rva == 0 and first == 0:
            break
        info.imports.append(_cstring(data, to_offset(name_rva)).lower())
        desc += 20
    return info


def read_pe(path: str) -> PeInfo:
    with open(path, "rb") as handle:
        return parse_pe(handle.read())
