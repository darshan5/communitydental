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
| Main window as in 24.3: menu, patient toolbar, module bar (Appts, Family, Account, Tx Plan, Chart, Images, Manage), patient in the title | works; Images and Manage say "not built yet" |
| Select Patient window | works; simpler than the original (one search box, fewer columns) |
| Family module: patient information (the office's display fields), family members, recall, insurance plans with benefits and insurance history, discount plans | works; read only, no toolbar actions yet |
| Commlog window from the toolbar (type, mode, sent or received, note) | works |
| Edit Appointment window (double-click an appointment), laid out as 24.3's: patient, fields, procedures, commlogs, time bar, status, confirmation, providers, assistant, times, note, audit trail | saves notes, confirmation, ASAP, providers, assistant, times, length and provider time, attached procedures, with history and audit as 24.3. Delete (with "Delete appointment?" and the offer to keep the note as a commlog), status changes to the unscheduled list (with the recall rule), the required procedure (saved, then kept open as 24.3 does), Close taking a new appointment away again. Setting complete: 24.3's checks, then each procedure completed with its date, provider, default note, missing tooth for an extraction, discount adjustment and insurance estimate with claim history, and the audit entries. Breaking: the Broken Appt Options window, the Missed or Cancelled procedure charted with its fee and estimate, the Broken Appointment Procedure window, the commlog when Setup asks for one, and sending it to the unscheduled list. Recalls are synced as the window closes. Both checked against the compiled 24.3 program, every table they touch. Quick add, adding or deleting procedures, pinboard, the pickers, the broken-appointment adjustment, and changing a completed appointment are not built yet and say so |
| Insurance estimates (fee schedules, allowed fees, copays, fixed benefits, substitutions, percentages, exclusions, waiting periods, capitation, coordination of benefits, PPO write-offs, sales tax; with claim history: deductibles, annual, family and lifetime maximums, age limits and frequency limits, as the Treatment Plan module figures them) | checked against the compiled 24.3 program's results on 11,896 cases |
| Appointments toolbar, as 24.3's: Print, Lists, Pat Appts, Make Appt, Make Recall, Unsched, Break, Complete, Delete | Unsched, Break, Complete and Delete work on the appointment selected in the book, greyed out when none is, with 24.3's questions and checks: the recall rule, "Break appointment?" or the Broken Appt Options window with the charted procedure, Broken Appointment Procedure and the commlog, setting complete with plans, procedures, recall sync and aging, deleting with the note kept as a commlog, and patient notes. Checked against the compiled 24.3 program, every table each button touches. Pat Appts opens Other Appointments. Print, Lists and Make Recall are not built yet and say so |
| Moving and resizing appointments in the book: drag one to another time or operatory, drag its bottom edge | as 24.3: "Move Appointment?", the arrival-time message or question, "Change provider?" for the new spot's providers with "Change length for new provider?", term dates, blockouts, insurance frequency conflicts, "Reset Confirmation Status?", un-breaking a broken appointment, then the procedures' providers and fees, the audit entry and the recall dates. Resizing shortens before the next appointment or an NS blockout. Moves and resizes checked against the compiled 24.3 program, every table. Double-booking rules, prospective operatories, discount plans and moves that must break first are not built yet and say so |
| Pinboard beside the book, and the appointment right-click menu | Copy to Pinboard (right-click menu, Broken Appt Options, Other Appointments), drag from the pinboard onto the book with 24.3's questions (arrival time, provider, length, frequency), the confirmation reset, unscheduled and broken appointments put back on the book, a brand-new appointment getting its first time, Clear (a new appointment that never got a time is deleted). The right-click menu also has Send to Unscheduled List, Break, Set Complete, Delete and Patient Appointments. Drops checked against the compiled 24.3 program, every table. Make Appt (and Create New Appt in Other Appointments without a time) makes an unscheduled appointment and puts it on the pinboard, offering the patient's unscheduled one first. Planned appointments go on the pinboard from Other Appointments and, dropped on the book, become a scheduled copy with their procedures and lab cases (SchedulePlannedApt). The rest of the menu is not built yet and says so |
| Making an appointment: double-click an empty place in the book | as 24.3: permission and "block scheduling" blockout checks, Select Patient, the Other Appointments window when the patient has outstanding appointments, the offer to use an unscheduled appointment, then Edit Appointment for the new one with the provider of that operatory and schedule. Saved with history and audit; shortened to fit, or sent to the unscheduled list when its start overlaps (the pinboard is not built yet) |
| Other Appointments window, laid out as 24.3's | family recall, notes, the patient's appointments with 24.3's colors and planned-appointment rules; Go To Appt, Create New Appt, double-click to edit. Pinboard, recall, patient note and Planned Appt Done are not built yet |
| Account module: the family's aging (0-30 to over 90, total, insurance estimate, balance, patient estimated balance, unearned), the ledger of procedures, insurance payments, adjustments, patient payments and transfers, claims, statements and payment plans with running balances, one patient or the Entire Family, a date range with balance forward, Show Proc Breakdowns, the family balances, the urgent and regular financial notes | ledger rows, balances and aging checked against the compiled 24.3 program, every row and column, for a made-up family with all of those and the demo families; aging is recalculated on every load as 24.3 does, with its SQL. Claims, payment plans, statements and the other toolbar windows are not built yet and say so; families with dynamic payment plans are refused |
| Claims: New Claim in the Account, and the Edit Claim window (double-click a claim) | as 24.3: the primary claim for the selected procedures (or those still to be sent), with 24.3's checks, the estimates sent, claim fields (identifier, relationships, other coverage, providers, billing provider, claim form, code sent, default claim notes, line numbers), the claim's estimates and totals figured again with claim history, snapshots; after Save, the secondary (held) and tertiary claims. Edit Claim saves status, dates, providers, relationship, identifier, prior auth, reference number and note with 24.3's checks, questions and entries, marks lines received, receives claims without assignment of benefits automatically, and deletes or cancels claims as 24.3 does (lines back to estimates). Creation, save, delete and cancel checked against the compiled 24.3 program, every table. Receiving payments, insurance checks, sending, printing, preauthorizations, medical claims and attachments are not built yet and say so |
| Payment window (Payment button, or double-click a payment) | as 24.3: the amount box, the payment inserted, the family's Outstanding Charges with existing credits linked explicitly and implicitly (24.3's bucket layers, insurance paid as total, adjustments offsetting), the auto split (selected ledger entries paid first), Pay on chosen charges, Add Partial, deleting splits, Save with its checks and audit entries, Delete and Cancel, and the Pay Split window (Add Manual, double-click a split: patient, provider, unearned type, payment plan, attach a procedure with its breakdown, 24.3's checks and entries). Charges, splits, save, edit, delete, cancel and Pay checked against the compiled 24.3 program, every table. Patient payment plans count as 24.3 counts them: plan credits take value from their procedures and the due debits (principal and interest) become the charges to pay, with splits on the guarantor. Not built yet and say so: dynamic and insurance payment plans, plans reaching outside the family, income transfers, credit cards, attaching a split to an adjustment or to another family's patient, grouping and filters, prefer-this-patient, clinics, accounting links |
| Edit Adjustment window (Adjustment button, or double-click an adjustment), with the Select Procedure picker | as 24.3: additions and subtractions by the user's allowed types, dates, amount, provider (and clinic), note, attaching the selected or a picked procedure with its breakdown (fee, write-offs, insurance paid and estimated, adjustments, patient paid, remaining), the RigorousAdjustments rules, the negative-remaining warning or block, the permission and date-lock checks, Save and Delete with their audit entries. The picker lists what is still owed with 24.3's three credit options. Picker, breakdown, save, edit and delete checked against the compiled 24.3 program. The broken-appointment adjustment opens it too. Adjusting several procedures at once and Transworld collections are not built yet and say so |
| Treatment Plan module: the patient's plans (active, inactive, saved), the selected plan's procedures with insurance estimates figured with claim history in priority order, subtotals and totals, the Show options, Set Priority, the plan note, Estimates as of a date, Save TP (with "Save Treatment Plan as"), New TP and the plan edit window (heading, plan type, note, procedures on and off the plan, Make Active, Delete) | rows checked against the compiled 24.3 program's for every patient; plan upkeep (active and Unassigned plans) matches 24.3's changes exactly. Printing, emailing, signing, preauthorizations, discounts, fee updates, the insurance benefit boxes, editing saved plans and the Edit Procedure window are not built yet and say so |
| Progress notes in the Chart, as 24.3 builds them: procedures (with their latest note, user and signature), commlogs (with the family's), appointments and lab cases, in 24.3's order, text and colors, the chart view's columns and the Show checkboxes, Ctrl and Shift selection, and the right-click Delete (24.3's skips for completed, ortho-linked, paid and unauthorized procedures, the appointment rules, the audit entries), Set Complete, Set EC and Set EO (24.3's checks, default notes, dates from the appointment or the date box, the adjustments question, entries and estimates) | every row and column checked against the compiled 24.3 program for every patient, and Delete and the status changes table by table. Group Note (24.3's checks, the code's or aggregated notes, Save, Delete, Cancel; double-click a group note to open it) also checked table by table. Signing and locking group notes and the rest of the right-click menu are not built yet. Tasks, emails, prescriptions, sheets, eForms, questionnaires, the date range, audit mode and selected-teeth-only are not built yet |
| Edit Procedure window (double-click a procedure in the Chart's progress notes or a treatment plan) | as 24.3: dates, tooth and surfaces, quadrant, sextant, arch or tooth range, amount and discount, the status box and Set Complete (with 24.3's checks, first visit date, default notes and place of service), provider (estimates and, when asked, payment splits and adjustments follow), diagnosis, prognosis, priority, billing types, place of service, prosthesis, notes, claim and billing notes; Save with EntriesAreValid, the permission and date-lock checks, the auto code check, the completed-procedure audit entries, discount entries, appointment descriptions, plan priority, missing teeth, recall and the estimates again; Delete with 24.3's rules and entries (refused when the procedure has adjustments, referrals, prescriptions, payments or payment plans, as 24.3 does). Checked against the compiled 24.3 program, every table. Add Adjustment opens the Edit Adjustment window for a completed procedure and fills the list again after. Change picks another code of the same treatment area (a simpler code picker than 24.3's: search and categories) with its fee and new estimates. Procedures on claims, locked, lab fees, ortho cases, signed notes, payment plans, multi-visit groups, prepayment transfers, discount plans, sales tax, automation and Add Estimate are not built yet and say so |
| Chart module, Enter Treatment: teeth picked in order, the surface buttons, TreatPlan, Complete, ExstCurProv, ExstOther, Referred and Condition, a typed procedure code, the procedure buttons by category and the quick buttons | as 24.3: the 4-digit D code rule, invalid and hidden codes, Allow Setting Procs Complete, one procedure per tooth, per quadrant or arch, or for the range (a code without the teeth, surfaces or quadrant it needs opens Edit Procedure for the new procedure, deleted again on Cancel), each with its provider (code default, today's appointment, hygiene), clinic, fee, default note (auto-note prompts kept or removed), diagnostic codes, place of service, the patient's first visit date, the active treatment plan (made if missing), the missing tooth for an extraction, estimates with claim history, recall sync, encounters and the completed-procedure entry. Buttons chart their codes and then their auto codes tooth by tooth (first and additional teeth, pontics and retainers, quadrants filled in order, six periapicals, quick-button surfaces), pausing for Edit Procedure where 24.3 does. Checked against the compiled 24.3 program, every table. A drawn tooth chart, primary teeth, multi-visit buttons, diagnosis, priority and prognosis, dates, arch codes without teeth, quadrant or arch codes that also take a tooth range, a different code suggested by auto codes, discount plans, ortho cases, sales tax and automation are not built yet and say so |
| New commlog, addition to a procedure note, with history and signature alert | works; always unsigned |
| Visit recording and SOAP draft with Wave (the WisprNotes plugin) | Wave works; the recorder has not been run with a microphone yet |
| Appointment book, one day, drawn as 24.3 draws it: appointment views (F1-F12), time bars with :10-:50 marks, provider bars with schedules and booked time, open/closed hours per operatory, provider strips, blockouts, appointment blocks with provider time, the view's text elements, confirmation circle, broken X, current-time line | works; read only. Click selects the patient, double-click opens the chart |
| Claims, insurance setup, a drawn tooth chart, perio, imaging, prescriptions, recall, reports, eServices, setup | not started |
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
| `crates/cd-core` | Rules: log on, permissions, audit trail, chart, notes, appointments, insurance estimates, treatment plans, account and aging, recalls, Wave |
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
