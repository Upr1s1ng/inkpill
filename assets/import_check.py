"""Stops a build that would not start on older Windows 10 or on a PC without the Visual C++ runtime.

    python assets/import_check.py inkpill.exe            check
    python assets/import_check.py inkpill.exe --update   write assets/imports.txt again

Windows refuses to start a program when one function it links to is missing. assets/imports.txt lists
the functions known to exist in Windows 10 1607. Before adding one, read "Minimum supported client" on
its Microsoft page; anything newer goes through util::system_fn instead.
"""
import pathlib
import struct
import sys

LIST = pathlib.Path(__file__).with_name("imports.txt")
# Used by Rust itself, which supports every Windows 10. A newer Rust may pick other functions.
SKIP = ("kernel32.dll", "ntdll.dll", "api-ms-win-", "bcryptprimitives.dll")


def imports(path):
    d = pathlib.Path(path).read_bytes()
    pe = struct.unpack_from("<I", d, 0x3C)[0]
    count, opt_size = struct.unpack_from("<H", d, pe + 6)[0], struct.unpack_from("<H", d, pe + 20)[0]
    opt = pe + 24
    if struct.unpack_from("<H", d, opt)[0] != 0x20B:
        sys.exit("not a 64-bit program")
    sections = [struct.unpack_from("<4I", d, opt + opt_size + 40 * i + 8) for i in range(count)]

    def at(rva):
        for _, start, size, raw in sections:
            if start <= rva < start + size:
                return rva - start + raw
        sys.exit(f"address {rva:#x} is outside the file")

    def text(pos):
        return d[pos:d.index(b"\0", pos)].decode()

    found = set()
    table = at(struct.unpack_from("<I", d, opt + 112 + 8)[0])
    while True:
        names, _, _, dll, first = struct.unpack_from("<5I", d, table)
        if not dll:
            return found
        table += 20
        name, pos = text(at(dll)).lower(), at(names or first)
        while entry := struct.unpack_from("<Q", d, pos)[0]:
            pos += 8
            found.add(f"{name} " + (f"#{entry & 0xFFFF}" if entry >> 63 else text(at(entry) + 2)))


found = {i for i in imports(sys.argv[1]) if not i.startswith(SKIP)}
if "--update" in sys.argv:
    LIST.write_text("\n".join(sorted(found)) + "\n", encoding="utf-8", newline="\n")
    sys.exit(print(f"{len(found)} functions written"))
new = sorted(found - set(LIST.read_text(encoding="utf-8").split("\n")))
if new:
    sys.exit("Not in assets/imports.txt, so Inkpill may not start on Windows 10 1607:\n  " + "\n  ".join(new))
print(f"{len(found)} functions, all in Windows 10 1607")
