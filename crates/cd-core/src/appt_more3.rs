//! Appointment leftovers: FormTasksForAppt (the tasks attached to one appointment), the appointment type prompt on a
//! new appointment, and the provider lists filtered by clinic.
use crate::task_search::{TaskSearch, TaskSearchRow};
use crate::{Result, Session};
use cd_model::*;

impl Session {
    /// FormTasksForAppt.FillGrid: Tasks.GetMany(aptNum)'s tasks through Tasks.GetDataSet (completed included, no notes,
    /// no attachments), newest first.
    pub fn appt_task_rows(&mut self, apt_num: i64) -> Result<Vec<TaskSearchRow>> {
        let nums: Vec<String> = self.appt_tasks(apt_num)?.iter().map(|t| t.task_num.to_string()).collect();
        if nums.is_empty() {
            return Ok(vec![]);
        }
        let q = TaskSearch { task_nums: nums.join(","), include_completed: true, ..Default::default() };
        self.task_search(&q)
    }

    /// FormApptEdit_Load's prompt: with AppointmentTypeShowPrompt on, a new appointment that isn't a patient note asks
    /// for a type first (FormApptTypes in selection mode, None allowed): the visible types in their order.
    pub fn appt_type_prompt(&mut self, appt: &Appointment) -> Result<Option<Vec<AppointmentType>>> {
        if self.db.pref("AppointmentTypeShowPrompt")?.as_deref() != Some("1") || matches!(appt.apt_status, ApptStatus::PtNote | ApptStatus::PtNoteCompleted) {
            return Ok(None);
        }
        let mut list = self.db.select::<AppointmentType>("WHERE IsHidden = 0", ())?;
        // AppointmentTypes.SortItemOrder.
        list.sort_by_key(|t| t.item_order);
        Ok(Some(list))
    }

    /// FillCombosProv: Providers.GetProvsForClinic(the appointment's clinic); a provider already on the appointment
    /// that isn't offered still shows (ComboBoxOD shows its abbreviation).
    pub fn appt_edit_providers(&mut self, appt: &Appointment) -> Result<Vec<Provider>> {
        let clinics_on = crate::clinics::enabled(&mut self.db)?;
        let mut list = self.providers_for_clinic(appt.clinic_num, clinics_on)?;
        for n in [appt.prov_num, appt.prov_hyg] {
            if n != 0 && !list.iter().any(|p| p.prov_num == n) {
                if let Some(p) = self.db.select_one::<Provider>(n)? {
                    list.push(p);
                }
            }
        }
        Ok(list)
    }

    /// AppointmentL.ValidateApptToPinboard, at Save's point of no return when the break chose the pinboard: Some(the
    /// message it shows) when the appointment can't go there (the break still happens, without the pinboard).
    pub fn validate_appt_to_pinboard(&mut self, appt: &Appointment) -> Result<Option<String>> {
        if let Err(e) = self.require(EnumPermType::AppointmentMove) {
            return Ok(Some(e.0));
        }
        if appt.apt_status == ApptStatus::Complete {
            return Ok(Some("Not allowed to move completed appointments.".into()));
        }
        if self.db.select::<PatRestriction>("WHERE PatNum = ? AND PatRestrictType = ?", (appt.pat_num, PatRestrict::ApptSchedule.0))?.first().is_some() {
            return Ok(Some("Not allowed due to patient restriction\r\nAppointment Scheduling".into()));
        }
        Ok(None)
    }
}
