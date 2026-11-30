# Third-party data

The programs built from this repository are licensed as `LICENSE-MIT` and
`LICENSE-APACHE` say. They carry data that is not this project's own, listed
here with what each is under. No third-party program code is listed here:
this file is about data compiled into the programs.

## IANA Time Zone Database

Every zone of release 2026f of the Time Zone Database
(<https://www.iana.org/time-zones>), compiled by the `zic` of the same
release, is carried in `crates/alt-os/src/zone/database.bin` and so in every
program that reads a time zone.

The database is in the public domain. Its `LICENSE` file reads: "Unless
specified below, all files in the tz code and data (including this LICENSE
file) are in the public domain." The files it specifies are three of the
code (`date.c`, `newstrftime.3`, `strftime.c`), of which nothing is carried.

## Unicode data

Under the Unicode License V3, reproduced below:

- the table of CLDR 49 that tells which zone a time zone of Windows is
  (`common/supplemental/windowsZones.xml`), carried in the same
  `crates/alt-os/src/zone/database.bin`
- tables made from the Unicode Character Database and the IDNA data of
  Unicode 17.0.0 (`IdnaMappingTable.txt`, `UnicodeData.txt`,
  `DerivedNormalizationProps.txt`, `DerivedBidiClass.txt`,
  `DerivedJoiningType.txt`), in `crates/alt-url/src/idna/tables.rs`
- tables of character classes and letter cases made from the character
  properties of Unicode 16.0.0, in `crates/alt-regex/src/tables.rs` and
  `crates/alt-cli/src/patterns/word.rs`

UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2026 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
