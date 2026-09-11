# Architecture

siphon-pbx is one process built on the siphon-sip library, with siphon-rtp beside it for media,
Postgres for persistence and Redis for live state. This document is the reference for how the pieces
fit and, more importantly, why they fit that way. When the code and this document disagree, one of
them is wrong; fix whichever it is in the same change.

## Shape

```
browser ──HTTPS / WSS──▶ siphon-pbx  (one process, one image)
                          ├─ siphon-sip core (library): transports, transactions, dialogs, B2BUA, registrar
                          ├─ native call policy: REGISTER auth → registrar; every INVITE → flow engine
                          ├─ flow engine: one actor per call, CallBackend trait (live | simulated clock)
                          ├─ services: schedules and overrides, queues, voicemail, CDR + path trace,
                          │           AI gateway (hosted providers or an OpenAI-compatible local endpoint)
                          └─ HTTP API + event stream + embedded UI
siphon-rtp ◀── driven by siphon-sip's media backend (loopback control)     postgres     redis
optional:  pipecat bot (pipecat-siphon)   |   local GPU voice agent (siphon-voice-agent)
```

### One binary, embedding siphon-sip

The `siphon-pbx` binary is built on `SiphonServer::builder()`, the same embedding interface other
siphon-based network functions use. The binary supplies:

- its own product identity (`product`), which is what appears in `User-Agent`/`Server` headers and
  the startup banner;
- siphon-sip's configuration, **rendered from the PBX database** and passed with `config_string`,
  so an operator never edits a siphon YAML file;
- a native call policy (below) and its long-running services (`register_task`).

It is deliberately not a module of the general-purpose `siphon` binary: a PBX owns its configuration
lifecycle, its first-boot setup mode and its identity, none of which fit a module that is configured
from somebody else's YAML. The crates are still libraries with a thin binary on top, so composing
them into another binary later stays possible.

### No scripting, no remote control plane

siphon-sip is scriptable in Python, which is the right tool for complex carrier deployments where an
engineer writes routing logic. A PBX is the opposite case: its administrator configures behaviour
through the UI and never sees a script. siphon-pbx therefore implements siphon-sip's **native call
policy** interface in Rust: the decisions a routing script would make (answer, ring these contacts,
fail over, bridge, play, transfer) are made by the flow engine, in-process, against typed Rust.

For the same reason it does not use siphon-sip's remote control plane. That interface exists for
out-of-process controllers; in-process, it would add a serialisation hop and a second call-state
model with gaps of its own (it cannot ring a phone while keeping the caller unanswered, for
instance). The native B2BUA path already forks to registered contacts over their own flows and
relays hold between two legs.

What the native path lacks for a PBX is being added to siphon-sip: the native policy interface
itself, acting on a failed or unanswered ring instead of only observing it, and correct handling of
hold, UPDATE and INFO on calls the PBX answered itself. Until the policy interface lands, the live
call path does not exist here, and nothing in this repository pretends otherwise.

### Media

siphon-pbx never opens its own control connection to siphon-rtp. An engine call belongs to the
control connection that created it, so a second controller could not act on siphon-sip's calls in
any case. Every media intent (play a prompt, collect DTMF, record, bridge, stream to an AI agent)
goes through siphon-sip's media backend. Gaps in what the engine can do are fixed in siphon-rtp,
not worked around here.

## Call flows

A call flow is a graph: nodes are blocks, each block has typed output ports, and an edge connects a
port to the next node. The model, its validator and its executor live in `crates/siphon-pbx-flow`,
which has no I/O and no dependency on the SIP stack.

- **Versioned.** A flow is edited as a draft and published as an immutable version. A call pins the
  version it entered on, so publishing never changes the behaviour of a call in progress, and rolling
  back is selecting an earlier version.
- **One validator.** The editor, the simulator, the copilot and the live executor all use the same
  validation, so a flow that validates in the editor is exactly a flow the executor can run.
- **Cycles allowed, bounded.** An IVR menu that loops back to itself is normal. Every call carries a
  transition budget so a flow with no wait between steps cannot spin.
- **Blocks.** Entry points (inbound number, internal extension, feature code); routing (time
  schedule with holiday calendar and a feature-code override, override toggle, variable set and
  switch, extension status, language); media and people (announcement, IVR menu, ring extension,
  ring group, queue, voicemail, park, conference, record with consent, dial external); integration
  (webhook, sub-flow); AI (agent, intent classification); and hang up.
- **Variables and data sources.** A flow can set variables from static values, an HTTP lookup or
  built-in lookups (extension state, contact directory). Flows never run raw SQL; an administrator
  defines named data sources instead.
- **One model for everything that routes a call.** An extension's availability states (available,
  away, do not disturb, each with its forwarding rules) and every feature code are flows too. The UI
  presents the simple ones as forms that generate the flow, so there is a single engine and no second,
  hidden dialplan.

### Executor and the two clocks

The executor runs each call as one task that owns the call's flow state and variables. It acts on the
call through a `CallBackend` trait:

- the **live** backend (`crates/siphon-pbx-sip`, later) issues call-control actions through the
  native policy interface;
- the **simulated** backend runs on a logical clock with scripted inputs: time of day, caller ID,
  DTMF, extension and agent states.

Flow logic never reads the wall clock directly; time comes from the backend. That is what makes
schedules, ring timeouts, queue behaviour and IVR timeouts deterministic under test.

### Test cases and the path trace

- **Flow test cases** are saved next to a flow: inputs and the expected path and outcome. They run in
  the simulator on every build, and publishing refuses a change that alters an outcome until the
  change is acknowledged.
- The same test case is rendered to a **SIPp scenario** and run against the real stack. A telephony
  feature is not done until its SIPp scenario passes, and a disagreement between the simulator and
  SIPp is a bug in one of them.
- Every live call records its **path trace**: each node it passed through, with timings. The call log
  shows it directly, for example: inbound trunk, 1 min 12 s in the sales queue, answered by extension
  204, 4 min 3 s, hung up by the caller.

## AI

- **Flow copilot.** Describe a call flow in plain language and get a draft: the model produces a graph
  against the flow schema, the validator checks it, the simulator runs the flow's test cases against
  it, and the result is shown as a diff on the canvas. A person publishes; the copilot never does, and
  AI-originated changes are recorded in the audit log.
- **Questions answered by running the flow.** "What happens when this number calls on Sunday at 18:05?"
  is answered by the simulator, not by the model's guess.
- **AI blocks.** An agent block connects the caller to a voice agent (a pipecat bot or the local GPU
  agent) over siphon-rtp's WebSocket bridge. The agent's tools (transfer, end, set a variable) call
  the PBX API, and the block exits to the matching port so the flow continues.
- **Transcripts.** Voicemail transcription and summaries, locally or through a configured provider.
- **Keys.** Provider keys are entered in the UI and sealed at rest with AES-256-GCM under a master key
  generated on first start.

## Data

- **Postgres** holds configuration, flows and their versions, CDRs with path traces, voicemail
  metadata and the audit log. Every table carries a tenant identifier from the first migration; the
  product is single-tenant for now, and adding tenancy later would otherwise be the most invasive
  migration a PBX can have.
- **Redis** holds live, reconstructible state: registrations as last seen, queue positions, agent
  states, and the fan-out of events to connected UI sessions.
- Migrations are numbered SQL files embedded in the binary and applied in a transaction at start.

## First start

1. A one-shot `init` container generates the Postgres and Redis passwords and the master key into a
   named volume. Secrets are never passed on a command line.
2. siphon-pbx starts in **setup mode** and logs a one-time setup URL with a token, so a freshly started
   box on a public address cannot be claimed by whoever reaches it first.
3. The browser wizard collects the administrator account, the public address or domain (detected where
   possible), TLS, time zone and locale, an extension range with generated SIP passwords, and
   optionally a first trunk and an AI provider.
4. siphon-pbx renders siphon-sip's configuration from that and restarts its core in normal mode.

`.env` exists only for optional overrides; a working system needs none.

## Security defaults

- siphon-sip's automatic banning of abusive sources is on.
- No default passwords anywhere; SIP credentials are generated.
- Toll-fraud guard: outbound destinations are allow-listed and each extension has rate and spend
  limits.
- TLS and SRTP wherever the peer supports them.
- The UI uses the same public, authenticated API as any integration; there are no private endpoints.

## Crates

| Crate | Responsibility | Depends on siphon-sip |
|---|---|---|
| `siphon-pbx-flow` | flow model, validator, executor, simulator | no |
| `siphon-pbx-core` | domain (extensions, queues, schedules, voicemail, CDR), Postgres, Redis | no |
| `siphon-pbx-api` | HTTP API, authentication, event stream, embedded UI | no |
| `siphon-pbx-sip` | the native call policy: the live `CallBackend` | yes |
| `siphon-pbx` (bin) | embedding, configuration rendering, setup mode | yes |

Only the last two link the SIP stack, so everything else builds and tests quickly and without it.
Crates are added in the change that gives them real content.
