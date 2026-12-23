# Community Dental

A native Rust program for a dental practice database (MySQL or MariaDB). The goal is a full replacement for the program
already in use. **It is far from that today**: see the table below.

It is not meant to run next to the other program on one database. Data moves between the two by an import/export step,
which is not written yet.

**Do not use it with a working practice yet.** It has only been tried on a copy of the demo database.

## Try it

    cargo build --release
    target\release\community-dental.exe demo\FreeDentalConfig.xml

Without an argument it reads the `FreeDentalConfig.xml` beside the program or in a program folder. Recording visits
needs a `WAVE_API_KEY` environment variable, and made-up visits only until Wave has signed a BAA with the practice.

## What works

| Part | State |
|---|---|
| All 500 tables of the 26.2 schema, read and written with the original rules per column | generated; every table of the demo database reads |
| Log on and off, lock-out after failed attempts, log-off after inactivity | works |
| Permissions, with date limits | for the actions below |
| Audit trail, with its tamper-check hash | works |
| Main window as in 24.3: menu, patient toolbar, module bar (Appts, Family, Account, Tx Plan, Chart, Images, Manage), patient in the title | works; Account, Tx Plan, Images and Manage say "not built yet" |
| Select Patient window | works; simpler than the original (one search box, fewer columns) |
| Family module: patient information (the office's display fields), family members, recall, insurance plans with benefits and insurance history, discount plans | works; read only, no toolbar actions yet |
| Commlog window from the toolbar (type, mode, sent or received, note) | works |
| Edit Appointment window (double-click an appointment), laid out as 24.3's: patient, fields, procedures, commlogs, time bar, status, confirmation, providers, assistant, times, note, audit trail | saves notes, confirmation, ASAP, providers, assistant, times, length and provider time, attached procedures, with history and audit as 24.3. Delete (with "Delete appointment?" and the offer to keep the note as a commlog), status changes to the unscheduled list (with the recall rule) and to broken when no Missed or Cancelled procedure is charted, the required procedure (saved, then kept open as 24.3 does), Close taking a new appointment away again. Setting complete, breaking with a charted procedure, quick add, adding or deleting procedures, pinboard and the pickers are not built yet and say so |
| Making an appointment: double-click an empty place in the book | as 24.3: permission and "block scheduling" blockout checks, Select Patient, the Other Appointments window when the patient has outstanding appointments, the offer to use an unscheduled appointment, then Edit Appointment for the new one with the provider of that operatory and schedule. Saved with history and audit; shortened to fit, or sent to the unscheduled list when its start overlaps (the pinboard is not built yet) |
| Other Appointments window, laid out as 24.3's | family recall, notes, the patient's appointments with 24.3's colors and planned-appointment rules; Go To Appt, Create New Appt, double-click to edit. Pinboard, recall, patient note and Planned Appt Done are not built yet |
| Progress notes (procedures and commlogs) | works |
| New commlog, addition to a procedure note, with history and signature alert | works; always unsigned |
| Visit recording and SOAP draft with Wave (the WisprNotes plugin) | Wave works; the recorder has not been run with a microphone yet |
| Appointment book, one day, drawn as 24.3 draws it: appointment views (F1-F12), time bars with :10-:50 marks, provider bars with schedules and booked time, open/closed hours per operatory, provider strips, blockouts, appointment blocks with provider time, the view's text elements, confirmation circle, broken X, current-time line | works; read only. Click selects the patient, double-click opens the chart |
| Booking and moving appointments, account, claims, payments, insurance, treatment plans, tooth chart, perio, imaging, prescriptions, recall, reports, eServices, setup | not started |
| Import/export to move a database between this program and the other one | not started |

The data layer writes every table. The other program's `SecurityHash` columns (its tamper detection) are neither
computed nor checked, as in the OpenPMS fork: new rows get an empty hash and existing hashes are left as they are. What
is missing for appointments, claims and payments is the per-screen logic, not the ability to write them.

It refuses what it cannot do correctly yet, instead of guessing:

- Signing notes: the signature covers the note text and is made by a closed library.
- An encrypted database password in `FreeDentalConfig.xml`: it has to be typed.
- Users restricted to clinics, users who must change their password, and offices that log on through eClinicalWorks.
- Databases older than 24.3 or newer than 26.2. The schema is never changed.

Not done yet, and not refused: a user's own inactivity limit (only the office's is applied), quick paste notes, upgrading
old MD5 passwords, and telling other workstations at once that something changed.

## Layout

| Folder | Content |
|---|---|
| `crates/cd-model` | Tables and enums, generated by `tools/gen_model.py` from the C# data layer (command below) |
| `crates/cd-db` | Connection, and select/insert/update for any table |
| `crates/cd-core` | Rules: log on, permissions, audit trail, chart, notes, Wave |
| `crates/cd-app` | The windows (egui) |
| `reference` | The open source C# program to port from. Not part of this program, not in version control |

## Tests

They need `cdtest`, a throwaway copy of the demo database, on 127.0.0.1:3306 (user root, no password), and write to it.

    cargo test --workspace
    cargo test -p cd-app microphone -- --ignored          # needs a microphone
    cargo test -p cd-app wave_writes -- --ignored         # uses a minute of the Wave plan

## Generating the model

    python -I tools/gen_model.py reference/<program>/<business layer> crates/cd-model/src/generated Old=New ...

`Old=New` replaces words in enum names; the original program's names become `Main` and `Practice`.

## Where the code comes from

Ported only from open source: the original program's 24.3 (GPL) and the fork built on it (AGPL), so this program is
AGPL-3.0-or-later. No code of later releases is used, decompiled or otherwise. NOTICE names the works and their authors,
which their licenses require: keep that file with the program.
