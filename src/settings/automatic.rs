use super::update;
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use std::{thread, time::Duration};

const IDLE: Duration = Duration::from_secs(5 * 60);
const RETRY: Duration = Duration::from_secs(30 * 60);
type Check = Result<Option<update::Update>, &'static str>;

#[derive(Default)]
pub struct Schedule {
    last_busy: Duration,
    completed: Option<NaiveDate>,
    retry_at: Duration,
    worker: Option<thread::JoinHandle<Check>>,
}

impl Schedule {
    fn due(&self, now: NaiveDateTime, elapsed: Duration, enabled: bool) -> bool {
        enabled
            && (3..5).contains(&now.hour())
            && self.completed != Some(now.date())
            && elapsed >= self.retry_at
            && elapsed.saturating_sub(self.last_busy) >= IDLE
    }

    pub fn poll(&mut self, now: NaiveDateTime, elapsed: Duration, enabled: bool, busy: bool) {
        if busy {
            self.last_busy = elapsed;
        }
        let due = self.due(now, elapsed, enabled);
        if let Some(worker) = &self.worker {
            if !worker.is_finished() {
                return;
            }
            let result = self
                .worker
                .take()
                .unwrap()
                .join()
                .unwrap_or(Err("Update worker stopped"));
            // A download may finish after someone starts using the Pi or changes settings.
            // Dropping a staged update removes its temporary files.
            if !due {
                return;
            }
            self.finish(result, now.date(), elapsed);
        } else if due {
            self.worker = Some(thread::spawn(|| {
                update::check()?.map(update::download).transpose()
            }));
        }
    }

    fn finish(&mut self, result: Check, date: NaiveDate, elapsed: Duration) {
        match result.and_then(|update| update.map_or(Ok(()), |u| u.restart())) {
            Ok(()) => self.completed = Some(date),
            Err(error) => {
                eprintln!("Automatic update failed: {error}");
                self.retry_at = elapsed + RETRY;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_runs_overnight_after_five_idle_minutes() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
        let at = |h, m| day.and_hms_opt(h, m, 0).unwrap();
        let mut s = Schedule::default();
        assert!(!s.due(at(2, 59), IDLE, true));
        assert!(s.due(at(3, 0), IDLE, true));
        assert!(!s.due(at(3, 0), IDLE, false));
        assert!(!s.due(at(5, 0), IDLE, true));
        s.poll(at(3, 0), IDLE, true, true);
        assert!(s.worker.is_none());
        assert!(!s.due(at(3, 4), IDLE * 2 - Duration::from_secs(1), true));
        assert!(s.due(at(3, 5), IDLE * 2, true));
    }

    #[test]
    fn completed_checks_wait_until_tomorrow_and_errors_back_off() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 27)
            .unwrap()
            .and_hms_opt(3, 0, 0)
            .unwrap();
        let mut s = Schedule::default();
        s.finish(Err("offline"), now.date(), IDLE);
        assert!(!s.due(now, IDLE + RETRY - Duration::from_secs(1), true));
        assert!(s.due(now, IDLE + RETRY, true));
        s.finish(Ok(None), now.date(), IDLE + RETRY);
        assert!(!s.due(now, RETRY * 3, true));
        assert!(s.due(now + chrono::Days::new(1), RETRY * 3, true));
    }
}
