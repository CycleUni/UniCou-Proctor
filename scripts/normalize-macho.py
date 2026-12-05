#!/usr/bin/env python3
"""Set the LC_UUID of a 64-bit little-endian Mach-O file to the first 16 bytes of the SHA-256 of the file with the UUID zeroed."""
import hashlib, struct, sys

LC_UUID = 0x1B
path = sys.argv[1]
data = bytearray(open(path, "rb").read())
magic, = struct.unpack_from("<I", data, 0)
if magic != 0xFEEDFACF:
    sys.exit(f"{path}: not a 64-bit little-endian Mach-O file")
ncmds, = struct.unpack_from("<I", data, 16)
off = 32
for _ in range(ncmds):
    cmd, size = struct.unpack_from("<II", data, off)
    if cmd == LC_UUID:
        data[off + 8 : off + 24] = bytes(16)
        data[off + 8 : off + 24] = hashlib.sha256(data).digest()[:16]
        open(path, "wb").write(data)
        sys.exit(0)
    off += size
sys.exit(f"{path}: no LC_UUID")
