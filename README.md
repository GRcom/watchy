# Watchy

Lightweight time tracker for Windows. A tiny background watcher records which window is in front and when you are
away; a window shows the time per program, per group and per day. Groups are yours: games, video editing, AI, work,
projects — whatever you define. Your records stay on your computer; the only network access is the check for new
releases on GitHub (can be turned off).

![icon](assets/icon.png)

- **Watcher** (`watchy-watcher.exe`, ~220 KB, ~5 MB RAM, no window, no dependencies): polls the foreground window once
  a second, writes plain-text logs, marks time without keyboard / mouse input as away (3 minutes by default).
- **Window** (`watchy.exe`, egui): overview with a day timeline or day columns and the hours of the day (minutes of
  each hour; for several days the sum per hour), groups, days, timer sessions, corrections, settings; in the advanced
  mode also windows and files, programs to record, configs, details. Layout after the author's design code (Fluent
  palette, page tabs in the top row, right column with the current group and the timer goal, status bar with the
  watcher state and the last notice). The report refreshes itself every 30 s while the period includes today (↻ to
  refresh at once).
- **Own title bar** (as Argus): no system title bar, the row with the tabs is the title bar. Drag its empty part to
  move the window, double-click it to maximize or restore, the window buttons sit at its right end, the edges resize
  the window; Windows 11 draws rounded corners and a thin border. Tabs that do not fit (large text, narrow window)
  go into «Ещё». The timer window keeps the system title bar.
- **Simple and advanced mode**: the simple mode (default) shows Обзор, Группы, По дням, Таймер, Правка, Настройки
  and hides the rest; «Настройки» → «Расширенный режим» shows every tab, the hours chart and the config choice.
- **Look and accessibility** («Настройки», saved in `view.txt`, both windows follow at once): theme (as Windows /
  light / dark), six accent colours, text size 100–175 %, high contrast, no animation, chart colours: standard,
  Okabe–Ito for colour blindness (protan, deutan, tritan) or shades of the accent. Colour is never the only sign:
  every series is named in the legend and the hover text.
- **Rare programs**: with the charts by program, programs with less than 10 minutes per day with records (a week
  with 5 such days: less than 50 minutes) are one row and one series «Редкие программы»; the threshold is in
  «Настройки» (0 = show all).
- **Corrections** («Правка»): when time went to the wrong group or should not count, pick a day, a span and one
  program or all, then «Отнести к группе» or «Не учитывать». The list of the day shows how time counts now
  («Выбрать» fills the form); a correction can be undone. The log itself is never changed (`fixes.tsv`). Timer
  sessions are changed («Изменить»: group, note) or deleted on the «Таймер» tab.
- **Updates**: Watchy looks for a newer release on GitHub 5 s after the start and every 6 hours; by default it
  installs it by itself and asks to reopen the window («Перезапустить» in the status bar). See *Updates* below.
- **Clickable charts**: one switch «Программы | Группы» decides what every chart and bar is split by. A click on a
  bar, a legend item or a row selects that program or group: it keeps its colour everywhere, the rest turns grey
  (click again, the chip next to the title or Esc to clear). In a longer period a click on a day in the chart of the
  days selects the day: the cards below (timeline, hours, programs, groups) and the other tabs show only that day.
  Picking a group while the charts are by program (or the other way round) switches the charts for the selection;
  clearing it switches them back.
- **Program names**: «Программы» → ✎ gives a program another name (for an exe whose file name says little, e.g.
  `steamwebhelper.exe` → Steam). The name is used everywhere at once; the log keeps the exe, so it can be changed back.
- **Colours**: a group has the colour set in its config, else one chosen by its name; a program has a fixed colour
  (known programs) or one by its name. So colours stay the same across periods and refreshes. The colour-blind and
  one-colour sets ignore the fixed and the config colours.
- **Groups and rules**: a window goes to a group by a rule — *program* (exe name), *in title* (text in the window title)
  or *file* (file name shown in the title). The most specific rule wins: file, then title, then program.
- **Current group**: pick a group in the right column and all time goes to it until you end it.
- **Groups by number** (optional, per config): a number in the file name or title (5–9 digits or a code like AB1234)
  is the group — handy for project or order numbers. Known numbers and their aliases can come from a folder (one
  subfolder per project) or a JSON list. A *main program* can pull the windows around it in time into its group.
- **Configs**: each config is its own set of groups and rules over the same log; switch between them, create, copy,
  edit them in the window, export and import them as JSON.
- **Timer** (`watchy.exe --timer`, or «Открыть таймер» on the «Таймер» tab): a small pomodoro window that can stay on
  top of the others (📌). It opens in the bottom-right corner of the screen, above the taskbar, so it does not cover
  the main window's tabs; moved elsewhere, it opens there next time. Work 25 min, break 5, a long break 15 after every 4 sessions (⚙ to change). Each session
  has an optional *site or group* and a *note* («чем занимаюсь»); the note of the last session can be changed later
  (✎). While a session with a group runs, the time of windows **without a group of their own** — the browser, mail,
  a messenger, any program the config does not split — goes to that group (a window with its own rule or number,
  e.g. another site's drawing, keeps its group; the current group still wins). A session counts in a config whose
  group it is, or, in a config that splits by numbers, as a number (an alias resolves to its group).
- **Daily goal in small steps**: a goal of full sessions per day (run to the end) that starts at 3, grows by 1 after
  3 days in a row with the goal met and drops by 1 after 3 days in a row without it (never below 1; days without
  sessions do not count). The «Таймер» tab lists the sessions of the period with their programs and the goal per day.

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
| `settings.txt` | `idle_s` (away after N seconds, default 180), `poll_ms` (default 1000, 200–10000), `active` (config) |
| `configs\<id>.json` | configs |
| `state\<id>.current.tsv` | current group changes of a config |
| `timer.txt` | timer settings: `work_min`, `short_min`, `long_min`, `long_every`, `goal_start`, `goal_max`, `step_days`, `on_top`, `sound`, `auto_break`, `auto_work`; `x`, `y` = where the user left the window (screen pixels, written when the timer closes; ignored when that place is off every screen) |
| `focus.tsv` | timer work sessions: `F start end work_ms planned_min group note` (work_ms without pauses) |
| `focus.run` | the session that runs now (saved every 30 s); a timer that finds it after a crash moves it into `focus.tsv` |
| `fixes.tsv` | corrections: `X start end exe group made cfg` (`exe` empty = all programs, `group` empty = not counted; where two overlap, the later line wins; the group is read in the config it was made in, elsewhere like a timer session's group) |
| `view.txt` | view settings: `mode` simple / advanced, `theme`, `accent`, `contrast`, `text` (%), `colors` standard / safe / mono, `still`, `rare_min`, `updates` auto / ask / off |

Next to the exes an update leaves `watchy.old.exe` (the program of windows still open; removed at the next start) and
uses the folder `update\` while it runs.

## Updates

Source: the latest release of `GRcom/watchy` with an asset named `watchy-<version>-windows-x64.zip` that holds
`watchy.exe` and `watchy-watcher.exe` (at the top or in one folder; `README.md`, `LICENSE`, `icon.ico` are copied too).
A release counts when its tag (`v0.3.0`) is newer than the running version.

1. The release comes from the GitHub REST API through `curl.exe` of Windows. When api.github.com does not answer
   (some networks block it, or a `hosts` line sends it elsewhere), the tag comes from the redirect of
   `github.com/GRcom/watchy/releases/latest` and the zip from `…/releases/download/<tag>/watchy-<version>-windows-x64.zip`;
   the side file `<zip>.sha256` on the release gives the checksum. A private repository is read through the GitHub CLI
   with the user's own login (`gh release view`). Nothing about the user is sent (User-Agent `watchy-updater`).
2. The zip is downloaded (curl, or `gh release download`), its size (when known) and SHA-256 are checked, `tar.exe`
   unpacks it into `update\`. Without a SHA-256 (none on the release, or it did not download) nothing is installed; the
   next check tries again.
3. `watchy.exe` is renamed to `watchy.old.exe` (open windows and the timer keep running) and the new one is copied.
4. A changed watcher is asked to stop through an event of its install folder; it writes its open spans and exits (a
   watcher older than 0.3 does not know the event and is ended after 5 s). The new watcher starts through Explorer,
   only if one was running.
5. «Перезапустить» opens the new window and closes the old one.

Modes in «Настройки» → «Обновления»: «Ставить сами» (default), «Спрашивать» (a chip «Есть версия …» with
«Обновить»), «Не проверять». A build run from `target\` never updates itself.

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

### Example: time per site

`examples/sites.json` is the config the author uses to count hours per construction site («площадка»): no named
groups, every group comes from a site number in a file name. Numbers come from a project list
(`examples/projects.json` shows its shape: `formats.<format>.examples[]` with `site_id`, other numbers in `ids` and
`kundenkennung`, `status`) and from the folder names of the current projects. `known_only` counts only numbers from
these lists, so dates and drawing numbers in titles are not taken for sites. AutoCAD is the main program: a PDF or a
photo opened next to a drawing goes to the drawing's site. To use it: put your paths into `numbers.sources`, then
«Конфиги» → «Импорт» (advanced mode).

Rule order: current group → file rule → title rule → program rule → timer session (windows without a group of their
own, also those out of scope) → main program → own number → carry → fallback; out of scope without a timer session →
«другие программы».

## Build and test

```powershell
cargo test
cargo build --release
```

Visual checks only (env, see `View::new` and `timer::run` for all): `WATCHY_TAB=<overview|groups|days|windows|timer|fixes|programs|configs|details|settings>`,
`WATCHY_PRESET=<0..6>`, `WATCHY_THEME=dark`, `WATCHY_TIMER=settings|run` (timer window: settings open / work started
7 minutes ago). Use them with `WATCHY_DIR` pointing to a folder of made-up data.

Crates: `watchy-core` (log format, local calendar, recording filter, configs, groups; only `serde_json`),
`watchy-watcher` (no dependencies besides the core), `watchy` (eframe / egui).

## License

MIT — see [LICENSE](LICENSE).

---

## Кратко по-русски

Watchy — лёгкий учёт времени для Windows. Фоновый watcher записывает, какое окно впереди и когда вас нет за
компьютером. Окно показывает время по программам, группам и дням. Группы настраиваете вы: игры, монтаж, ИИ, работа,
проекты. Правила: программа, текст в заголовке, файл. Есть текущая группа, группы по номеру в названии и конфиги —
свои наборы групп, которые можно создавать в окне, экспортировать и импортировать. Таймер работы и перерывов
(`watchy.exe --timer`) — маленькое окно поверх остальных: у сессии есть площадка или группа и пометка; пока сессия идёт,
время окон без своей группы (браузер, почта) идёт к её площадке. Цель на день растёт и снижается маленькими шагами.
Простой режим (по умолчанию) показывает только главные вкладки; расширенный включается в «Настройках». Там же тема,
акцент, размер текста, высокий контраст, цвета для дальтонизма и порог «редких программ». Вкладка «Правка» относит
промежуток времени к другой группе или убирает его из учёта; журнал при этом не меняется. Новые версии Watchy берёт из
релизов GitHub и ставит сам (можно выключить). У главного окна своя шапка, как в Argus: строка вкладок служит
заголовком окна, кнопки «свернуть / развернуть / закрыть» стоят в ней справа. Записи остаются на компьютере.
