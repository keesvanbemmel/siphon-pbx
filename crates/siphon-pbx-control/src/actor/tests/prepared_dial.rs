//! A voice bot that answers a Prepare bot block with a number to dial instead of taking the call: what the
//! call dials, and what it lets go of. The ports themselves are the flow engine's, tested there.

use siphon_pbx_flow::distribution::Rule;
use siphon_pbx_flow::model::{BotPool, DialTo, PrepareVoiceBot, variable};

use super::*;

/// Prepare bot, its `dial` port to a Dial out of the number the bot gives, and `ready` to a hang-up.
fn dial_what_the_bot_says(bot: Option<&str>, pool: Option<BotPool>) -> Flow {
    flow(
        vec![
            node(
                "prepare",
                Block::PrepareVoiceBot(PrepareVoiceBot {
                    bot: bot.map(VoiceBotId::from),
                    pool,
                    max_wait_secs: 10,
                }),
            ),
            node(
                "person",
                Block::DialOut(DialOut {
                    trunks: vec![TrunkId::from("carrier")],
                    every_outbound_trunk: false,
                    whatsapp: None,
                    to: Some(DialTo::Variable {
                        name: variable::PREPARED_NUMBER.to_owned(),
                    }),
                    number: NumberForm::E164,
                    caller_id: CallerId::Trunk,
                    ring_secs: 20,
                }),
            ),
            node("bot-has-it", Block::HangUp),
            node("nobody", Block::HangUp),
        ],
        vec![
            edge("inbound", port::NEXT, "prepare"),
            edge("prepare", port::READY, "bot-has-it"),
            edge("prepare", port::UNAVAILABLE, "nobody"),
            edge("prepare", port::DIAL, "person"),
            edge("person", port::NO_ANSWER, "nobody"),
            edge("person", port::BUSY, "nobody"),
            edge("person", port::REJECTED, "nobody"),
            edge("person", port::NO_ROUTE, "nobody"),
        ],
    )
}

/// The bot is ready after 200 ms and gives `dial`; whoever is dialled then does not answer.
fn bot_gives(dial: Option<&'static str>) -> Plan {
    let mut plan = bot_ready_after_200_ms(None);
    plan.prepare.ready_dials = dial;
    plan.ring = Some(RingResult::NoAnswer);
    plan
}

async fn called(flow: Flow, plan: Plan) -> Finished {
    run_call(
        Lookup::Live(flow),
        handover(Some(NUMBER)),
        plan,
        FakeHistory::default(),
    )
    .await
}

fn the_record(finished: &Finished) -> &CallRecord {
    let [record] = finished.records.as_slice() else {
        panic!("expected one record, got {:?}", finished.records);
    };
    record
}

#[tokio::test(start_paused = true)]
async fn the_number_a_bot_gives_is_dialled_over_the_trunk_and_the_bot_is_let_go() {
    let finished = called(
        dial_what_the_bot_says(Some(BOT_ID), None),
        bot_gives(Some("+15550142")),
    )
    .await;
    assert_eq!(
        visited(the_record(&finished)),
        vec!["inbound", "prepare", "person", "nobody"]
    );
    let [legs] = finished.dials_out.as_slice() else {
        panic!("expected one call out, got {:?}", finished.dials_out);
    };
    assert_eq!(legs.len(), 1);
    assert_eq!(legs[0].uri, "sip:+15550142@carrier.test:5060");
    // The bot never had the call: no media connection, and told once that it is not coming.
    assert!(finished.bot_addresses.is_empty());
    let [told] = finished.prepares.as_slice() else {
        panic!("expected one prepare, got {:?}", finished.prepares);
    };
    let [cancelled] = finished.cancels.as_slice() else {
        panic!("expected one cancel, got {:?}", finished.cancels);
    };
    assert_eq!(cancelled.session, told.session);
    assert_eq!(finished.live_voice_sessions, 0);

    // The same flow and a bot that names no number: the control that it is the number doing this.
    let finished = called(dial_what_the_bot_says(Some(BOT_ID), None), bot_gives(None)).await;
    assert_eq!(
        visited(the_record(&finished)),
        vec!["inbound", "prepare", "bot-has-it"]
    );
    assert!(finished.dials_out.is_empty());
}

#[tokio::test(start_paused = true)]
async fn one_of_the_organisations_own_extensions_is_rung_and_no_trunk_is_used() {
    let finished = called(
        dial_what_the_bot_says(Some(BOT_ID), None),
        bot_gives(Some("201")),
    )
    .await;
    assert_eq!(
        visited(the_record(&finished)),
        vec!["inbound", "prepare", "person", "nobody"]
    );
    assert_eq!(finished.dials.len(), 1, "{:?}", finished.dials);
    assert!(finished.dials_out.is_empty(), "{:?}", finished.dials_out);
    assert_eq!(finished.live_voice_sessions, 0);
}

#[tokio::test(start_paused = true)]
async fn a_pool_bot_that_gives_a_number_is_freed_and_not_counted_as_having_taken_the_call() {
    let pool = || pool_of(Rule::Percentage, &[(BOT_ID, 100, None)]);
    let finished = called(
        dial_what_the_bot_says(None, Some(pool())),
        bot_gives(Some("+15550142")),
    )
    .await;
    assert_eq!(finished.dials_out.len(), 1);
    assert_eq!(
        finished.pool_log,
        vec![format!("choose:{BOT_ID}"), format!("release:{BOT_ID}")]
    );
    assert_eq!(finished.pool_places_held, 0);

    // The control: the same bot taking the call is counted.
    let finished = called(dial_what_the_bot_says(None, Some(pool())), bot_gives(None)).await;
    assert!(
        finished.pool_log.contains(&format!("take:{BOT_ID}")),
        "{:?}",
        finished.pool_log
    );
}

#[tokio::test(start_paused = true)]
async fn a_caller_who_hangs_up_as_the_bot_gives_a_number_leaves_nothing_behind() {
    // Before the bot's answer, at the same moment, and while the person rings.
    for hangs_up_after_ms in [100, 200, 201] {
        let mut plan = bot_gives(Some("+15550142"));
        plan.prepare.caller_hangs_up_after_ms = Some(hangs_up_after_ms);
        plan.ring = None;
        let finished = called(dial_what_the_bot_says(Some(BOT_ID), None), plan).await;
        assert!(
            matches!(the_record(&finished).outcome, Outcome::CallerHungUp { .. }),
            "{hangs_up_after_ms}: {:?}",
            the_record(&finished).outcome
        );
        assert_eq!(finished.cancels.len(), 1, "{hangs_up_after_ms}");
        assert_eq!(finished.live_voice_sessions, 0, "{hangs_up_after_ms}");
        assert_eq!(finished.live_calls_left, 0, "{hangs_up_after_ms}");
    }
}
