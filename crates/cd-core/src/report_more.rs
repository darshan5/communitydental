//! More standard reports: the Production and Income monthly, annual and provider reports (RpProdInc), and the reports
//! in the submodules. Each runs 24.3's queries as text (rows that tie come back in 24.3's order) and lays the result
//! out with the same [`crate::report_daily::Layout`] the daily reports use.
pub mod prod_inc;
pub mod outstanding;
pub mod custom_aging;
pub mod treatment_finder;
pub mod payroll;
pub mod net_prod;
pub mod prod_goal;
pub mod referred;
pub mod era_auto;
