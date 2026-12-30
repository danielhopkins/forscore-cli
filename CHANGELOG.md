# Changelog

## 2.8.0 (2026-12-30)

### Important: values from older versions can be wrong

Older versions stored some values wrong in the forScore library:

- **2.6.0 and older: every key** that you set with `scores edit --key`, `bookmarks edit --key`
  or `import csv`. "C Major" was stored as Cb Major, "F# Major" as F Major, "Bb Major" as
  A Major. Those versions also read keys wrong, so they showed their own values as correct.
  Version 2.7.0 stores and reads keys correctly.
- **2.7.0 and older: every rating and difficulty** that you set with `--rating`, `--difficulty`
  or `import csv`. The number was stored where forScore expects a link.

`edit` also wrote the wrong key to the sync file, so it can be on your other devices too.
Ratings and difficulties are correct in the sync file.

This version stores all values correctly, but it does **not** repair old ones. To find them:

```bash
forscore fixes suspect-values
```

The command changes no data. SQLite can make `-shm` and `-wal` files next to the database.

The command cannot be sure about most keys, because an old wrong value looks the same as a normal
one: 700 is Bb Major if you set it in forScore, and a wrong B Major if 2.6.0 or older set it.
Check each value, then correct it in forScore or with `forscore scores edit`. A value that you
checked or corrected can stay in the list.

**Do not import CSV files that version 2.6.0 or older exported.** Their keys are wrong: C Major
is in the file as "C# Major". Export a new file with this version. Version 2.7.0 exports keys
correctly.

### Added

- `fixes suspect-values` lists keys, ratings and difficulties that an older version may have
  stored wrong (see above), and says how sure each one is. `--all` also lists unlikely ones.
  `--json` is available.
- `scores edit --tags` now works. It replaces all tags of the score, and `--tags ""` removes them.
  Before, it did nothing and reported success.
- `edit` and `import csv` accept the keys Cb, E#, B# and Fb.

### Changed

- Ratings are 1-5 and difficulties are 1-3, as in forScore. Before, the limits were 6 and 5.
- `edit` checks all values before it writes. If one value is refused, nothing changes.
- `import csv` names each key, rating and difficulty that it refuses, and counts them. If the
  file cannot be read to the end, nothing changes.
- `import csv` does not count a score, and does not mark it as modified, if its row changes
  nothing. A key cell that has only spaces is empty.
- A rating or difficulty that the library does not have yet is refused. Set it once in forScore,
  then try again.
- Key codes with a wrong middle or last digit are not shown as a key.

### JSON output

- `keywords` and `labels` of a score now have values. They were always empty.
- `setlists show --json` and `libraries show --json` no longer print a title line before the JSON.
- `bookmarks ls --json` prints `[]` if there are no bookmarks.
- All fields are always there again. Version 2.7.0 left out the empty fields of scores and the
  empty `uuid` of setlists. A field without a value is `null` or `[]`.

### Fixed

- `scores show` and `export csv` show tags and labels.
- `composers ls --unused` works.
- A new genre no longer uses a database ID that forScore can use again.

## 2.7.0 (2026-12-30)

- Keys use the codes of forScore (thanks to Brent Beardsley, #1). `edit` and `import csv` store
  them correctly. In JSON, `key.note` and `key.mode` are now correct. `key.code` is still the
  number in the library.
- `tags ls` shows the tag names (thanks to Brent Beardsley, #2).
- JSON leaves out the empty fields of scores and the empty `uuid` of setlists.
