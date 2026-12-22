"""Fails if a Windows .exe imports a DLL that a clean Windows 11 PC may not have.

Usage: python check_imports.py Claudial.exe

Reads the PE import table directly (no dumpbin, no extra packages) and rejects the
Visual C++ runtime DLLs, which come from the separate VC++ Redistributable.
"""
import struct
import sys

FORBIDDEN = ("vcruntime", "msvcp", "concrt", "vccorlib")


def imports(path):
    data = open(path, "rb").read()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe:pe + 4] != b"PE\0\0":
        raise SystemExit(f"{path}: not a PE file")
    sections = struct.unpack_from("<H", data, pe + 6)[0]
    opt_size = struct.unpack_from("<H", data, pe + 20)[0]
    opt = pe + 24
    magic = struct.unpack_from("<H", data, opt)[0]
    dirs = opt + (112 if magic == 0x20B else 96)
    import_rva = struct.unpack_from("<I", data, dirs + 8)[0]
    table = opt + opt_size
    spans = []
    for i in range(sections):
        s = table + 40 * i
        vsize, va, rsize, raw = struct.unpack_from("<IIII", data, s + 8)
        spans.append((va, max(vsize, rsize), raw))

    def off(rva):
        for va, size, raw in spans:
            if va <= rva < va + size:
                return raw + rva - va
        raise SystemExit(f"{path}: address {rva:#x} is outside every section")

    names = []
    d = off(import_rva)
    while True:
        name_rva = struct.unpack_from("<I", data, d + 12)[0]
        if name_rva == 0:
            break
        o = off(name_rva)
        names.append(data[o:data.index(b"\0", o)].decode("ascii"))
        d += 20
    return names


def main():
    path = sys.argv[1]
    names = imports(path)
    print("imports:", ", ".join(names))
    bad = [n for n in names if n.lower().startswith(FORBIDDEN)]
    if bad:
        print(f"::error::{path} needs the Visual C++ runtime: {', '.join(bad)}")
        sys.exit(1)


if __name__ == "__main__":
    main()
