# Watchy

Lightweight time tracker for Windows. A tiny background watcher records which window is in front and when you are
away; a window shows the time per program, per group and per day. Groups are yours: games, video editing, AI, work,
projects — whatever you define. Everything stays on your computer.

![icon](assets/icon.png)

- **Watcher** (`watchy-watcher.exe`, ~220 KB, ~5 MB RAM, no window, no dependencies): polls the foreground window once
  a second, writes plain-text logs, marks time without keyboard / mouse input as away (3 minutes by default).
- **Window** (`watchy.exe`, egui): overview with a day timeline or day columns and the hours of the day (minutes of
  each hour; for several days the sum per hour), groups, days, windows and files, programs to record, configs,
  details. The report refreshes itself every 30 s while the period includes today («↻ Обновить» to refresh at once).
  Light and dark theme follow Windows.
- **Clickable charts**: one switch «Программы | Группы» decides what every chart and bar is split by. A click on a
  bar, a legend item or a row selects that program or group: it keeps its colour everywhere, the rest turns grey
  (click again, the chip next to the title or Esc to clear). In a longer period a click on a day in the chart of the
  days selects the day: the cards below (timeline, hours, programs, groups) and the other tabs show only that day.
  Picking a group while the charts are by program (or the other way round) switches the charts for the selection;
  clearing it switches them back.
- **Program names**: «Программы» → ✎ gives a program another name (for an exe whose file name says little, e.g.
  `steamwebhelper.exe` → Steam). The name is used everywhere at once; the log keeps the exe, so it can be changed back.
- **Colours**: a group has the colour set in its config, else one chosen by its name; a program has a fixed colour
  (known programs) or one by its name. So colours stay the same across periods and refreshes.
- **Groups and rules**: a window goes to a group by a rule — *program* (exe name), *in title* (text in the window title)
  or *file* (file name shown in the title). The most specific rule wins: file, then title, then program.
- **Current group**: pick a group in the sidebar and all time goes to it until you end it.
- **Groups by number** (optional, per config): a number in the file name or title (5–9 digits or a code like AB1234)
  is the group — handy for project or order numbers. Known numbers and their aliases can come from a folder (one
  subfolder per project) or a JSON list. A *main program* can pull the windows around it in time into its group.
- **Configs**: each config is its own set of groups and rules over the same log; switch between them, create, copy,
  edit them in the window, export and import them as JSON.

UI language: Russian.

## Install

Requirements to build: Rust (stable, MSVC toolchain) on Windows. The exe icon needs `rc.exe` from the Windows SDK
(found automatically; without it the build only warns).

```powershell
cargo build --release
powershell -ExecutionPolicy Bypass -File install.ps1 -Autostart -DesktopShortcut
```

`install.ps1` copies the exes to `%LOCALAPPDATA%\Programs\Watchy` (`-Dir` to change), starts the watcher, and with
`-Autostart` / `-DesktopShortcut` creates the shortcuts. `-Portable` keeps the data next to the exes (`<Dir>\data`).

## Data

Folder: env `WATCHY_DIR`, else `data` next to the exe (portable), else `%APPDATA%\Watchy`.

| File | What |
| --- | --- |
| `log\YYYY-MM-DD.tsv` | records: `W start end exe title`, `A start end` (away), `S time text`; times in epoch ms |
| `programs.txt` | which programs are recorded: `*` = all, `-name.exe` = never, `name.exe` = this one |
| `names.txt` | your names of programs, `exe = Name` (the same name for two programs counts them as one) |
| `settings.txt` | `idle_s` (away after N seconds, default 180), `poll_ms` (default 1000), `active` (config) |
| `configs\<id>.json` | configs |
| `state\<id>.current.tsv` | current group changes of a config |

## Config format

```json
{
  "watchy_config": 1,
  "name": "My groups",
  "note": "",
  "scope": [],
  "fallback": "No group",
  "groups": [
    {"name": "AI", "color": "#8E5CF7", "rules": [{"title": "ChatGPT"}, {"app": "claude.exe"}]},
    {"name": "Games", "color": "#E5484D", "rules": [{"app": "game.exe"}]},
    {"name": "Report", "rules": [{"file": "Report 2026.xlsx"}]}
  ],
  "numbers": {
    "enabled": false,
    "known_only": false,
    "anchor_app": "",
    "anchor_minutes": 30,
    "carry_minutes": 30,
    "apps": ["cad.exe", "excel.exe"],
    "sources": [
      {"folder": "D:\\Projects"},
      {"json": "D:\\projects.json", "items": "projects", "id": "number", "aliases": ["other_numbers"],
       "tag": "type", "prefer": {"status": "active"}}
    ]
  }
}
```

- `scope`: exe names the config splits into groups; empty = every recorded program. Other programs are still shown,
  as «другие программы», without groups, main program or numbers.
- `fallback`: name for in-scope time that no rule assigns.
- `numbers.sources`: `folder` — each subfolder is a group, the numbers in its name are the group's numbers;
  `json` — `items` is a dot path to the list (`*` walks every key or element), `id` the field with the group name,
  `aliases` fields with more numbers, `tag` a field shown next to the group (`*` = the key matched by the first `*`),
  `prefer` gives priority on conflicts.
- `numbers.apps`: programs where the number, the main program and the carry work (empty = every program of the
  config). The other programs get groups only from rules, else their time goes to `fallback` — so a config can count
  every program while only the work programs get project numbers.
- `anchor_app` (main program): windows of other programs within ±`anchor_minutes` of its windows go to its group
  (the group with the most time in that window, then the nearest). `carry_minutes`: a window without a group takes the
  group of the previous window if the gap is not longer.

Rule order: out of scope → current group → file rule → title rule → program rule → main program → own number →
carry → fallback.

## Build and test

```powershell
cargo test
cargo build --release
```

Crates: `watchy-core` (log format, local calendar, recording filter, configs, groups; only `serde_json`),
`watchy-watcher` (no dependencies besides the core), `watchy` (eframe / egui).

## License

MIT — see [LICENSE](LICENSE).

---

## Кратко по-русски

Watchy — лёгкий учёт времени для Windows. Фоновый watcher записывает, какое окно впереди и когда вас нет за
компьютером. Окно показывает время по программам, группам и дням. Группы настраиваете вы: игры, монтаж, ИИ, работа,
проекты. Правила: программа, текст в заголовке, файл. Есть текущая группа, группы по номеру в названии и конфиги —
свои наборы групп, которые можно создавать в окне, экспортировать и импортировать. Все данные остаются на компьютере.
