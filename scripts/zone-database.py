#!/usr/bin/env python3
"""Builds the zone database alt-os carries, crates/alt-os/src/zone/database.bin.

The database is the IANA time zone database compiled by the zic of the same
release, every zone as the TZif file zic writes for it (`-b slim`), and
beside it the table of CLDR that tells which zone a time zone of Windows is.

    scripts/zone-database.py [--sources DIR] [--check [--offline]]

The three sources are taken from DIR where they are there and fetched to it
where they are not; each is held against the digest written below. Beside
the database goes `database.sums`, which names the digest of each source and
that of the database made from them, so that the file in the tree is held
to its sources without fetching anything.

With --check nothing is written: the file in the tree is held against
`database.sums` and that against the digests below, and then the database is
made again from the sources and compared. With --offline the last step,
which fetches the sources and needs make and a C compiler for zic, is left
out.

To move to a newer release, change the versions and the digests here, run
this, and change the version `crates/alt-os/src/zone/database.rs` says it
carries; its tests hold the file against that version and against
`database.sums`.

The layout of the file, every number big-endian:

    0   8   "altzone1"
    8   16  the release of the zone database, padded with NUL
    24  16  the release of CLDR, padded with NUL
    40  4   Z, how many names of zones
    44  4   W, how many time zones of Windows
    48  4   N, the length of the names
    52  4   D, the length of the compiled zones
    56      Z records of a zone, ascending by the bytes of the name:
            where its name begins in the names, where its file begins in the
            compiled zones, the length of the file (4 each)
            W records of a time zone of Windows, ascending by its name:
            where its name begins in the names, the index of its zone (4 each)
            the names, each ended by NUL
            the compiled zones; names that are links share one
    last 8  FNV-1a (64 bits) of every byte before
"""

import argparse
import hashlib
import pathlib
import struct
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
import xml.etree.ElementTree

TZ = "2026f"
CLDR = "49"

IANA = "https://data.iana.org/time-zones/releases/"
UNICODE = "https://raw.githubusercontent.com/unicode-org/cldr/"

# name, where it is published, SHA-512
SOURCES = [
    (
        f"tzcode{TZ}.tar.gz",
        f"{IANA}tzcode{TZ}.tar.gz",
        "eefcea60c37857214e1eba768d1bbd096de2a8f5afc9a776555552922cc174b3"
        "2892d7442097b699b77efcba4d85649ed7d13e752ffdbcaad1050749c6c7b5aa",
    ),
    (
        f"tzdata{TZ}.tar.gz",
        f"{IANA}tzdata{TZ}.tar.gz",
        "26189803c8b3e903dcc467404e2feefb7d190cb1870249a23577ce31e9dcbf18"
        "7e4704e0b45c8d1366d1c501bb5b53a2e80f8e2828b2163be15e532f6acab52d",
    ),
    (
        f"windowsZones-{CLDR}.xml",
        f"{UNICODE}release-{CLDR}/common/supplemental/windowsZones.xml",
        "46305a023c18502fa4f1b5c6275eb3a0f5842ecd97be1f32d480ce55d4a8b161"
        "d06777ef65082c58f1bfb6d7e26f8939e4deceabe8699fb79efcc3fb6e11b395",
    ),
]

# the files of the release that hold zones, links among them
REGIONS = [
    "africa",
    "antarctica",
    "asia",
    "australasia",
    "etcetera",
    "europe",
    "factory",
    "northamerica",
    "southamerica",
    "backward",
]

ROOT = pathlib.Path(__file__).resolve().parent.parent
DATABASE = ROOT / "crates/alt-os/src/zone/database.bin"
SUMS = DATABASE.with_name("database.sums")


def source(directory, name, url, digest):
    path = directory / name
    if not path.exists():
        with urllib.request.urlopen(url, timeout=60) as response:
            path.write_bytes(response.read())
    found = hashlib.sha512(path.read_bytes()).hexdigest()
    if found != digest:
        sys.exit(f"{path}: SHA-512 is {found}, expected {digest}")
    return path


def compiled(code, data, work):
    """The zones of the release, each name with the file zic writes for it."""
    tree = work / "tz"
    tree.mkdir()
    for archive in (code, data):
        with tarfile.open(archive) as tar:
            tar.extractall(tree, filter="data")
    if (tree / "version").read_text().strip() != TZ:
        sys.exit(f"{data} is not release {TZ}")
    subprocess.run(["make", "zic"], cwd=tree, check=True, stdout=subprocess.DEVNULL)
    out = work / "zones"
    subprocess.run(
        ["./zic", "-b", "slim", "-d", str(out), *REGIONS], cwd=tree, check=True
    )
    zones = {}
    for path in out.rglob("*"):
        if path.is_file():
            content = path.read_bytes()
            if content[:4] != b"TZif":
                sys.exit(f"zic wrote {path}, which is no zone")
            zones[path.relative_to(out).as_posix()] = content
    return zones


def of_windows(table, zones):
    """Each time zone of Windows with the zone that stands for it everywhere."""
    told = {}
    for entry in xml.etree.ElementTree.parse(table).iter("mapZone"):
        if entry.get("territory") == "001":
            name, zone = entry.get("other"), entry.get("type")
            if zone not in zones:
                sys.exit(f"{name} is {zone}, which release {TZ} does not have")
            told[name] = zone
    return told


def fnv(content):
    state = 0xCBF29CE484222325
    for byte in content:
        state = ((state ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return state


def packed(zones, windows):
    names, at = bytearray(), {}

    def named(name):
        if name not in at:
            at[name] = len(names)
            names.extend(name.encode() + b"\0")
        return at[name]

    files, begins = bytearray(), {}
    order = sorted(zones, key=str.encode)
    records = bytearray()
    for name in order:
        content = zones[name]
        if content not in begins:
            begins[content] = len(files)
            files.extend(content)
        records += struct.pack(">III", named(name), begins[content], len(content))
    for name in sorted(windows, key=str.encode):
        records += struct.pack(">II", named(name), order.index(windows[name]))
    head = b"altzone1" + TZ.encode().ljust(16, b"\0") + CLDR.encode().ljust(16, b"\0")
    head += struct.pack(">IIII", len(zones), len(windows), len(names), len(files))
    whole = head + records + names + files
    return whole + struct.pack(">Q", fnv(whole))


def sums(database):
    """What `database.sums` says of a database made from the sources."""
    lines = [f"sha512 {digest}  {name}\n" for name, _, digest in SOURCES]
    lines.append(f"sha256 {hashlib.sha256(database).hexdigest()}  {DATABASE.name}\n")
    return "".join(lines)


def held():
    """Fails unless the file in the tree is the one its sums name."""
    database = DATABASE.read_bytes()
    if SUMS.read_text() != sums(database):
        sys.exit(f"{SUMS} does not name {DATABASE} and the sources of this script")
    if database[8:24].rstrip(b"\0") != TZ.encode():
        sys.exit(f"{DATABASE} is not of release {TZ}")
    if database[24:40].rstrip(b"\0") != CLDR.encode():
        sys.exit(f"{DATABASE} is not of CLDR {CLDR}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--sources", type=pathlib.Path)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--offline", action="store_true")
    arguments = parser.parse_args()
    if arguments.offline and not arguments.check:
        parser.error("--offline goes with --check")
    if arguments.check:
        held()
        print(f"{DATABASE.name} is the file {SUMS.name} names")
    if arguments.offline:
        return
    with tempfile.TemporaryDirectory() as work:
        work = pathlib.Path(work)
        directory = arguments.sources or work
        directory.mkdir(parents=True, exist_ok=True)
        code, data, table = (source(directory, *each) for each in SOURCES)
        zones = compiled(code, data, work)
        database = packed(zones, of_windows(table, zones))
    digest = hashlib.sha256(database).hexdigest()
    print(f"tzdata {TZ}, CLDR {CLDR}: {len(database)} bytes, SHA-256 {digest}")
    if arguments.check:
        if DATABASE.read_bytes() != database:
            sys.exit(f"{DATABASE} is not what the sources give")
    else:
        DATABASE.write_bytes(database)
        SUMS.write_text(sums(database))


if __name__ == "__main__":
    main()
