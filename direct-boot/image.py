"""Package the two linked SRAM segments into a reproducible ESP32-S3 image."""
from hashlib import sha256
from pathlib import Path
import struct
import sys

DATA, CODE = 0x3FC98000, 0x40380000
HERE = Path(__file__).resolve().parent
MASKS = "aca067cf52ba6267b4f38bc6225830bfab003c3fd97545b7e7689ba19cae2f1d"
IMAGE = "b094162c25d504bc6b6ddd1b7737b5e9a7d47c8bf7cf55282c89271db956a5a8"


def check(ok, message):
    if not ok:
        raise ValueError(message)


def package(elf):
    check(elf[:7] == b'\x7fELF\x01\x01\x01' and
          struct.unpack_from('<HHI', elf, 16) == (2, 94, 1), 'Expected Xtensa ELF32')
    entry, table = struct.unpack_from('<II', elf, 24)
    size, count = struct.unpack_from('<HH', elf, 42)
    check((size, count) == (32, 2), 'Expected two program headers')
    # ESP image magic, two segments, DIO, 32 MB, 80 MHz, chip 9, appended hash.
    buf = bytearray(struct.pack('<6I', 0x5f0202e9, entry, 0xee, 9, 0xffff00, 0x01000000))
    checksum = 0xef
    for i, (addr, flags) in enumerate(((DATA, 4), (CODE, 5))):
        kind, off, vaddr, paddr, length, mem, perm, _ = struct.unpack_from('<8I', elf, table+i*size)
        check(kind == 1 and vaddr == paddr == addr and perm == flags, 'Unexpected segment')
        check(length == mem and 0 < length <= 32768 and length % 4 == 0
              and off+length <= len(elf), 'Invalid load size')
        chunk = elf[off:off+length]
        if addr == DATA:
            check(chunk[:824] == (HERE/'masks.bin').read_bytes(), 'Typeface mismatch')
        else:
            check(addr <= entry < addr+length and entry % 4 == 0, 'Invalid entry')
        buf.extend(struct.pack('<II', addr, length))
        buf.extend(chunk)
        for byte in chunk:
            checksum ^= byte
    buf.extend(bytes((15-len(buf)) % 16))
    buf.append(checksum)
    buf.extend(sha256(buf).digest())
    return buf


def verify(image):
    masks = (HERE/'masks.bin').read_bytes()
    check(len(masks) == 824 and sha256(masks).hexdigest() == MASKS, 'Unexpected typeface')
    check(len(image) == 9952 and sha256(image).hexdigest() == IMAGE, 'Image differs from release')
    check(sha256(image[:-32]).digest() == image[-32:], 'ESP digest mismatch')
    check(image[32:856] == masks, 'Incorrect font location')
    print(len(image), 'bytes', IMAGE)


if __name__ == '__main__':
    try:
        if len(sys.argv) == 1:
            verify((HERE/'stopwatch-direct.bin').read_bytes())
        elif len(sys.argv) == 3:
            data = package(Path(sys.argv[1]).read_bytes())
            verify(data)
            with Path(sys.argv[2]).open('xb') as out:
                out.write(data)
        else:
            sys.exit('Usage: python3 image.py [INPUT.elf NEW_OUTPUT.bin]')
    except (ValueError, OSError, struct.error) as error:
        sys.exit(str(error))
