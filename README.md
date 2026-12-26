# Community Dental

A native Rust dental practice management program, written as a drop-in replacement for **Open Dental 24.3**. It uses
the same MySQL/MariaDB database and schema, unchanged, and writes data the way 24.3 does. An office can run Community
Dental and Open Dental 24.3 on separate computers against one database, and move over a workstation at a time.

> **Project status: development has stopped (December 2026).** No further work is planned. The code is published as
> it stands, under the AGPL, for anyone who wants to use, study or continue it. What is left is listed in
> [REMAINING.md](REMAINING.md).
>
> Community Dental is not a product of Open Dental Software, Inc., which does not endorse it. "Open Dental" is named
> only to say which database and version it works with.

## How complete it is

| Measure | Estimate |
|---|---|
| Everyday front-desk and clinical work | about 85–90% |
| All offline features of 24.3 | about 70% |
| Including online services (not built on purpose) | about 55–60% |

Most features were checked by running Open Dental 24.3's own code and Community Dental's on the same test database,
then comparing every row written, every grid and every printed line. That covers 88 reference programs and thousands
of cases.

**It has only been tested on copies of the demo database.** Before you use it with a working practice:

- back up the database;
- try it on a copy first;
- keep 24.3 on at least one computer.

There is no warranty: see the license.

## Side by side with Open Dental 24.3

- **Schema and version:** the schema and DataBaseVersion are never changed, and enums use 24.3's numbering.
- **Other workstations:** their changes are picked up from the signal table every 2 seconds.
- **Row hashes:** the per-row tamper hashes (SecurityHash) are not written, because they need a closed library. 24.3 may
  show a data-integrity warning for rows Community Dental changed, which staff can ignore. The audit log's own hash
  is kept.
- **Database password:** an encrypted password in FreeDentalConfig.xml (MySQLPassHash) can't be read, so it has to be
  typed once.

## Install

Download `CommunityDental-Setup-x64.exe` from the [Releases](../../releases) page and run it. You can also take the
portable `community-dental.exe` from the zip.

When it starts, the program reads `FreeDentalConfig.xml` from beside itself or from an existing Open Dental folder under
`C:\Program Files (x86)`. You can also pass the file's path as the first argument:

    community-dental.exe C:\path\to\FreeDentalConfig.xml

### Build from source

    cargo build --release
    target\release\community-dental.exe

The installer is built by GitHub Actions (`.github/workflows/release.yml`) when a `v*` tag is pushed.

## What is built

- **Appointments:**
  - the day and week views with their printouts;
  - the side panel: calendar, waiting room, schedules, production and goal, lab summary, confirmation status;
  - the pinboard, moving and resizing, Edit Appointment with procedures, pickers, lab cases and fields;
  - breaking and completing appointments, blockouts with cut/copy/paste;
  - the openings search and advanced search;
  - the Lists: recall, reactivations, confirmations, ASAP, planned tracker, unscheduled, radiology and insurance
    verification.
- **Family:**
  - patient information and editing, the toolbar (add, delete, set guarantor, move, super families);
  - insurance plans with the patient-plan section, Add Insurance, discount plans, patient fields;
  - popups and recall.
- **Account:**
  - the ledger and aging, payments and allocation, adjustments;
  - claims (create, edit, receive by procedure or total, supplemental, split, preauthorizations, checks and deposits,
    EOB scans);
  - payment plans (insurance, dynamic, installment), repeating charges, income transfers;
  - statements and billing (including super family, invoice and limited), the communications log, the
    insurance-remaining box.
- **Treatment Plan:** plans and saved plans, signatures, printing, Discount, Update Fees, Plan Appt, insurance
  estimates (checked on 11,896 cases).
- **Chart:**
  - the tooth chart, entering treatment, Edit Procedure with the medical fields, progress notes;
  - the Missing Teeth, Primary, Movements, Planned Appts and Show tabs with saved chart views;
  - group notes, the ortho chart, perio, prescriptions, medical and allergies, auto notes and automation.
- **Images:** documents and mounts, the mount layout editor, DICOM, printing.
- **Manage:** tasks, commlogs, email (HTML, templates, images), letter merge, time clock, supplies, accounting,
  deposits, backups.
- **Reports:**
  - the standard, daily, monthly, lists, accounting and public health reports, in their 24.3 print layouts;
  - user queries.
- **Tools:**
  - repeating, finance and late charges;
  - the audit trail;
  - Database Maintenance (all 195 checks), the merge tools, most Misc Tools;
  - certifications, evaluations, the setup wizard, public health screening, the 834 insurance import.
- **Setup:** the preferences windows, definitions, providers, operatories, schedules, fee schedules and groups,
  clinics, security and users, sheets (fill, print, PDF, signatures), claim forms, display fields, alert categories,
  code groups, printers and data paths.
- **Electronic claims and ERAs:**
  - 837 creation;
  - 835 ERA import, processing and printing.
- **Other:** spell check, and a voice-note tool (Wave) that needs its own key.

Online services (clearinghouse connections, eRx, texting, Web Sched, patient portal, card processing), EHR-only
features, Canadian-only and Transworld features are not built on purpose.

## Layout

| Folder | Content |
|---|---|
| `crates/cd-model` | Tables and enums, generated by `tools/gen_model.py` from the C# data layer (command below) |
| `crates/cd-db` | Connection, and select/insert/update for any table |
| `crates/cd-core` | Rules: log on, permissions, audit trail, chart, notes, appointments, insurance estimates, treatment plans, account and aging, recalls, Wave |
| `crates/cd-app` | The windows (egui) |
| `reference` | The open source C# program to port from. Not part of this program, not in version control |

## Tests

They need `cdtest`, a throwaway copy of the demo database, on 127.0.0.1:3306 (user root, no password), and write to it.

    cargo test --workspace
    cargo test -p cd-app microphone -- --ignored          # needs a microphone
    cargo test -p cd-app wave_writes -- --ignored         # uses a minute of the Wave plan

## Generating the model

    python -I tools/gen_model.py reference/<program>/<business layer> crates/cd-model/src/generated --match=<24.3 business layer> Old=New ...

`Old=New` replaces words in enum names; the original program's names become `Main` and `Practice`. `--match` gives every enum 24.3 also has 24.3's numbering, so values stored by 24.3 workstations sharing the database mean the same here; members only the newer layout has are kept where they don't clash.

## Where the code comes from

Ported only from open source: the original program's 24.3 (GPL) and the fork built on it (AGPL), so this program is
AGPL-3.0-or-later. No code of later releases is used, decompiled or otherwise. NOTICE names the works and their authors,
which their licenses require: keep that file with the program.
