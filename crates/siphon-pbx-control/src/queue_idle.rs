//! What a queue says when the caller at the front of its line is offered to nobody.
//!
//! A caller on hold music while agents sit beside silent phones is the queue failure nobody can explain
//! afterwards unless the queue said why at the time. The engine knows why it chose nobody
//! ([`QueueEngine::front_unoffered`](siphon_pbx_flow::queue::QueueEngine::front_unoffered)); the queue's
//! task knows whom the cluster kept it from ringing ([`Skip`]). [`Idle`] puts the two together into one
//! line per waiting caller, **said again only when the answer changes**: the task looks at its agents every
//! two seconds, and a line each time would bury what it is there to show.
//!
//! Everything here is a value a test can read; the task only prints it ([`say`]).

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use jiff::Timestamp;
use siphon_pbx_core::TenantId;
use siphon_pbx_flow::ids::QueueId;
use siphon_pbx_flow::queue::{CallKey, QueueAgent, Unoffered};

/// Why the cluster kept the queue from ringing an agent its engine chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Skip {
    /// On a live call, by its id and the node carrying it.
    OnCall { call: String, node: String },
    /// Claimed or in wrap-up somewhere until this instant.
    Held { until: Timestamp },
    /// Another node took the offer claim first.
    Claimed,
}

/// Something to say about a caller nobody is being rung for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Notice {
    /// Who is not offered the caller and why: the first time, and whenever it changes.
    Nobody { members: String },
    /// The caller has waited longer than an agent is rung for, members who could take a call are being
    /// passed over, and none of them is on a call of this queue. Said once for a caller.
    Stuck { members: String },
}

/// What has been said of each waiting caller, and whom the cluster passed over for them.
#[derive(Debug, Default)]
pub(crate) struct Idle {
    skipped: BTreeMap<CallKey, BTreeMap<String, Skip>>,
    said: BTreeMap<CallKey, String>,
    warned: BTreeSet<CallKey>,
}

impl Idle {
    /// `agent` was chosen for `call` and not rung. Whether that is news: the queue tries again every few
    /// seconds, and an agent on one long call is passed over for the same reason each time.
    pub(crate) fn skip(&mut self, call: CallKey, agent: &str, skip: Skip) -> bool {
        let before = self
            .skipped
            .entry(call)
            .or_default()
            .insert(agent.to_owned(), skip.clone());
        // A hold's end moves as it is renewed, which does not make it another reason.
        !matches!(
            (&before, &skip),
            (Some(Skip::Held { .. }), Skip::Held { .. }) | (Some(Skip::Claimed), Skip::Claimed)
        ) && before.as_ref() != Some(&skip)
    }

    /// `call` is being rung for: what kept its agents from it is over, and the next silence is news.
    pub(crate) fn offered(&mut self, call: CallKey) {
        let _ = self.skipped.remove(&call);
        let _ = self.said.remove(&call);
    }

    /// Keep only the callers still in the line.
    pub(crate) fn forget(&mut self, waiting: &[CallKey]) {
        self.skipped.retain(|call, _| waiting.contains(call));
        self.said.retain(|call, _| waiting.contains(call));
        self.warned.retain(|call| waiting.contains(call));
    }

    /// What to say now of `call`, at the front with no offer out. `reasons` is the engine's word on every
    /// member it would not choose; a member resting after an offer the cluster refused is named by what
    /// the cluster said instead, because "resting" is only what followed.
    pub(crate) fn notices(
        &mut self,
        call: CallKey,
        reasons: &[(QueueAgent, Unoffered)],
        now: Timestamp,
        waited: Duration,
        ring_secs: u64,
    ) -> Vec<Notice> {
        let skipped = self.skipped.get(&call);
        // What is compared leaves the seconds out, so a rest that counts down is one answer, not many.
        let mut same = Vec::new();
        let mut shown = Vec::new();
        let mut passed_over = false;
        let mut working = false;
        for (agent, reason) in reasons {
            let name = agent.as_str();
            let skip = skipped
                .and_then(|skipped| skipped.get(name))
                .filter(|_| matches!(reason, Unoffered::Retry { .. }));
            let (key, text) = match skip {
                Some(Skip::OnCall { call, node }) => {
                    let text = format!("{name}=on_call({call}@{node})");
                    (text.clone(), text)
                }
                Some(Skip::Held { until }) => (
                    format!("{name}=held"),
                    format!("{name}=held({}s)", left(*until, now)),
                ),
                Some(Skip::Claimed) => (format!("{name}=claimed"), format!("{name}=claimed")),
                None => {
                    let key = format!("{name}={}", reason.as_str());
                    let text = reason.until().map_or_else(
                        || key.clone(),
                        |until| format!("{key}({}s)", left(until, now)),
                    );
                    (key, text)
                }
            };
            passed_over |=
                skip.is_some() || matches!(reason, Unoffered::Busy | Unoffered::Retry { .. });
            working |= matches!(
                reason,
                Unoffered::OnQueueCall | Unoffered::Offered | Unoffered::WrapUp { .. }
            );
            same.push(key);
            shown.push(text);
        }
        let members = if shown.is_empty() {
            "none".to_owned()
        } else {
            shown.join(" ")
        };
        let same = same.join(" ");
        let mut notices = Vec::new();
        if self.said.get(&call) != Some(&same) {
            let _ = self.said.insert(call, same);
            notices.push(Notice::Nobody {
                members: members.clone(),
            });
        }
        if waited > Duration::from_secs(ring_secs)
            && passed_over
            && !working
            && self.warned.insert(call)
        {
            notices.push(Notice::Stuck { members });
        }
        notices
    }
}

/// Whole seconds from `now` until `until`, never negative.
fn left(until: Timestamp, now: Timestamp) -> i64 {
    until.duration_since(now).as_secs().max(0)
}

/// Print `notice` for `call`, which has waited `waited`.
pub(crate) fn say(
    notice: &Notice,
    tenant: &TenantId,
    queue: &QueueId,
    call: CallKey,
    waited: Duration,
) {
    match notice {
        Notice::Nobody { members } => tracing::info!(
            organisation = %tenant,
            queue = queue.as_str(),
            call = call.0,
            waited_secs = waited.as_secs(),
            members = members.as_str(),
            "a waiting caller is offered to nobody"
        ),
        Notice::Stuck { members } => tracing::warn!(
            organisation = %tenant,
            queue = queue.as_str(),
            call = call.0,
            waited_secs = waited.as_secs(),
            members = members.as_str(),
            "a caller has waited longer than an agent is rung for, while members who could take a call \
             are passed over and none is on a call of this queue"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use siphon_pbx_flow::ids::ExtensionId;

    const CALL: CallKey = CallKey(1);

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_800_000_000 + seconds).expect("in range")
    }

    fn agent(number: &str) -> QueueAgent {
        QueueAgent::from(ExtensionId::from(number))
    }

    fn nobody(members: &str) -> Notice {
        Notice::Nobody {
            members: members.to_owned(),
        }
    }

    const SOON: Duration = Duration::from_secs(1);

    #[test]
    fn the_reasons_are_said_once_and_again_only_when_they_change() {
        let mut idle = Idle::default();
        let away = [(agent("201"), Unoffered::Unavailable)];
        assert_eq!(
            idle.notices(CALL, &away, at(0), SOON, 20),
            vec![nobody("201=unavailable")]
        );
        // The same answer two seconds on is not said again.
        assert_eq!(idle.notices(CALL, &away, at(2), SOON, 20), vec![]);
        let on_break = [(agent("201"), Unoffered::OnBreak)];
        assert_eq!(
            idle.notices(CALL, &on_break, at(4), SOON, 20),
            vec![nobody("201=on_break")]
        );
    }

    #[test]
    fn a_rest_that_counts_down_is_one_answer_and_says_how_long_is_left() {
        let mut idle = Idle::default();
        let resting = [(agent("201"), Unoffered::Retry { until: at(5) })];
        assert_eq!(
            idle.notices(CALL, &resting, at(0), SOON, 20),
            vec![nobody("201=retry(5s)")]
        );
        assert_eq!(idle.notices(CALL, &resting, at(3), SOON, 20), vec![]);
    }

    #[test]
    fn an_agent_the_cluster_passed_over_is_named_by_the_call_that_keeps_them_busy() {
        let mut idle = Idle::default();
        let on_call = Skip::OnCall {
            call: "abc".to_owned(),
            node: "node-b".to_owned(),
        };
        assert!(idle.skip(CALL, "201", on_call.clone()));
        // Passed over again for the same call is not news; for another call it is.
        assert!(!idle.skip(CALL, "201", on_call.clone()));
        assert!(idle.skip(
            CALL,
            "201",
            Skip::OnCall {
                call: "def".to_owned(),
                node: "node-b".to_owned(),
            }
        ));
        assert!(idle.skip(CALL, "201", on_call));
        assert!(idle.skip(CALL, "202", Skip::Claimed));
        assert!(!idle.skip(CALL, "202", Skip::Claimed));
        assert!(idle.skip(CALL, "203", Skip::Held { until: at(10) }));
        assert!(!idle.skip(CALL, "203", Skip::Held { until: at(12) }));
        let resting = [
            (agent("201"), Unoffered::Retry { until: at(5) }),
            (agent("202"), Unoffered::Retry { until: at(5) }),
            (agent("203"), Unoffered::Retry { until: at(5) }),
            // Not resting: the engine's own reason stands, whatever the cluster said of them earlier.
            (agent("204"), Unoffered::Unavailable),
        ];
        let _ = idle.skip(CALL, "204", Skip::Claimed);
        assert_eq!(
            idle.notices(CALL, &resting, at(0), SOON, 20),
            vec![nobody(
                "201=on_call(abc@node-b) 202=claimed 203=held(12s) 204=unavailable"
            )]
        );
        // Rung for at last: the same silence afterwards is news again, and the skips are forgotten.
        idle.offered(CALL);
        assert_eq!(
            idle.notices(CALL, &resting, at(1), SOON, 20),
            vec![nobody(
                "201=retry(4s) 202=retry(4s) 203=retry(4s) 204=unavailable"
            )]
        );
    }

    #[test]
    fn a_long_wait_with_members_passed_over_warns_once_and_not_while_the_queue_is_at_work() {
        let long = Duration::from_secs(21);
        let passed_over = [(agent("201"), Unoffered::Retry { until: at(5) })];
        let stuck = Notice::Stuck {
            members: "201=retry(5s)".to_owned(),
        };

        let mut idle = Idle::default();
        // Not yet: an agent is rung for 20 seconds.
        assert_eq!(
            idle.notices(CALL, &passed_over, at(0), Duration::from_secs(20), 20),
            vec![nobody("201=retry(5s)")]
        );
        assert_eq!(
            idle.notices(CALL, &passed_over, at(0), long, 20),
            vec![stuck]
        );
        assert_eq!(idle.notices(CALL, &passed_over, at(0), long, 20), vec![]);

        // Nobody who could take a call: a queue nobody staffs is not stuck.
        let mut idle = Idle::default();
        let away = [(agent("201"), Unoffered::Unavailable)];
        assert_eq!(
            idle.notices(CALL, &away, at(0), long, 20),
            vec![nobody("201=unavailable")]
        );

        // Somebody is on a call of this queue: a busy queue is not stuck either.
        let mut idle = Idle::default();
        let at_work = [
            (agent("201"), Unoffered::Retry { until: at(5) }),
            (agent("202"), Unoffered::OnQueueCall),
        ];
        assert_eq!(
            idle.notices(CALL, &at_work, at(0), long, 20),
            vec![nobody("201=retry(5s) 202=on_queue_call")]
        );
    }

    #[test]
    fn a_caller_who_left_is_forgotten_and_a_queue_with_no_members_says_so() {
        let mut idle = Idle::default();
        assert_eq!(
            idle.notices(CALL, &[], at(0), SOON, 20),
            vec![nobody("none")]
        );
        idle.forget(&[]);
        assert_eq!(
            idle.notices(CALL, &[], at(0), SOON, 20),
            vec![nobody("none")]
        );
    }
}
