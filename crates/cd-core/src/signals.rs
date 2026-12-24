//! Changes made on other workstations: the signal rows (signalod) written since the last one seen. 24.3 polls by
//! time; reading by primary key is cheaper and misses nothing written between polls.
use crate::{Result, Session};
use cd_model::Signalod;

impl Session {
    /// The newest signal number now (where reading starts at log on).
    pub fn signal_last(&mut self) -> Result<i64> {
        Ok(self.db.rows("SELECT IFNULL(MAX(SignalNum),0) FROM signalod", ())?[0][0].as_i64())
    }

    /// The signals written after `last`, oldest first (at most 500 at a time).
    pub fn signals_since(&mut self, last: i64) -> Result<Vec<Signalod>> {
        Ok(self.db.select::<Signalod>("WHERE SignalNum > ? ORDER BY SignalNum LIMIT 500", (last,))?)
    }
}
