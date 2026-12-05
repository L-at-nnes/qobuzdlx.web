use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::reporter::ItemReporter;
use super::{Inner, locked};
use crate::download::item::{ItemStatus, QueueItem, now};
use crate::download::job::{Job, JobError, JobSetup};
use crate::download::log::LogEvent;
use crate::download::progress::{
    BreakCondition, Gate, Halt, Progress, ScheduledBreak, Wait, WaitReason,
};
use crate::download::report::{Outcome, Reporter};
use crate::extensions::{self, HaltReason, ItemFinished};
use crate::qobuz::Subscription;
use crate::settings::LogDetail;

/// How often a wait on a limit is looked at again, whatever its length.
const GATE_RECHECK: Duration = Duration::from_secs(30);

/// What the worker does between an item and the next, as the end of the item decides it.
#[derive(Debug, Clone)]
enum Pace {
    /// The item did not end (paused, signed out, the application stops): nothing to space.
    None,
    /// The item ended. Whether it wrote a file tells how much Qobuz was asked: an item that found
    /// everything in place cost one request.
    Spaced { wrote: bool },
    /// Qobuz could not be reached, for the reason given.
    Unreachable { reason: String },
}

/// Goes through the queue, one item at a time, whenever there is something to do and a session to
/// do it with.
pub(super) async fn run(inner: Arc<Inner>) {
    loop {
        tokio::select! {
            () = inner.shutdown.cancelled() => return,
            // The permit is kept if nobody waits: a wake-up is never lost
            () = inner.wake.notified() => {}
        }
        inner.clear_halt(Halt::SignedOut);

        // Drained until nothing is left: a wake-up says there is work, not how much
        let mut processed = false;
        while !inner.shutdown.is_cancelled()
            && inner.client.is_signed_in()
            && !inner.paused.load(Ordering::SeqCst)
            && inner.halted().is_none()
        {
            // Nothing is started while a limit holds the queue back
            inner.pass_gate().await;
            if inner.must_stop() {
                break;
            }
            let Some(item) = inner.take_next() else {
                break;
            };
            processed = true;
            let pace = inner.process(item).await;
            // Nothing more can be written: every item that follows would fail the same way
            if inner.halted().is_some() {
                break;
            }
            inner.rest(pace).await;
        }

        if processed && !inner.shutdown.is_cancelled() {
            match inner.stop_reason() {
                Some(halt) => inner.announce_halt(halt),
                None => inner.go_idle(),
            }
        }
    }
}

impl Inner {
    /// Takes the first waiting item and marks it as running.
    fn take_next(&self) -> Option<QueueItem> {
        let item = locked(&self.state).queue.start_next()?;
        self.queue_changed();
        Some(item)
    }

    async fn process(self: &Arc<Self>, item: QueueItem) -> Pace {
        let cancel = self.shutdown.child_token();
        *locked(&self.current) = Some(cancel.clone());
        self.skip.store(false, Ordering::SeqCst);
        self.interrupt.store(false, Ordering::SeqCst);

        // The settings are those of the moment the item starts: changing them halfway through would
        // give one folder two naming schemes
        let settings = self.settings.get();
        // Applies to the transfers of this item, and to those of the items after it until it changes
        self.env
            .fetcher
            .set_speed_limit(settings.rate_limit.max_speed());
        let detail = settings.advanced.log_detail;
        let user_id = self
            .client
            .session()
            .map_or(0, |session| session.account.id);

        {
            let mut state = locked(&self.state);
            state.progress = Progress {
                running: true,
                item_id: Some(item.id.clone()),
                ..Progress::default()
            };
            self.progress_changed(&mut state, true);
        }

        let reporter = Arc::new(ItemReporter {
            inner: Arc::clone(self),
            item_id: item.id.clone(),
            detail,
            folders: Mutex::default(),
            counted: Mutex::new((item.skipped, item.failures.len())),
        });
        let mut job = Job::new(
            JobSetup {
                env: self.env.clone(),
                settings,
                reporter: Arc::clone(&reporter) as Arc<dyn Reporter>,
                cancel,
                skip: Arc::clone(&self.skip),
                covers: self.covers.clone(),
                user_id,
            },
            &item,
        );
        let result = job.run(&item).await;
        let outcome = job.into_outcome();

        *locked(&self.current) = None;
        let folders = std::mem::take(&mut *locked(&reporter.folders));
        self.finish(&item.id, &outcome, result, detail, &folders)
    }

    /// Records how an item ended, and tells how the worker should space what comes next.
    fn finish(
        &self,
        id: &str,
        outcome: &Outcome,
        result: Result<(), JobError>,
        detail: LogDetail,
        folders: &BTreeSet<PathBuf>,
    ) -> Pace {
        if let Some(item) = locked(&self.state).queue.get_mut(id) {
            outcome.write_to(item);
        }

        let interrupted = self.interrupt.swap(false, Ordering::SeqCst);
        let mut unreachable = None;
        // `None`: the item did not end, it waits again
        let ended = match result {
            Ok(()) => Some((ItemStatus::Completed, None)),
            // The application is stopping: the item stays as it is, and waits again at the next start
            Err(JobError::Cancelled) if self.shutdown.is_cancelled() => {
                self.queue_changed();
                return Pace::None;
            }
            // Qobuz said enough: the item keeps its place and is tried again after a pause
            Err(JobError::RateLimited(advised)) => {
                self.remember_rate_limit(advised);
                None
            }
            // The network is down or a gateway fails: the item keeps its place, and so do
            // those after it, which would all end the same way
            Err(JobError::Unreachable(reason)) => {
                self.outages.fetch_add(1, Ordering::SeqCst);
                unreachable = Some(reason);
                None
            }
            // Paused, or signed out: the item is not given up, nothing about it failed
            Err(JobError::Cancelled) if interrupted || !self.client.is_signed_in() => None,
            Err(JobError::Cancelled) => {
                self.log_at(LogEvent::Aborted, detail);
                Some((ItemStatus::Cancelled, None))
            }
            // Waiting does not change that: the queue stops, and says so to those who are not looking
            Err(error @ (JobError::Blocked(_) | JobError::AppSignatureRejected(_))) => {
                self.halt(if matches!(error, JobError::Blocked(_)) {
                    Halt::Blocked
                } else {
                    Halt::AppSignatureRejected
                });
                self.log_at(
                    LogEvent::Error {
                        message: error.to_string(),
                    },
                    detail,
                );
                None
            }
            // Several tracks in a row were refused: the account cannot download.
            Err(JobError::SubscriptionLapsed) => {
                self.halt(Halt::SubscriptionLapsed);
                None
            }
            Err(JobError::SessionExpired) => {
                // Before the next item is picked: it would meet the same refusal. When the user
                // signed out there is nothing to announce
                if self.client.is_signed_in() {
                    self.session_expired();
                }
                None
            }
            Err(error) => {
                if matches!(error, JobError::StorageFull(_)) {
                    self.halt(Halt::StorageFull);
                }
                let message = error.to_string();
                self.log_at(
                    LogEvent::Error {
                        message: message.clone(),
                    },
                    detail,
                );
                Some((ItemStatus::Failed, Some(message)))
            }
        };

        let finished = {
            let mut state = locked(&self.state);
            let finished = if let Some((status, error)) = ended {
                state.queue.finish(id, status, error);
                state.queue.get(id).cloned()
            } else {
                state.queue.suspend(id);
                None
            };
            state.progress.item_id = None;
            state.progress.album = None;
            state.progress.tracks.clear();
            state.progress.percent = 0;
            self.progress_changed(&mut state, true);
            finished
        };
        self.queue_changed();
        if finished
            .as_ref()
            .is_some_and(|item| item.status == ItemStatus::Completed)
        {
            self.strikes.store(0, Ordering::SeqCst);
            self.outages.store(0, Ordering::SeqCst);
        }
        let pace = if let Some(reason) = unreachable {
            Pace::Unreachable { reason }
        } else if finished.is_some() {
            Pace::Spaced {
                wrote: outcome.downloaded > 0,
            }
        } else {
            Pace::None
        };
        if let Some(item) = finished {
            self.tell_finished(item, folders);
        }
        pace
    }

    fn remember_rate_limit(&self, advised: Option<Duration>) {
        let strikes = self.strikes.fetch_add(1, Ordering::SeqCst) + 1;
        let cooldown = self.settings.rate_limit().cooldown(strikes);
        let at = tokio::time::Instant::now();
        *locked(&self.rate_limit_until) = at.checked_add(cooldown.max(advised.unwrap_or_default()));
    }

    /// Tells the extensions that an item ended.
    fn tell_finished(&self, item: QueueItem, folders: &BTreeSet<PathBuf>) {
        self.extensions
            .emit(extensions::Event::ItemFinished(ItemFinished {
                item_id: item.id,
                url: item.url,
                kind: item.kind,
                label: item.label,
                status: item.status,
                error: item.error,
                downloaded: item.downloaded,
                skipped: item.skipped,
                failed: u32::try_from(item.failures.len()).unwrap_or(u32::MAX),
                folders: folders
                    .iter()
                    .map(|folder| folder.to_string_lossy().into_owned())
                    .collect(),
            }));
    }

    /// Whether the worker has to leave the queue alone: it stops, or it is told to.
    fn must_stop(&self) -> bool {
        self.shutdown.is_cancelled()
            || self.halted().is_some()
            || self.paused.load(Ordering::SeqCst)
            || !self.client.is_signed_in()
    }

    /// Waits between queue items and after an outage, unless interrupted by the operator.
    async fn rest(&self, pace: Pace) {
        let limits = self.settings.rate_limit();
        match pace {
            Pace::None => {}
            Pace::Unreachable { reason } => {
                let duration = limits.outage_wait(self.outages.load(Ordering::SeqCst));
                self.hold_back(WaitReason::Unreachable, None, duration, |seconds| {
                    LogEvent::QobuzUnreachable {
                        error: reason,
                        seconds,
                    }
                })
                .await;
            }
            Pace::Spaced { wrote } => {
                if !locked(&self.state).queue.has_pending() {
                    return;
                }
                if let Some(pause) = self.break_due() {
                    if self.client.subscription().await == Subscription::Lapsed {
                        self.log(LogEvent::SubscriptionLapsed);
                        self.halt(Halt::SubscriptionLapsed);
                        return;
                    }
                    self.hold_back(
                        WaitReason::Break,
                        Some(pause.condition),
                        pause.duration,
                        |seconds| LogEvent::BreakStarted {
                            seconds,
                            condition: pause.condition,
                        },
                    )
                    .await;
                } else {
                    let duration = if wrote {
                        limits.between_albums.pick()
                    } else {
                        limits.between_albums.shortest()
                    };
                    self.hold_back(WaitReason::BetweenAlbums, None, duration, |seconds| {
                        LogEvent::BetweenAlbums { seconds }
                    })
                    .await;
                }
            }
        }
    }

    async fn hold_back(
        &self,
        reason: WaitReason,
        condition: Option<BreakCondition>,
        duration: Duration,
        event: impl FnOnce(u64) -> LogEvent,
    ) {
        if duration.is_zero() {
            return;
        }
        let stirred = self.stir.notified();
        tokio::pin!(stirred);
        stirred.as_mut().enable();
        if self.must_stop() {
            return;
        }

        let seconds = u64::try_from(duration.as_millis().div_ceil(1000)).unwrap_or(u64::MAX);
        self.log(event(seconds));
        self.set_wait(Some(Wait {
            reason,
            condition,
            until: now() + seconds,
        }));
        tokio::select! {
            () = self.shutdown.cancelled() => {}
            () = &mut stirred => {}
            () = tokio::time::sleep(duration) => {}
        }
        self.set_wait(None);
    }

    /// Why no file should be started now, if there is a reason: a limit that was reached.
    pub(super) fn gate(&self) -> Option<Gate> {
        let limits = self.settings.rate_limit();
        let now = now();
        if let Some(until) = *locked(&self.rate_limit_until) {
            let wait = until.saturating_duration_since(tokio::time::Instant::now());
            if !wait.is_zero() {
                return Some(Gate {
                    reason: WaitReason::RateLimited,
                    wait,
                });
            }
        }
        // The quiet hours first: they end at a known time, whatever was written today
        if let Some(wait) = limits.quiet_hours.remaining(now) {
            return Some(Gate {
                reason: WaitReason::QuietHours,
                wait,
            });
        }
        let volume = {
            let budget = locked(&self.budget);
            budget
                .wait(now, limits.daily_limit())
                .map(|wait| Gate {
                    reason: WaitReason::DailyLimit,
                    wait,
                })
                .or_else(|| {
                    let wait = limits
                        .ultra_patient
                        .then(|| budget.ultra_wait(now))
                        .flatten()?;
                    Some(Gate {
                        reason: WaitReason::UltraPatient,
                        wait,
                    })
                })
        };
        volume.or_else(|| {
            locked(&self.pace)
                .wait(tokio::time::Instant::now(), limits.tracks_per_hour)
                .map(|wait| Gate {
                    reason: WaitReason::HourlyLimit,
                    wait,
                })
        })
    }

    /// Tells that the queue holds back for this reason, or that it no longer does. The log says it
    /// once, when the reason starts, not each time the wait is looked at again.
    pub(super) fn show_gate(&self, gate: Option<Gate>) {
        let Some(gate) = gate else {
            self.set_wait(None);
            return;
        };
        let seconds = u64::try_from(gate.wait.as_millis().div_ceil(1000)).unwrap_or(u64::MAX);
        let started = locked(&self.state)
            .progress
            .wait
            .is_none_or(|wait| wait.reason != gate.reason);
        if started {
            self.log(match gate.reason {
                WaitReason::DailyLimit => LogEvent::DailyLimitReached { seconds },
                WaitReason::HourlyLimit => LogEvent::HourlyLimitReached { seconds },
                WaitReason::UltraPatient => LogEvent::UltraPatientWait { seconds },
                WaitReason::QuietHours => LogEvent::QuietHoursStarted { seconds },
                WaitReason::BetweenAlbums | WaitReason::Break | WaitReason::Unreachable => return,
                WaitReason::RateLimited => LogEvent::RateLimited { seconds },
            });
        }
        self.set_wait(Some(Wait {
            reason: gate.reason,
            condition: None,
            until: now() + seconds,
        }));
    }

    /// Waits for as long as a limit holds the queue back, looking again from time to time: the
    /// limit may be changed meanwhile. Returns early when the queue is paused, signed out or
    /// stopped, or has nothing waiting.
    pub(super) async fn pass_gate(&self) {
        let mut held = false;
        loop {
            // Listening starts before the checks, so that a pause between the two is not missed
            let stirred = self.stir.notified();
            tokio::pin!(stirred);
            stirred.as_mut().enable();
            if self.must_stop() || !locked(&self.state).queue.has_pending() {
                break;
            }
            let Some(gate) = self.gate() else {
                break;
            };
            held = true;
            self.show_gate(Some(gate));
            tokio::select! {
                () = self.shutdown.cancelled() => break,
                () = &mut stirred => {}
                () = tokio::time::sleep(gate.wait.min(GATE_RECHECK)) => {}
            }
        }
        if held {
            self.show_gate(None);
        }
    }

    /// Tells that the item in progress rests for a long break, or that it no longer does.
    pub(super) fn show_break(&self, break_for: Option<ScheduledBreak>) {
        let Some(pause) = break_for else {
            self.set_wait(None);
            return;
        };
        let seconds = u64::try_from(pause.duration.as_millis().div_ceil(1000)).unwrap_or(u64::MAX);
        self.log(LogEvent::BreakStarted {
            seconds,
            condition: pause.condition,
        });
        self.set_wait(Some(Wait {
            reason: WaitReason::Break,
            condition: Some(pause.condition),
            until: now() + seconds,
        }));
    }

    fn set_wait(&self, wait: Option<Wait>) {
        self.count_hold(wait.as_ref());
        let mut state = locked(&self.state);
        state.progress.wait = wait;
        self.progress_changed(&mut state, true);
    }

    /// Why the worker has to stop going through the queue, if it has to.
    pub(super) fn stop_reason(&self) -> Option<Halt> {
        if let Some(halt) = self.halted() {
            Some(halt)
        } else if self.paused.load(Ordering::SeqCst) {
            Some(Halt::Paused)
        } else if !self.client.is_signed_in() && locked(&self.state).queue.has_pending() {
            Some(Halt::SignedOut)
        } else {
            None
        }
    }

    /// The queue stops: what is waiting stays so, and the interface says why.
    pub(super) fn announce_halt(&self, halt: Halt) {
        match halt {
            Halt::StorageFull => self.tell_halted(HaltReason::StorageFull),
            Halt::SubscriptionLapsed => self.tell_halted(HaltReason::SubscriptionLapsed),
            Halt::Blocked => self.tell_halted(HaltReason::Blocked),
            Halt::AppSignatureRejected | Halt::SignedOut | Halt::Paused => {}
        }
        {
            let mut state = locked(&self.state);
            state.progress = Progress {
                halt: Some(halt),
                ..Progress::default()
            };
            self.progress_changed(&mut state, true);
        }
        self.queue_changed();
    }

    /// Forgets that the queue stopped for this reason.
    fn clear_halt(&self, halt: Halt) {
        let mut state = locked(&self.state);
        if state.progress.halt == Some(halt) {
            state.progress.halt = None;
            self.progress_changed(&mut state, true);
        }
    }

    /// Nothing is running any more: the card of the last download should not stay on screen.
    fn go_idle(&self) {
        let drained = !locked(&self.state).queue.has_pending();
        {
            let mut state = locked(&self.state);
            state.progress = Progress::default();
            self.progress_changed(&mut state, true);
        }
        if drained {
            self.log(LogEvent::QueueDrained);
            self.extensions.emit(extensions::Event::QueueDrained);
        }
        self.queue_changed();
    }
}
