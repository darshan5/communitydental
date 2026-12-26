//! Tools > Misc Tools: Close Payment Plans (FrmPayPlansClose, PayPlans.AutoClose), Clear Duplicate Blockouts
//! (FormBlockoutDuplicatesFix, Schedules.GetDuplicateBlockoutCount / ClearDuplicates), Create A to Z Folders
//! (FrmAtoZFoldersCreate) and the Procedure Lock Tool (FormProcLockTool, Procedures.Lock).
use crate::blockouts::Blockout;
use crate::{fail, security_log, Result, Session};
use cd_model::*;
use chrono::NaiveDate;

/// The folders FrmAtoZFoldersCreate makes in the new root folder.
pub const ATOZ_FOLDERS: [&str; 30] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "EmailAttachments", "Forms", "Reports", "Sounds",
];

/// The share name the A to Z folder is shared under on Windows.
pub const ATOZ_SHARE: &str = "DentalImages";

/// The duplicate query: per group of identical blockouts in one operatory, every ScheduleOpNum but the first.
const DUP_QUERY: &str = "SELECT SUBSTRING(GROUP_CONCAT(scheduleop.ScheduleOpNum ORDER BY scheduleop.ScheduleOpNum), \
    LOCATE(',',GROUP_CONCAT(scheduleop.ScheduleOpNum ORDER BY scheduleop.ScheduleOpNum))+1) AS 'ScheduleOpNumsToRemove' \
    FROM schedule INNER JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum \
    WHERE schedule.SchedType=2 \
    GROUP BY schedule.SchedDate, schedule.StartTime, schedule.StopTime, schedule.BlockoutType, schedule.Note, scheduleop.OperatoryNum \
    HAVING COUNT(DISTINCT schedule.ScheduleNum) > 1";

/// The plans Close Payment Plans's query picks: (PayPlanNum, TotPay, InsPay).
const CLOSE_QUERY: &str = "SELECT payplan.PayPlanNum,SUM(payplancharge.Principal) AS Princ,SUM(payplancharge.Interest) AS Interest,\
    COALESCE(ps.TotPayments,0) AS TotPay,COALESCE(cp.InsPayments,0) AS InsPay,\
    MAX(payplancharge.ChargeDate) AS LastDate \
    FROM payplan \
    LEFT JOIN payplancharge ON payplancharge.PayPlanNum=payplan.PayPlanNum AND payplancharge.ChargeType=0 \
    LEFT JOIN (SELECT paysplit.PayPlanNum, SUM(paysplit.SplitAmt) AS TotPayments FROM paysplit GROUP BY paysplit.PayPlanNum )ps ON ps.PayPlanNum = payplan.PayPlanNum \
    LEFT JOIN ( SELECT claimproc.PayPlanNum, SUM(claimproc.InsPayAmt) AS InsPayments FROM claimproc GROUP BY claimproc.PayPlanNum )cp ON cp.PayPlanNum = payplan.PayPlanNum \
    WHERE payplan.IsClosed = 0 \
    GROUP BY payplan.PayPlanNum \
    HAVING Princ+Interest <= (TotPay + InsPay) AND LastDate <=CURDATE()";

impl Session {
    /// The duplicate blockouts' ScheduleOpNums (both Schedules methods start with this).
    fn duplicate_blockout_ops(&mut self) -> Result<Vec<i64>> {
        // SET SESSION group_concat_max_len = max_allowed_packet.
        let max = self.db.rows("SELECT @@max_allowed_packet", ())?.first().map(|r| r[0].as_i64()).unwrap_or(0);
        if max > 0 {
            self.db.execute(&format!("SET SESSION group_concat_max_len = {max}"), ())?;
        }
        let mut out = vec![];
        for r in self.db.rows_text(DUP_QUERY)? {
            out.extend(r[0].as_str().split(',').map(|x| x.trim().parse::<i64>().unwrap_or(0)));
        }
        Ok(out)
    }

    /// The window's count (Schedules.GetDuplicateBlockoutCount).
    pub fn duplicate_blockout_count(&mut self) -> Result<usize> {
        Ok(self.duplicate_blockout_ops()?.len())
    }

    /// Clear (after "Clear all duplicates?"): Schedules.ClearDuplicates and the log entry. Refused with
    /// "There are no duplicates to clear." when the count shown is 0.
    pub fn duplicate_blockouts_clear(&mut self, count_shown: usize) -> Result<()> {
        if count_shown == 0 {
            return fail("There are no duplicates to clear.");
        }
        let ops = self.duplicate_blockout_ops()?;
        let list = ops.iter().map(|o| o.to_string()).collect::<Vec<_>>().join(",");
        // RefreshAndFill: the schedules with all their operatories, before the delete.
        let mut doomed: Vec<Blockout> = vec![];
        if !list.is_empty() {
            let scheds = self.db.query::<Schedule>(&format!("SELECT * FROM schedule WHERE ScheduleNum IN (SELECT ScheduleNum FROM scheduleop WHERE ScheduleOpNum IN ({list}))"), ())?;
            for s in scheds {
                let o: Vec<i64> = self.db.rows("SELECT OperatoryNum FROM scheduleop WHERE ScheduleNum = ? ORDER BY ScheduleOpNum", (s.schedule_num,))?.iter().map(|r| r[0].as_i64()).collect();
                doomed.push(Blockout { sched: s, ops: o });
            }
        }
        // An empty IN () fails in 24.3 too; nothing to delete then.
        if !list.is_empty() {
            self.db.execute(&format!("DELETE FROM scheduleop WHERE ScheduleOpNum IN ({list})"), ())?;
        }
        let orphans: Vec<i64> = self
            .db
            .rows("SELECT schedule.ScheduleNum FROM schedule LEFT JOIN scheduleop ON schedule.ScheduleNum=scheduleop.ScheduleNum WHERE scheduleop.ScheduleOpNum IS NULL AND schedule.SchedType=2", ())?
            .iter()
            .map(|r| r[0].as_i64())
            .collect();
        if !orphans.is_empty() {
            let l = orphans.iter().map(|o| o.to_string()).collect::<Vec<_>>().join(",");
            self.db.execute(&format!("DELETE FROM schedule WHERE ScheduleNum IN ({l})"), ())?;
        }
        self.set_invalid_sched(&doomed)?;
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Clear duplicate blockouts.", 0)?;
        Ok(())
    }

    /// The plans the Close Payment Plans query picks (for a check of what the tool would touch).
    pub fn pay_plans_close_candidates(&mut self) -> Result<Vec<i64>> {
        Ok(self.db.rows_text(CLOSE_QUERY)?.iter().map(|r| r[0].as_i64()).collect())
    }

    /// Save: PayPlans.AutoClose, returning the window's message. `only` limits the plans touched (None in the
    /// program; tests pass their own plans).
    pub fn pay_plans_auto_close(&mut self, include_old: bool, include_ins: bool, only: Option<&[i64]>) -> Result<String> {
        let table = self.db.rows_text(CLOSE_QUERY)?;
        let nums: Vec<i64> = table.iter().map(|r| r[0].as_i64()).collect();
        let plans: Vec<PayPlan> = if nums.is_empty() {
            vec![]
        } else {
            let l = nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
            self.db.select::<PayPlan>(&format!("WHERE PayPlanNum IN ({l})"), ())?
        };
        // GetDynamicPayPlanNumsWithTP for the dynamic ones.
        let dyn_nums: Vec<i64> = plans.iter().filter(|p| p.is_dynamic).map(|p| p.pay_plan_num).collect();
        let mut with_tp: Vec<i64> = vec![];
        {
            let mut sql = "SELECT DISTINCT payplannum FROM payplanlink JOIN procedurelog ON payplanlink.fkey=procedurelog.procnum WHERE procedurelog.procstatus=1 ".to_string();
            if !dyn_nums.is_empty() {
                sql += &format!("AND payplanlink.payplannum IN ({}) ", dyn_nums.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(","));
            }
            sql += "AND payplanlink.linktype=1";
            with_tp.extend(self.db.rows(&sql, ())?.iter().map(|r| r[0].as_i64()));
        }
        let user = self.user.clone();
        let mut count = 0;
        for row in &table {
            let num = row[0].as_i64();
            if only.is_some_and(|o| !o.contains(&num)) {
                continue;
            }
            let Some(mut plan) = plans.iter().find(|p| p.pay_plan_num == num).cloned() else { continue };
            let tot_pay: f64 = row[3].as_str().parse().unwrap_or(0.0);
            let ins_pay: f64 = row[4].as_str().parse().unwrap_or(0.0);
            if plan.is_dynamic {
                if plan.dynamic_pay_plan_tp_option == DynamicPayPlanTPOptions::AwaitComplete && with_tp.contains(&num) {
                    continue;
                }
                let charges_db = self.db.select::<PayPlanCharge>("WHERE PayPlanNum = ?", (num,))?;
                let links = self.db.select::<PayPlanLink>("WHERE PayPlanNum = ?", (num,))?;
                let splits = self.db.select::<PaySplit>("WHERE PayPlanNum = ?", (num,))?;
                let terms = self.dyn_terms_of(&plan, &links)?;
                let expected = self.dyn_schedule(&plan, false, &terms, &charges_db, &links, &splits)?;
                let mut to_pay = 0.0;
                for c in &expected {
                    if c.charge_type == PayPlanChargeType::Credit {
                        to_pay -= c.principal + c.interest;
                    } else {
                        to_pay += c.principal + c.interest;
                    }
                }
                if tot_pay + ins_pay < to_pay {
                    continue;
                }
                self.dyn_close_out_tool(num)?;
                security_log::write(&mut self.db, &user, EnumPermType::PayPlanEdit, plan.pat_num, "Payment Plan closed using Close Payment Plan tool.", 0)?;
                count += 1;
            } else {
                if plan.ins_sub_num > 0 && !include_ins {
                    continue;
                }
                if plan.ins_sub_num == 0 && !include_old {
                    continue;
                }
                let old = plan.clone();
                plan.is_closed = true;
                if plan.ins_sub_num > 0 {
                    plan.completed_amt = ins_pay;
                    // PayPlanCharges.UpdateInsPlanPayPlanCharges.
                    self.db.execute("UPDATE payplancharge SET Principal = ? WHERE PayPlanNum = ? AND ChargeType = 1", (plan.completed_amt, num))?;
                }
                self.db.update(&plan, &old)?;
                let text = if plan.ins_sub_num > 0 { "Insurance Payment Plan closed using Close Payment Plan tool." } else { "Patient Payment Plan closed using Close Payment Plan tool." };
                security_log::write(&mut self.db, &user, EnumPermType::PayPlanEdit, plan.pat_num, text, 0)?;
                count += 1;
            }
        }
        Ok(if count > 0 { format!("Success.  {count} plan(s) closed.") } else { "There were no plans to close.".into() })
    }

    /// Create A to Z Folders' Save: the location must exist and the folder must not; the folders are made (shared on
    /// Windows when `share`), the image path and "use A to Z folders" are saved, and the log entry made. Failures in
    /// the middle are only logged, as in 24.3.
    pub fn atoz_folders_create(&mut self, location: &str, name: &str, share: bool) -> Result<()> {
        let loc = std::path::Path::new(location);
        if !loc.is_dir() {
            return fail("Location does not exist.");
        }
        let root = loc.join(name);
        if root.is_dir() {
            return fail("Folder already exists.");
        }
        let made = (|| -> std::io::Result<()> {
            if share && cfg!(windows) {
                let _ = std::process::Command::new("NET").args(["SHARE", &format!("{ATOZ_SHARE}={}", root.display())]).spawn();
            }
            for f in ATOZ_FOLDERS {
                let p = root.join(f);
                if !p.is_dir() {
                    std::fs::create_dir_all(&p)?;
                }
            }
            Ok(())
        })();
        if made.is_ok() {
            let path = root.to_string_lossy().to_string();
            self.db.execute("UPDATE preference SET ValueString = ? WHERE PrefName = 'DocPath'", (path,))?;
            self.db.execute("UPDATE preference SET ValueString = '1' WHERE PrefName = 'AtoZfolderUsed'", ())?;
        }
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, EnumPermType::Setup, 0, "Created AtoZ Folder", 0)?;
        Ok(())
    }

    /// The Procedure Lock Tool's OK: Setup permission, valid dates in order, SecurityAdmin for more than 7 days; then
    /// completed procedures and group notes in the range are locked and the log entry made.
    pub fn proc_lock_tool(&mut self, date1: &str, date2: &str) -> Result<()> {
        self.require(EnumPermType::Setup)?;
        let today = self.today();
        let (Ok(t1), Ok(t2)) = (crate::pat_field_edit::valid_date(date1, today), crate::pat_field_edit::valid_date(date2, today)) else {
            return fail("Please fix data entry errors first.");
        };
        let d = |t: &str| crate::format::parse_short_date(t).unwrap_or(NaiveDate::MIN);
        let (d1, d2) = (d(&t1), d(&t2));
        if d1 > d2 {
            return fail("Date 1 cannot be greater than Date 2.");
        }
        let long = d1 + chrono::Duration::days(7) < d2;
        if long && !self.has_permission(EnumPermType::SecurityAdmin)? {
            return fail("Admin permission is required for date spans greater than 7 days.");
        }
        let group = self.db.rows("SELECT CodeNum FROM procedurecode WHERE ProcCode = '~GRP~'", ())?.first().map(|r| r[0].as_i64()).unwrap_or(0);
        self.db.execute(
            &format!("UPDATE procedurelog SET IsLocked=1 WHERE (ProcStatus=2 OR CodeNum={group}) AND ProcDate >= ? AND ProcDate <= ?"),
            (d1.format("%Y-%m-%d").to_string(), d2.format("%Y-%m-%d").to_string()),
        )?;
        let text = format!("Proc Lock Tool {} - {}", crate::format::short_date_raw(d1), crate::format::short_date_raw(d2));
        let perm = if long { EnumPermType::SecurityAdmin } else { EnumPermType::Setup };
        let user = self.user.clone();
        security_log::write(&mut self.db, &user, perm, 0, &text, 0)?;
        Ok(())
    }
}
