- **EPLAN parts import, tidied data:** manufacturers given by their name (`Siemens`,
  `Phoenix Contact`, `Weidmüller`) become their EPLAN code, so the manufacturer filter
  lists each once, and the search finds parts by the name of their manufacturer too.
  Voltages, currents and powers are written one way (`24`, `24V` → `24 V`,
  `230-480` → `230–480 V`, `DC 24V` → `24 V DC`), single pieces are the quantity unit
  `Piece`, and the series of a part (`P_ARTICLE_GROUPNUMBER`), its EAN and its UL
  certificate are read.
- Parts files written in the Windows code page (Pilz) keep their letters: `Stück` and
  `60 °C` instead of `St?ck`.
- `parts_import --master_data <folder>` takes the definitions of the symbols that
  macros only name from a folder of EPLAN symbol library exports; placeholder objects
  without a symbol (Pilz) and potential connection points are read.
- **Parts server, EDZ uploads:** the web page takes EPLAN Data Portal archives of up to
  10 GB (*Administration › Import parts › Upload EDZ files*) and imports them one after
  the other in the background with `openecraft-cli`, showing the progress of each.
  `--master-data` names a folder of symbol library exports for these imports; the server
  ships no EPLAN data.
- Archives larger than 256 MB are unpacked to a temporary folder and imported in steps of
  2,000 parts files; a step that fails is reported and the import goes on. Their parts
  keep their data sheets (`$(MD_DOCUMENTS)`) and 3D macros as files, as small archives
  already did, and a part merged into a catalog the server lacks is imported without it.
- Circuit breakers (EPLAN product group 194) whose data give only contacts, one function
  for all poles or one per pole, become breakers of their poles (`N1 1 3 5 N2 2 4 6`)
  instead of an empty box; designations the data repeat (`1 2 2 4` for `1 2 3 4`) are
  corrected.
- The folder of EPLAN symbol library exports is a setting of the editor too
  (*Settings › General › EPLAN symbol libraries*); OpenECraft ships no such libraries.
- The parts server's web page lists the EPLAN symbol libraries its imports use
  (*Administration › Import parts › EPLAN symbol libraries*): further exports are
  uploaded there, and each library is switched on or off or deleted.
