# Shared Behavior Contracts (`rust`)

The [hero regressions](HERO_HEADLESS_TESTS.md) use synthetic Rust fixtures. The [pellet rings](../fixtures/behavior/player-pellet-rings-v1.json) include a 20-pellet volley. The [settled damage contract](../fixtures/behavior/passive-damage-routing-v1.json) separates passive listeners from the scaled ultimate meter. The [owner teleport contract](../fixtures/behavior/owner-teleport-press-v1.json) starts with a confirmed destination and checks blocked arrivals and repeated presses.

The [Reaper room contract](../fixtures/behavior/reaper-room-v1.json) specifies healing, protection, radial pulses and cancellation. The [status and deployable contract](../fixtures/behavior/hero-room-status-v1.json) supplies a small status catalog and graph inputs, airborne and landed fuses, a moving companion, panel geometry, three sentries and two allied pad pairs. The room tests check the resulting health, control duration, visibility and ownership. Separate sources retain their own healing credit. A split impact and a burn keep independent timers through both impact orders.

The [contact deployables contract](../fixtures/behavior/contact-deployables-v1.json) uses synthetic receiver geometry and two allied owners. Recasting a shield preserves the other owner's shield. Paired pads use distinct definitions, choose the nearer entrance, reject enemies and retire together. The test checks the Interact bit against the command decoder.

The [ten-hero action schedule](../fixtures/behavior/hero-ability-rounds-v1.json) lists the inputs and required outcomes for `live_suite_hero_rounds`. Its offline tests check slot coverage, evidence from wire messages, and rejection of false positives. Live runs require the prepared runtime and one Windows client.

The [assembly broadcast contract](../fixtures/behavior/custom-assembly-broadcasts-v1.json) checks controller and placement message order. In two payload rooms and six assault rooms it injects opening commands and verifies immediate pose and collision reset. The [door binding contract](../fixtures/behavior/assembly-room-door-bindings-v1.json) checks placement overrides, missing entities and the authored reset receiver.

The [arena supply regression](../fixtures/behavior/room-directed-definition-v1.json) sends one external supply message after the regular quota is met. The original mode graph spends the credit and assigns the weight through the body listener. The phase timer is outside this scope.

The [definition inbox contract](../fixtures/behavior/room-definition-inbox-v1.json) checks both directions of ordinary message delivery. A passive mode entry reads the sending entity’s binding written after the broadcast. The test excludes retired senders and checks FIFO payload order.

The [area creation contract](../fixtures/behavior/room-area-first-create-v1.json) checks the first timed spawn and its count guard. The [live stack contract](../fixtures/behavior/statescript-live-stack-v1.json) covers native observations across samples. The rigid teleport fixture also checks when a declared self tag gains its first member.

The [loaded seat contract](../fixtures/behavior/statescript-loaded-seats-v1.json) checks the loading and team capacity queries used by opening scripts. The room supplies the latest loaded playing seats independently of live body counts.

The [area entry contract](../fixtures/behavior/room-area-entry-v1.json) starts the scoped mode entry on two arenas with default and custom settings. It checks ordered anchor collection and removal of the preplaced body before the next states run.

The [area mode rule contract](../fixtures/behavior/statescript-area-mode-rules-v1.json) checks shared defaults, mode variables, preset precedence and missing sources. Prepared rooms run the scoped opening assignment with the effective settings.

The [rigid teleport contract](../fixtures/behavior/room-rigid-teleport-v1.json) checks the control state begin plug, self-targeting, destination bounds, velocity reset and exclusion from later impulses. A prepared test activates the original state directly on both rigid definitions. Goal delivery remains separate.

The [five-round Control contract](../fixtures/behavior/control-five-rounds-v1.json) tracks two ECS bodies across a deciding round, checking point rotation, HUD publications and one match result. The mounted time-scale state drives movement and presentation during the authored intermission waits. The test checks release at summary and bypass on the deciding round. Positions are supplied by the test. Stage selection and scoring still use the compatibility round.

The [rigid impulse cases](../fixtures/behavior/room-rigid-impulse-v1.json) cover velocity changes from a scripted listener, invalid operands and retirement. The same fixture checks controlled-body flags for dynamic listeners, missing samples, mismatched subjects and retired bodies. Motion integration remains separate.

The [contact pair](../fixtures/behavior/physics-contact-v1.json) checks both recipients, the shared position and opposite normals. Invalid pairs and non-finite samples are rejected.

The [definition inbox](../fixtures/behavior/room-definition-inbox-v1.json) covers ordered delivery and retirement. The [directed definition case](../fixtures/behavior/room-directed-definition-v1.json) follows a mode action into an authored body listener.

The [Control room roster](../fixtures/behavior/control-live-roster-v1.json) samples occupants from ECS bodies. The [recapture delivery cases](../fixtures/behavior/control-recapture-delivery-v1.json) reuse the [Control timeline](../fixtures/behavior/control-round-v1.json) to check point and mode retransmission and late observers.

The [rigid lifecycle contract](../fixtures/behavior/room-dynamic-definition-lifecycle-v1.json) covers placed and allocated identities, shared and placement-only tags, tag mutation, retirement and recreation. The [placement contract](../fixtures/behavior/tagged-placement-pose-v1.json) checks that the generator preserves the source definition when available.

ORPHEUS stores language-neutral JSON contracts under `fixtures/behavior/`. Cross-language consumers compare Python (`main`) and Rust (`rust`) through production code paths. Rust-only regression contracts identify their narrower scope explicitly. Public fixtures use synthetic inputs.

The Rust-only [selectable target respawn fixture](../fixtures/behavior/selectable-target-respawn-v1.json) exercises a hero change, a forced respawn and a second selection. The replacement must own the selector, retain the health, armour and shield pools and leave exactly one target in the original slot after reselection. Run `cargo test --locked -p orpheus-sim --lib selectable_target_respawn_preserves`.

The Rust-only [NPC status velocity admission fixture](../fixtures/behavior/npc-status-velocity-admission-v1.json) pins mode-independent velocity admission for live scene enemies. A played knockback status graph (Doomfist Uppercut `0x0E7D`) routes its `STU_FF3471E9` node through the generic velocity-op arm on both Junkenstein and non-Junkenstein NPC pair hosts: the strict scene-enemy VM completes without `UnsupportedAction`, and the authored vertical reset plus impulse land in the per-tick `control_records.velocity_changes` queue the combat consumer drains for every scene enemy (issue #217 follow-up: Uppercut failed to launch Practice Range training bots with console spam). The scalar-edit and vertical-impulse shapes gained matching NPC pair paths so all four velocity entry points behave uniformly; the flashbang horizontal-cap contract now accepts the same cap in non-Junkenstein modes.
The Rust-only owner jump-cancel fixture also pins a fresh jump on the same frame as an accepted natural arrival: the drive velocity retires normally. A scope cancelled before result delivery still discards the stale result and follows the jump release path.

The Rust-only [owner locomotion reconciliation fixture](../fixtures/behavior/owner-locomotion-reconciliation-v1.json)
pins frame-based correction eligibility. Mounted mobility blocker classes contribute their state sites once
at mount (never a kit-wide static veto); eligibility is recomputed from the VM's active state indices on
completed posed steps, so dormant mobility, plain locomotion and camera-only states (aim-down-sights) keep
the owner reconciliation channel open, while an actually active movement drive blanks it. The synthetic phase
sequence pins the transitions: an ineligible span opens no voluntary history, a mandatory motion window inside
the span opens and preserves it, the pending mandatory candidate survives the span, and re-eligibility resumes
recording from the current pose. Frame ACK and the stale-correction guard keep their previous behavior. The
mount-site extraction is pinned by the `mounted_blockers_pin_only_active_capable_state_sites` unit test and
the end-to-end dormant-ADS channel by the prepared Practice Range movement probe.

The Rust-only [owner jump-cancel fixture](../fixtures/behavior/owner-jump-cancel-v1.json)
pins the airborne jump cancellation of an active fixed-target drive: one processed
command step whose only jump transition is a fresh press retires the drive without
the withdrawal subtraction and without an added impulse, keeping the pinned measured
velocity for exactly one retirement step; the body flies on under gravity alone.
Natural completion still retires through the ordinary subtraction path, and a
held jump, a command gap, or an earlier retirement never consume the release. The
synthetic lane is pinned by the `airborne_jump_cancel_release_keeps_the_pose_velocity_once`
unit test and the authored-graph case by the prepared hook lane.

The Rust-only [localized roster budget fixture](../fixtures/behavior/localized-roster-budget-v1.json)
pins the shared match-roster datagram contract with synthetic localized display names:
a roster that fits is returned byte-identical; an over-budget roster is returned with
the largest common display-name byte ceiling (cut on UTF-8 boundaries) that fits,
with every slot, team, controller and human name untouched and the pinned framed
sizes on both sides so the ceiling cannot drift smaller unnoticed. An irreducible
roster (empty names still over budget) keeps its existing hard failure. The contract
runs through the production builder used by validation, the initial send and every
retry in one place.

The Rust [Venom Mine handoff fixture](../fixtures/behavior/venom-mine-handoff-v1.json)
pins the supported hostile scan and instance-local result bindings across
renumbered graphs. The server rejects different filters or mismatched scopes
instead of replacing them with its own targeting policy. The room regression
checks second-peer poison feedback and adjacent-tick damage settlement.

The Rust-only [Venom Mine ECS presentation fixture](../fixtures/behavior/venom-mine-ecs-presentation-v1.json)
pins how the deployed actor composes its presentation from authored records:
the definition's entity record supplies the idle graph, the volley on-spawn
script carries the producer `STUStatescriptActionSendGameMessage` addressed
through a renumbered dynamic variable, and the room seeds only the creator
body wire into that variable. The tests check one producer message per deploy
sent by the actor's own wire through the script outbox, the frozen shared
idle baseline (the host never advances after deploy), the pre-acknowledgement
collapse of an unseen actor reference, the per-viewer re-key onto the handoff
wire a viewer actually saw, replacement, retirement and the plain-gameplay
degradation of a definition without an entity record. The fixture also pins
the flight-controller half of the rule: a record whose graph bindings are
empty, or whose bindings reference graphs the pack does not carry, resolves
no root and must leave a native projectile controller scriptless at creation
(`expected_mount: scriptless`), because the deployable idle sweep reads the
resulting snapshot-without-active-states as a completed script; a record
with a resolvable binding still mounts its VM and is retired by the same
sweep when that script completes.

The Rust-only [deployable terminal fixture](../fixtures/behavior/deployable-terminal-v1.json)
pins the retirement lifecycle of a deployed actor on the owner and observer
streams: exactly one terminal projection, its authored end callouts riding an
acknowledged observer delta so the end effect replays at the event, the bare
`Destroy` released on the acknowledgement after the display window (or at the
no-acknowledgement bound), resend-once semantics for a lost projection, and
the silent replacement path. When the loaded catalog declares exactly one
model-free, root-free scriptable pet with the attachment policy pair and no
gameplay or model components, that definition is resolved automatically as
the notice host: the acknowledged owner terminal releases the actor
immediately and re-presents the frozen passive state (end flag, cleared
deployment latch, ended visual states — no actions) on a distinct owner-only
helper entity cleaned up within the window. Missing or ambiguous catalog
evidence keeps the held presentation; the no-acknowledgement bound is never
shortened and observers never see a helper. The end variables are the ones the
actor graph's presenter bindings declare; no identity or GUID appears in
production code.

The Rust [custom-room creation contract](../fixtures/behavior/custom-room-create-v1.json) compares client default room settings, roster, and leave message bodies against the Python reference using a synthetic player and room.

The Rust-only [custom preset availability contract](../fixtures/behavior/custom-preset-availability-v1.json) checks the login celebration used by the client to admit seasonal custom presets. It covers an empty event list, Halloween, Anniversary, the raw Anniversary GUID, and an Anniversary Remix. The fallback record uses the lobby date range with empty rewards and map swaps. A matching configured record keeps its existing fields and dates.

The Rust-only [custom-room edit contract](../fixtures/behavior/custom-room-edits-v1.json) exercises the encrypted client lobby connection. It checks account and slot validation, automatic seating, room and team names, and a multipart save with an ordered hero override. It verifies the previous settings remain visible during upload and checks both a preset refresh and an update within the same preset.

The Rust-only [custom-room start contract](../fixtures/behavior/custom-room-start-v1.json) covers the solo host's Start request in target client. The encrypted TCP and UDP replay checks the selected map, mode, preset, and team roster, then world baselines and the first hero spawn. It covers the default when-full wait, an immediate mode setting, a manual map override, in-place assembly with a countdown, and return and restart after the old match link closes.

The Rust-only [multiplayer room contract](../fixtures/behavior/custom-room-multiplayer-v1.json) checks the Game Browser reply prefix, listing identity and occupancy, native join request, and shared automatic seating on synthetic accounts. The prepared release replay uses two independent TCP and UDP connections.

The [observer movement clock contract](../fixtures/behavior/observer-movement-clock-v1.json) checks movement after two peers have spawned. The observer pose uses the packet frame and projects input and crouch timing from the pose's room sample. Owner corrections use the original command-frame history.

The [PvP hit contract](../fixtures/behavior/pvp-hit-owner-stream-v1.json) applies nonlethal damage in both directions between two spawned players. The prepared client test checks that each player can still advance inputs and acknowledge an updated owner StateScript frame after every hit.

The Rust-only [authored Escort route fixture](../fixtures/behavior/escort-authored-route-v1.json) loads synthetic map data through the regular catalog. It checks mirror filtering, coefficient conversion to the shared spline's control points, checkpoint ordering and timings, spawn selection, route gate commands, and the rollback floor after automatic movement. The prepared client test exercises the real maps through the per-connection delivery queue.

The [Escort assembly, seat and pose fixture](../fixtures/behavior/escort-assembly-seat-pose-v1.json) supplies the typed null hero selection request and Python-equivalent wire bytes for nonzero body pitch. The prepared replay checks replacement selection, setup headings, the live seat acknowledgement barrier, and pitch on the authored rail.

The [Assault round fixture](../fixtures/behavior/assault-round-v1.json) covers ordered capture, contested occupancy, segment retention, overtime, and the exact waypoint enum encoding. The prepared replay exercises both teams and a late viewer across all six client capture courses, including descriptor loss and the acknowledgement barrier between waypoints.

The [Hybrid round fixture](../fixtures/behavior/hybrid-round-v1.json) checks the capture and payload stage sequence, overtime expiry at A, the unlock gate, and the shared round clock. The prepared replay covers all ten client Hybrid map variants, retransmission of the completed point, the late viewer's unlock snapshot, and the two payload checkpoints.

The [Hybrid handoff feedback fixture](../fixtures/behavior/hybrid-handoff-feedback-v1.json) drives a prepared King's Row room through point A capture. It checks the original mode timer, suppression when battle ends before the timer, ordered Queue 1 actions with the attack-team input, retries for both teams, and a late baseline that skips the actions. Original-client playback remains pending.

The [timed point guidance fixture](../fixtures/behavior/timed-point-guidance-v1.json) covers the mode's local message and its nested announcer. The mode uses the selected point and its section to send the ordinal. The announcer waits 100 milliseconds and emits the corresponding client pulse. Prepared King's Row and Hanamura coverage checks the first eligible tick, both teams' reliable retry, the late baseline, and the absence of the retired direct cues. Hybrid's handoff to the payload leaves the second-point pulse absent. Original-client voice playback remains pending.

The [match audio fixture](../fixtures/behavior/match-audio-v1.json) covers the authored battle-opening message and the announcer pulse in prepared Dorado, King's Row, and Hanamura rooms. It checks the preparation boundary, one room pulse, the attacker-team input, both teams' reliable deltas and retries, and a late baseline with playback disabled. Original-client playback remains pending.

The [battle-opening body voice fixture](../fixtures/behavior/timed-body-opening-voice-v1.json) exercises the server-side receiver on both teams in Dorado. Bodies present at battle start run the authored five-to-six-second wait and request their actor voice. Bodies spawned after the broadcast have no pending wait. The test checks the room's voice notices and speaker identity.

The [payload checkpoint baseline fixture](../fixtures/behavior/payload-checkpoint-baseline-v1.json) pins the type, section, and configured checkpoint time sent by the placed objective script. The prepared Escort and Hybrid replays check Queue 1 baseline bytes, the live cart reference, mode baseline ordering, retries, and late join. Hybrid also checks its separate casual round clock.

The [payload cart progress fixture](../fixtures/behavior/payload-cart-progress-v1.json) pins the cart stack, its rail input, and its shared output. The prepared Escort and Hybrid replays check the locked cart, progress within a checkpoint section, checkpoint transitions, reliable retry, and the current value on late join.

The fixture also checks the prepared placement contract. The cart VM takes its root graph and instance overrides from the selected objective. The observer projection uses that same graph. A graph loaded in the catalog still requires an attachment on the selected placement.

Its activation scenario runs a prepared room through setup, battle, and completion with both stock and out-of-range placement settings. It checks the original mode publication, cart parameter bindings, activation stack, and target tracking teardown. Escort and Hybrid delivery exercises check the shared activation value and stack, reliable retries, and late join.

The [cart activation callout fixture](../fixtures/behavior/payload-cart-activation-v1.json) checks the original cart action at the Escort battle start and the Hybrid handoff. Both teams receive the action through the cart's acknowledged stream. The replay compares the delta bytes, retries a lost acknowledgement, and checks that a late viewer skips the past action. the client's announcer script selects the line for each team.

The [cart checkpoint feedback fixture](../fixtures/behavior/payload-checkpoint-feedback-v1.json) drives a prepared Dorado cart across its first checkpoint. The waypoint's authored flag controls the cart effect and callout, including when a placement override mutes them while still awarding the checkpoint. Both teams check the VM action order, the effect's attack-team input, reliable retries, and late join. The client evaluates the effect condition and parameter.

The [match audio fixture](../fixtures/behavior/match-audio-v1.json) checks the exact server-scheduled cues for both Escort teams and the mode's short actions. Both checkpoint transitions leave the scheduler's cue list empty, while the cart checkpoint feedback regression checks the authored effect and callout.

The [unattended rail fixture](../fixtures/behavior/payload-unattended-rail-v1.json) takes attackers off the cart while a defender remains nearby. It checks the cart VM's default wait and a placement override, cancellation when an attacker returns, integration at and after expiry, the rollback floor, and the distance seen by an existing viewer and a late joiner.

The [cart attachment fixture](../fixtures/behavior/payload-cart-unlock-effects-v1.json) covers the placement receivers for cart activation and unlock. It checks that progress mappings start on activation, preserve their start time through the unlock effect, and receive whole-route samples on both sides of the authored threshold. Gibraltar exercises the effect-only attachment. The prepared room checks both teams' cart streams, reliable retry, and the current mappings, progress, and effect in a late viewer's baseline.

The [cart finish warning fixture](../fixtures/behavior/payload-finish-warning-v1.json) supplies rail samples to a prepared Dorado room. It checks immediate music publication, cancellation on leaving range, a fresh four-second wait on re-entry, and the authored callout in the acknowledged cart delta. Both teams retry that delta after a lost acknowledgement. A late viewer receives the current music state and skips the historical callout. Original-client audio acceptance is pending.

The [timed mode final music fixture](../fixtures/behavior/timed-mode-final-music-v1.json) samples the room clock at 30.001 seconds, 30 seconds, and expiry. The authored mode stack rounds the clock and its timed branch publishes the music state. The prepared room regression covers Escort, Hybrid at point A, and Assault. It checks both teams, retries of the mode delta, and the active publication on late join. The original client owns playback and mixing.

The [payload push block fixture](../fixtures/behavior/payload-push-block-v1.json) exercises a defender leaving, returning before the authored wait expires, and leaving again. The prepared Dorado room checks that the original cart stack remains active through the second wait, that player-driven travel starts at the VM timer boundary, and that the cart stream retries the release and gives late joiners the current stack and variable.

The same Dorado replay checks that the authored rail branch starts and stops its direction stack, animation and data flow mapping as defenders come and go. The animation counter advances when the branch restarts at the wait deadline, before the next step moves the cart.

The [rail speed fixture](../fixtures/behavior/statescript-rail-speed-v1.json) covers the VM-to-host command lifetime. It exercises signed speeds, a zero-speed hold, withdrawal on an invalid input, recovery, and withdrawal when the authored parent exits. A host without a rail binding runs the base state lifecycle. The prepared client VM probe exercises the retail cart's occupancy and eligibility switches, the speed expression's live variable and native inputs, and withdrawal on blocking and parent exit. Room rail integration has a separate acceptance boundary.

The Rust-only [rail arrival fixture](../fixtures/behavior/statescript-rail-arrival-v1.json) pins feedback to the active command site. The arrival branch reads the newly written target and route fraction. A terminal sample traverses the arrival branch before finishing the state and withdrawing its speed. The client probe scopes the player and automatic drive branches and forwards their messages to the authored waypoint graph. Prepared room routing and client acceptance are separate gates.

The [payload waypoint placement fixture](../fixtures/behavior/payload-waypoint-placement-v1.json) checks that the route preserves authored placement IDs and script attachments at the corresponding spline indices. It covers a geometry-only segment, a scripted route stop, a checkpoint, and conflicting placement IDs. The prepared client catalog probe checks the Dorado and King's Row routes and their wait, gate and automatic-drive overrides. The room probe checks one subscriber per attached placement, the live cart source and its authored section bounds, inclusive rebinding after a narrower range, and rejection of a detached subscriber graph.

The [route gate door fixture](../fixtures/behavior/route-gate-door-v1.json) pins the prepared Dorado opening after the first checkpoint. The room checks the attached graph and animation, the collision boundary supplied by its wait, acknowledgement of the placement identity before Queue 1, reliable retry for both teams, and the current pose on late join. A second replay exercises addressed open, close, reopen and withdrawal on the same placement. The Escort startup replay checks the exact set of checkpoint, health pack and authored door views after placement acknowledgement across all six maps. Retail animation and traversal are pending.

The prepared arrival replays check the directed gate-tag message and the cart VM's gate lists published to the mode entity. The player-driven arrival covers an authored open tag, an unset close tag, and non-scoring arrivals with matching and unmatched tags. The automatic segment adds a tagged placement to the open list at its start and moves that placement to the close list at its end. The replays sample the cart provider and the mode VM’s directed door requests and open/close notifications. They check the recipients, open value, startup inputs, and withdrawal of the former open publication. The separately registered door replay checks the mounted receiving placement.

The [route gate notification placement fixture](../fixtures/behavior/route-gate-notification-placements-v1.json) checks that the runtime generator admits a placement once per mode when its tag appears on the rail and its attached graph has a server subscription to a route gate notification. Untagged routes, disallowed placement identifiers, and graphs without a matching subscription contribute no roots. The prepared client catalog probe checks the King's Row effect overrides, the separate winter placements, the Junkertown voice stimulus overrides, and empty tag matches. Room delivery to these graphs is a separate acceptance step.

The [route gate effect fixture](../fixtures/behavior/route-gate-effect-delivery-v1.json) uses the final King's Row Hybrid waypoint to send the mode's addressed notification to the placed effect receivers. The prepared room replay checks the short action's effect override, five sustained states, and that crossing the final waypoint leaves the unrelated placement's earlier action history unchanged. It also checks the Queue 4 identity prerequisite, both teams' Queue 1 retries, and a late observer's current effect state and action cursor. A receiver replay checks targeted open, close, reopen and withdrawal.

The [route gate tracking receiver contract](../fixtures/behavior/route-gate-tracking-receiver-v1.json) uses a Junkertown Escort checkpoint to exercise the authored section notice and addressed gate notification through the prepared room. Both placements bind the authored section, and the addressed placement starts its tracker and updates its own team through the room host. Withdrawing the provider ends the tracker while the section is outside both placements' scope. The tracking roots execute on the server. Positional voice, downstream effects, and original-client checks have separate acceptance.

The commanded-arrival case moves a room cart over a physical checkpoint with an active player rail command. It checks the cart's arrival target, the placed recipient's cart parameter, checkpoint credit and its rollback limit. The same geometry with a non-scoring section from the waypoint retains the current round section. A subsequent sample leaves the committed section unchanged. The later automatic case uses Dorado's authored route segment and checks that its end placement receives the cart, supplies the wait, and leaves the score unchanged. The physical rollback limit still applies at the end of the segment.

The [payload waypoint dwell fixture](../fixtures/behavior/payload-waypoint-dwell-v1.json) gives the placed script two wait overrides while the track's compatibility wait stays fixed. The prepared room replay checks uninterrupted travel for a zero wait and stops at the waypoint for a positive wait. It checks the active cart hold in the reliable stream, retries of the hold and release, and the current hold on late join. The first movement after expiry integrates only the time beyond the VM deadline.

The [cart tracking fixture](../fixtures/behavior/payload-room-tracking-v1.json) exercises the mounted cart graph in prepared Dorado and King's Row rooms. A defender inside the legacy cylinder and outside the authored sphere stays out of the roster. A visible attacker can count as present while the separate eligibility filter prevents movement. The player rail command combines the ruleset and placement multipliers with the authored roster expression. The mover takes that speed after the hybrid unlock and initial automatic segment. The cart stream delivers the rosters, retries the eligibility delta, and gives a late joiner the current roster. The [push-block fixture](../fixtures/behavior/payload-push-block-v1.json) checks that the real timer release clips the interval integrated at the commanded speed.

The King's Row replay supplies a different compatibility speed and ruleset multiplier. It checks that the cart stays still through unlock, advances at the graph's automatic speed without attackers, and stops at the route bound. A wait override on the end placement holds the cart even when an eligible attacker returns. The player command then uses only the portion of the step after the waypoint VM's deadline.

The [cart healing fixture](../fixtures/behavior/payload-cart-healing-v1.json) checks both attacker lists in a prepared Dorado room. The healing-only attacker gains the same health as the eligible attacker and stays out of the push list. Preparation, opposing players, and players outside the radius exercise the exclusion boundaries. Health changes enter the existing player health stream.

The [timed objective registration fixture](../fixtures/behavior/timed-objective-registration-v1.json) mounts placements out of section order and uses the sender and section from each authored registration. It exercises the current objective stack across section changes, an unchanged section, and a return to the opening section. It also checks the active HUD publisher, a zero cart reference on a capture course, and the requirement for placement bindings on an active course. The prepared Escort, Hybrid, and Assault room replays check the registered list, selected reference, HUD states, and cart reference at entry, after a checkpoint or point transition, and on late join. Escort also exercises reliable retry.

The same contract pins the cart HUD short action. The prepared Escort replay checks one VM dispatch on startup and no additional action when advancing to the next checkpoint. Hybrid checks zero dispatches during capture and one at handoff. Both teams check the actual mode delta bytes and the retry of that delta before acknowledging it. Late joins seed the action cursor from the room and receive the current cart reference. Assault checks zero cart actions across the point switch.

The prepared timed point reset checks that the mode's authored initial reset reaches every active-course point placement, including the inactive second point in Assault. Each receiver publishes zero progress and peak and the defending team as initial owner. The mode HUD reads the selected point's initialized progress.

The prepared capture placement check covers the selected point's attached presenter in Assault and Hybrid. Room preparation resolves the attachment and the acknowledged point stream uses that graph. A missing attachment rejects room preparation. The replay verifies the reset receiver, capture area, and distinct capture and decay overrides.

The timed objective fixture also exercises the mode's HUD progress stack with shared samples from capture placements. It changes progress without switching points, then switches to a point with zero progress. The prepared Assault and Hybrid replays assert the same shared scope used by the cart branch. The mode stream must retry point progress and use the newly selected source after a point switch or cart handoff, including for late joins.

The same fixture checks the standard HUD goal in the mode instance. The prepared room replays check that the goal is absent before battle and equals the authored threshold during progress, after a point switch or cart handoff, and on late join. The shared progress continues to track the active objective.

The same fixture checks the standard timed-mode live score in the mode's instance and shared scopes. The original startup entry activates the publishing stack. Prepared room replays check the starting score, an Escort checkpoint, the Hybrid capture and next checkpoint, the Assault point switch and final capture, reliable retry, and late join.

The [timed point completion fixture](../fixtures/behavior/timed-point-completion-credit-v1.json) drives real player bodies through point completion in prepared Hybrid and Assault rooms. The mode action reads the completed point's participant sample. Only those bodies receive the credit on their next VM frame. The Assault case changes the participants at B and checks that late arrivals and the bodies from A are excluded.

The Rust-only [objective overtime fixture](../fixtures/behavior/objective-overtime-v1.json) checks the three-second boundary, default Control score window, and fuse decay. The prepared replay checks native HUD inputs and states on both teams, retries, the late-viewer baseline, and overtime exit.

Its first automatic payload scenario runs a King's Row room through capture and unlock, moves the attacker away, and expires the clock while the cart drives itself. It checks the cart's authored hold and route arrival count, the full fuse and subsequent release, reliable cart and mode retries, and late-join state. The Dorado automatic arrival replay checks that a later automatic segment does not hold overtime.

The King's Row replay also checks the automatic branch's direction stack, animation, and data flow mapping on the reliable cart stream. The branch states retire in the arrival update.

A second King's Row scenario expires the round clock before the cart unlocks. The original delay and animation wait stacks hold the fuse without moving the cart. The automatic hold takes over when the waits finish. The replay checks the acknowledged cart states and a defender joining during the wait.

The [cart unlock fixture](../fixtures/behavior/payload-cart-unlock-v1.json) covers the authored lock switch and animation handoff. Standard Escort placements with zero unlock duration omit the locked clip. The prepared King's Row room checks the locked clip during the delay, the latch write and unlock clip on the timer boundary, retry from the acknowledged cart snapshot, the elapsed time given to a late viewer, and withdrawal after the animation wait.

The [cart settlement fixture](../fixtures/behavior/payload-cart-settlement-v1.json) checks the animation and latch from the mode's cart exit message. The prepared Escort replay crosses the terminal marker, checks the authored clip and its activation count, retries the first cart delta from the acknowledged baseline, and checks the elapsed offset for a late defender. The six standard Escort variants also check that a defending timeout withdraws the cart activation without starting the settlement animation.

The same fixture checks the body credit produced by the authored completion message. A normal room step across the terminal marker routes the cart's message to the tracked attacker's current body. The next receiver VM frame writes the points and description. An out-of-range attacker, a defender and an attacker added after settlement retain their prior values.

The [cart advance body fixture](../fixtures/behavior/payload-body-advance-v1.json) checks the message sent as the player rail command starts. The qualified attacker's body runs the mode's private wait on its next VM frame. A distant attacker, a defender and an attacker who arrives during the same continuous push keep their prior state.

The [hero picker variables fixture](../fixtures/behavior/hero-picker-variables-v1.json) compares owner deltas with Python's client writer. It checks the existing screen instance, the selector flags and an unchanged assembly input omitted from the frame. The prepared Hybrid replay also checks the locked cart's initial pose and the defender-only sign state on both Eichenwalde variants.

The prepared Hybrid replay follows one connection through the switch from offense to defense in Eichenwalde's last attacker spawn and back. It checks the seat acknowledgement, placement creation retry, and the original viewer flags. On both Eichenwalde variants, the room tick samples a live attacker and drives the cart through its placed waypoint. The sign VMs begin with no received section. The first checkpoint delivers the authored section to all three signs and leaves them visible. A separate matching input activates suppression, retries its reliable delta, and gives a late defender the current model state. The room message replay also checks the authored reset receiver. [Hybrid round fixture](../fixtures/behavior/hybrid-round-v1.json)

The Rust-only [Python profile import fixture](../fixtures/behavior/python-profile-import-v1.json) checks that the native account registry keeps numeric and string event greetings and legacy inventory after import. A second import preserves the updated Rust save.

The Rust-only `script-actions-v1.json` adds 15 historical assignment/branch cases pinned to `f763beb`. Both `orpheus-statescript` public workspace lanes run `script_init::tests::actions_contract::actions_preserve_the_pinned_synthetic_reference_contract`; it is not registered in the Python/Rust differential job. See the [action development guide](STATESCRIPT_DEVELOPMENT.md) for provenance, current module boundaries and the synthetic benchmark.

The Rust-only [runtime state fixture](../fixtures/behavior/script-runtime-state-metadata-v1.json) checks class-level plain fallback and instance-level client scope through the production loader and VM. Native coverage compares both wire views and preserves codec validation.

The Rust-only [inherited base factory fixture](../fixtures/behavior/script-inherited-base-factory-v1.json) checks the base lifecycle at two new graph placements in both tagged and legacy bundles. It also checks client-only exclusion and diagnostics for an unrelated unknown class.

The Rust-only fixtures for [parent-owned state](../fixtures/behavior/script-parent-owned-state-v1.json), [native direction](../fixtures/behavior/statescript-native-direction-v1.json), and [placement collection](../fixtures/behavior/script-tagged-placement-collection-v1.json) use synthetic graphs or host inputs. They cover child cleanup, pitched direction lookup, and ordered scene placement queries. The [parent-owned duration fixture](../fixtures/behavior/script-parent-owned-duration-v1.json) checks the authored timer and cancellation through the same lifecycle. The tests check unsupported operands and missing host data at the same entry points.

The [meter activity contract](../fixtures/behavior/script-meter-body-activity-v1.json) checks gain and deferred health awards across activity changes. The [owner activity contract](../fixtures/behavior/script-owner-room-activity-v1.json) exercises the native room and body factory at startup, death, and same-wire replacement.

The [synchronous owner halt contract](../fixtures/behavior/owner-synchronous-script-halt-v1.json) triggers a native script fault from defender and sighting messages. It checks room-side effect cleanup, retained health, generation-specific publication, and replacement of older queued health. Damage after the halt in the same room tick remains visible to the owner and observers. The owner can retire the script before the actor identity acknowledgement.

The Rust-only [player health presentation fixture](../fixtures/behavior/player-health-presentation-v1.json) checks that settled damage, healing, and death update the owner StateScript projection from the same health pools as the health component. It checks current and maximum HUD values through the production owner projection.

The [owner fault shield contract](../fixtures/behavior/owner-fault-temporary-shields-v1.json) covers stacked and depleted temporary grants during owner VM unload. The owner and observers receive explicit clears through the health component. A lost owner update retries the same record. Permanent pool IDs, maximums and current amounts survive the unload.

The [cumulative NPC health fixture](../fixtures/behavior/npc-cumulative-health-v1.json) changes separate shield slots in successive room ticks. The newer record carries the earlier slot's explicit clear, so replacing an unacknowledged record leaves the observer with the current pools.

The Rust-only [base action fixture](../fixtures/behavior/script-base-action-placement-v1.json) runs the same valid continuation at two original placements. It also checks malformed action markers and an invalid remote slot on an action.

The Rust-only [stat action fixture](../fixtures/behavior/script-stat-action-facts-v1.json) exercises relocated single-stat and list forms, the authored continuation, and the distinct owner and service availability checks. It rejects unavailable facts and unsupported field shapes.

The Rust-only [stat state fixture](../fixtures/behavior/script-stat-state-facts-v1.json) checks the lifetime of both validated stat selectors when the bound actor has no player stats record. It covers the distinct stat and combat host queries and rejects unknown stats context and malformed selectors.

The Rust-only [frame wait fixture](../fixtures/behavior/script-frame-wait-v1.json) checks the existing VM clock for literal waits at two original placements and in both server-running scopes. It covers zero duration and rejects malformed durations, rearm and remote bindings.

The Rust-only [class declaration fixture](../fixtures/behavior/script-authored-classes-v1.json) uses two invented graphs to check shared class behavior through the production loader and VM. It runs in both workspace lanes and needs no prepared runtime.

The Rust-only [local message fixture](../fixtures/behavior/script-local-message-v1.json) checks parameter capture, continuation, graph-order delivery and client-only scope through the production VM. It also checks that a malformed receiver binding leaves earlier outputs and the active receiver branch intact. It needs no prepared runtime.

The Rust-only [room message fixture](../fixtures/behavior/script-room-message-v1.json) checks typed admission and payload capture, explicit listener scope, and delivery in the recipient's next VM frame. Native room tests cover sender and target generation checks, shared request order, and next-frame delivery. Portable coverage validates the opt-in native numeric route and ordinary local handling.

The Rust-only [projected message topics fixture](../fixtures/behavior/script-projected-message-topics-v1.json) checks explicit client scope, loading conflicts, ordinary state entry and exit, and server dispatch exclusion. The native test compares owner and observer activation frames and removal deltas with the existing send codec.

The Rust-only [typed script delta fixture](../fixtures/behavior/script-typed-delta-v1.json) verifies that owner and observer deltas keep explicit booleans, nulls, and integers distinct even when the VM compares them as equal. The prepared Practice Range probe checks the critical flag, killer, loadout, and kill-feed pulse through the normal observer delta writer for both normal and critical bot deaths.

The Rust-only [room cue fixture](../fixtures/behavior/script-room-cue-v1.json) covers authored audience selection, actor and mode speakers, and host admission. It also checks that delayed health events skip replaced or departed listeners without dropping other recipients. Native coverage checks selected player generations, late listener death, and reliable notice admission.

The Rust-only [received damage audio fixture](../fixtures/behavior/received-damage-audio-v1.json) follows settled damage through the authored target filter, room routing, and reliable game frame. It verifies the victim connection, body replacement before reliable admission, and the decoded listener and line for a fresh hit.

The Rust-only [AI navigation fixture](../fixtures/behavior/ai-navigation-destination-v1.json) follows a walk request from the authored navigation group to its active child and verifies retirement on group exit. The synthetic wall check exercises both an authored walk and a patrol rejoin after an impulse. Both use the shared navigator, resolve contact around the obstacle, and publish movement input during the detour. A patrol retains its current waypoint or the spot where it was waiting before the impulse. The prepared Practice Range regression displaces a stock firing bot and checks return and input release on a clear route.

The [NPC contact fixture](../fixtures/behavior/npc-contact-after-input-v1.json) moves a player toward an NPC and compares the response to two snapshots within one room tick. The earlier capsule permits overlap. The NPC phase's refreshed capsule clips the sweep at the player's resolved position.

The Rust-only [confirmed headshot audio fixture](../fixtures/behavior/confirmed-headshot-audio-v1.json) loads a synthetic hurt-volume profile through the selected body template, then traces room hitscan, critical settlement, and decoded reliable delivery to the shooter. Its control rays cover a miss, body damage, and head contact with the weapon's critical multiplier disabled.

The Rust-only [mode cue retry fixture](../fixtures/behavior/mode-cue-retry-v1.json) follows three distinct room eliminations through an authored count and cue thresholds. Two opponents die in the same settlement frame. Nonlethal damage and damage to an already defeated body do not count. Only the selected peer receives the cues. The test decodes the mode speaker, listener, line, and reliable ordinal across the original send, retransmission, and next cue. Duplicate acknowledgements leave the retry count unchanged. The graph and cue identifiers are synthetic.

The Rust-only [timed elimination fixture](../fixtures/behavior/script-timed-elimination-cues-v1.json) exercises an authored opponent filter, count window, and cue thresholds through the production VM. It checks same-frame eliminations, expiry, stale and missing settlement frames, and ineligible damage. Its policy and assets are synthetic.

The restartable-wait VM regression checks message order immediately before, on, and after expiry. The room announcer regression checks that two kills on the deadline still select cues from the old streak, and that the following frame starts a fresh one.

The prepared client exclusion replay loads the graph's target tag filter through the configured cue switch. It settles three real room eliminations using two authored body definitions and checks that the tagged middle target neither announces nor advances the streak.

The room regression additionally retires a player body and reuses its wire ID inside the synthetic window. The replacement starts its own streak. A separate restartable Wait test checks the order of message actions, timer completion and re-entry at the exact deadline. Original-client elimination message timing still needs direct evidence.

The [actor voice fixture](../fixtures/behavior/player-voice-v1.json) covers first-playable stimulus selection, skin overrides, and line variation. The Rust stock bot case runs an authored criteria action through the existing room cue queue and checks team and free-for-all audiences.

The same actor voice fixture covers the equipped effect lookup and skin-specific line selection. A wheel pulse whose authored client branch resolves an equipped voice slot can submit its cue through the existing room queue. The equipped voice uses the room audience. Criteria voice keeps its existing team filter. A successfully queued reliable voice takes the place of that selection's client pulse. [Pinned equipped voice reference](https://github.com/leafall903/ORPHEUS/blob/cedec602/src/ow174/game/voicelines.py#L188-L217).

The [directed room message fixture](../fixtures/behavior/script-room-message-v1.json) also runs through two stock bot VMs. The room test checks typed bindings, delivery on the next receiver frame, isolation from ordinary entries, and a recipient who dies after a message was admitted.

The Rust-only [wheel selection fixture](../fixtures/behavior/wheel-selection-ingress-v1.json) covers typed client input, reliable ordering and retries, possession admission, and an actor replacement with the same wire ID. The prepared client probe checks parameter binding in both authored receivers at the current VM time. A selection bound to a future command still waits for that frame. An accepted spray report also reaches its authored listener at the current VM time.

The prepared replay selects the greeting, the healing callout, and the greeting again on the same body. The shared view tracker samples the greeting's explicit eye origin and horizontal heading after its authored wait. The parameterless healing notification reaches its local receiver and evaluates its friendly relation filter. Multiplayer delivery of that routed notification and original-client presentation still need verification.

The [wheel emote fixture](../fixtures/behavior/wheel-emote-presentation-v1.json) also supplies a byte-exact equipped-cosmetics update. The lobby snapshots the saved loadout for each hero. On possession, the controller receives four ordered spray slots and four ordered emote slots, with zeroes that clear unequipped slots and the reserved field omitted. The shared wheel graphs in the client map script package consume the selected action. Cosmetics delivery alone does not implement the server VM's emote animation or spray placement actions. [Pinned controller component reference](https://github.com/leafall903/ORPHEUS/blob/cedec602/src/ow174/game/match.py#L970-L984).

The three client wheel slot expressions read the ordered communication action tables and return zero-based indexes. They accept the single-item argument used by an authored child graph. An unmatched action returns -1. The equipped spray expression reads the selected slot from the current body loadout. An empty or invalid slot yields an empty asset, while an unavailable entity remains a diagnostic. [Pinned slot order and expression reference](https://github.com/leafall903/ORPHEUS/blob/cedec602/src/ow174/game/script/driver.py#L230-L232).

The wheel emote fixture also drives both original equipped-animation expressions with the selected slot. Spray unlock, emote alias and emote blend tree queries share the same owner and slot checks. A missing slot or empty animation literal resolves to the empty asset. The prepared wheel request with a synthetic equipped slot starts the authored emote graph. Tagged emotes and animation presentation need further work. The prepared replay also enters STU_06AB2ECE through the authored emote branch. It activates the local animation-mode state STU_58E77FC5. Its client enter and exit handlers (90CA80 and 90CDE0) set and clear an authored animation mode. The synthetic fixture checks that the owner receives the ordinary state activation and removal with an empty payload and that the observer stream omits the local state. The same fixture covers the cosmetic resource state STU_ABEDF4B8. Its readiness poll at D3FC40 dispatches the configured ready output. When that output has no links, the VM preserves the ordinary activation and removal with an empty codec for the owner and for observers with an authored remote slot. The prepared wheel test exercises the original unlinked shape from the shared resource graph. A connected ready output still needs the native resource completion signal.

The prepared emote replay also checks the pitch operand and the zero-width aim lock at nonzero captured yaw and pitch. Linked states with the same authored shape use the shared aim-lock calculation and remove their own claim on exit. For the self-targeted auxiliary state STU_D040C3EF, the native entry at 9AE1F0 exits early when the auxiliary service is absent and the exit at 9AB2D0 requires an acquired binding. The ordinary headless lifecycle preserves the state in both owner and observer snapshots. The prepared replay covers the activation and full snapshot encoding. [Python emote behavior reference](https://github.com/leafall903/ORPHEUS/commit/b0629adc3ff1516b1db646bd9fd22a8331d1ce53).

The replay advances through the authored quarter-second wait and acknowledges the self-targeted playback action in each body stream. A separate short-action test covers delivery and retry of that action layout. The prepared replay then submits the authored interruption message directly to the emote instance. The animation reevaluates its watched cancellation condition, retires the instance, and releases the aim claim. The parent action follows its continuation when the native script-category service is known absent. Movement-triggered cancellation and the category service's full resource cleanup remain separate gaps.

The [auxiliary-owner fixture](../fixtures/behavior/statescript-spatial-owner-absence-v1.json) covers the STU_06AB2ECE state lifecycle. Both client handlers (8E3B60 and 8E3CA0) check for the same auxiliary view owner before registering or unregistering a binding. With explicit owner absence, the VM follows the state's normal child and exit links without evaluating its local binding. A present or unknown owner remains unsupported.

The [index selector fixture](../fixtures/behavior/statescript-cycle-index-v1.json) exercises the shared client CycleIndex action. Handler 1B6C240 clamps the current index, advances in the configured direction, wraps through each candidate once, and writes the configured failure index on a miss. The predicate receives the candidate as an anonymous parameter scoped to that evaluation. The same action is used by ordinary weapon cycling and the emote weapon branch.

The [spray surface fixture](../fixtures/behavior/spray-surface-placement-v1.json) pins the static placement payload and the distinction between mover and spray geometry. The authored state uses its configured reach and the body's eye and aim to query the room collision scene with the spray category. The wire encoder projects point and angles for both owner and observer layouts. In the prepared VM replay, a hit uses the authored reach and the authored one-second cooldown blocks immediate repetition, reopens admission, and lets a subsequent miss clear the placement. The prepared replay also encodes and acknowledges the placement state in the owner and observer streams. The [wheel action fixture](../fixtures/behavior/wheel-base-actions-v1.json) verifies that the three classes with the inherited Action handler follow their output plugs in independently placed graphs. The [spray use report fixture](../fixtures/behavior/wheel-spray-use-report-v1.json) pins the typed client report envelope. The host validates the body generation and the named instance. It accepts a report for its current active placement or for the same unlock and instance start in an owner delta transmitted within the last two seconds of body simulation. Queued but unsent updates and observer updates never grant this grace period. The prepared replay clears the original placement with a miss and still delivers its delayed report to the authored listener. The attachment cases verify both the root and keyed forms against reference bytes. An attached hit carries its entity ID, local point and normal, and the original world-space direction. The prepared replay projects synthetic attached hits through both body streams. The map collision query still supplies static hits. Detecting a moving surface and obtaining its attachment pose remain open. [Pinned spray field reference](https://github.com/leafall903/ORPHEUS/blob/cedec602/src/ow174/game/script/spray_placement.py).

The [confirmed spray pose fixture](../fixtures/behavior/wheel-spray-pose-v1.json) pins command-frame association, including a fast turn before a reliable retry and a request without a command record. The native server retains the first wheel frame through reliable ordering, waits for admitted commands to reach the selected frame, and carries the view through immediate StateScript work. A bounded history stores the eye position (including posture and spring) and aim direction of each posed body command. A missing history entry uses the current view. The prepared wheel replay checks an authored spray against conflicting historical and current aim directions. [Original Python change by Aetheria-ona](https://github.com/leafall903/ORPHEUS/commit/0c6baf3c59767692f6e598916b41a915d06bf281).

The Rust-only [view tracker fixture](../fixtures/behavior/script-view-targets-v1.json) gives the same native field layout to two synthetic graph placements. It covers ordered output, periodic sampling, a successful empty result, and an unavailable room query. The owner projection writes the sampled list with the existing target codec and clears it on an empty sample. The observer projection respects the graph's authored visibility. The room test uses a frozen actor snapshot and synthetic sight profiles to check range, aperture, ranking, result limits, and occlusion by walls and actors.

The Rust-only [authored pairs fixture](../fixtures/behavior/script-authored-pairs-v1.json) exercises an asset-keyed table holding an expression-built parameter map. It checks ordered integer keys, typed display-text values, and rejection of malformed expression stacks. The prepared wheel probe checks that the selected action resolves to its own parameter row.

The Rust-only [action texture fixture](../fixtures/behavior/script-asset-texture-v1.json) checks that keys with the same low 16 bits resolve independently. It distinguishes an absent catalog, a missing action in a supplied catalog, and an invalid asset kind.

The Rust-only [health action fixture](../fixtures/behavior/script-health-change-v1.json) checks signed health request admission, continuation, and rejection diagnostics. Room tests cover player and bot settlement, stale body identity, and death and health updates.

The Rust-only [scripted training bot respawn fixture](../fixtures/behavior/training-bot-scripted-respawn-v1.json) checks the ordinary replacement deadline even when authored damage is processed before room combat starts. The [bot respawn delivery fixture](../fixtures/behavior/training-bot-respawn-delivery-v1.json) covers successive replacements behind delayed health or identity acknowledgements, while independent bots continue through their own delivery order.

The [respawn visibility fixture](../fixtures/behavior/respawn-weapon-visibility-v1.json) checks that create acknowledgement alone leaves a scripted replacement out of player weapon queries and hostile owner movement contacts. Each observer independently admits the replacement after its first script snapshot is acknowledged, including after loss and retry. The original client's rendered animation still needs a playtest.

The [owner actor contact fixture](../fixtures/behavior/owner-actor-contact-v1.json) checks full capsule separation against a delivered hostile body. The same movement trace crosses a delivered ally and receives a soft separation correction. An unacknowledged ally leaves the path unchanged. A player runtime with a movement projection receives frame-aligned owner corrections on every eligible send. A body without that projection can still receive corrections for a resolved contact or server-directed move.

The [blocked sweep correction fixture](../fixtures/behavior/owner-blocked-sweep-correction-v1.json) checks owner correction when a hostile capsule clips a scripted sweep and the resulting position rounds back to its starting coordinate. It exercises the outbound movement record with and without a body script.

The Rust-only [impulse window gap ACK fixture](../fixtures/behavior/owner-impulse-window-gap-ack-v1.json) pins the input ACK after a server-driven motion correction inside a still-open impulse window. Once the command stream gaps and every eligible pose has been sent, the ACK advances with the room tick instead of pinning at the last sent correction, which rewound the original client to a stale pose after consecutive Doomfist movement abilities (issue #217). In-flight protection stays with the delivery layer's arrival-tracked pending correction.

The [continuous movement stop fixture](../fixtures/behavior/owner-continuous-motion-stop-v1.json) faults the movement runtime after the first pose of a recovered batch. Subsequent poses release the continuous destination and speed override while retaining committed momentum and a queued external impulse.

The [owner stun input fixture](../fixtures/behavior/owner-stun-input-gate-v1.json) covers suppressed movement and action buttons in a recovered batch, owner corrections for blocked steering, and external impulses queued on either side of the stun. Releasing the stun does not replay the suppressed controls into subsequent missing poses.

The [late join observer fixture](../fixtures/behavior/late-join-observer-create-v1.json) boots a new observer after the existing body's spawn event has been consumed. The observer receives the current transform and health once, then receives subsequent poses and admits the body to contact queries after acknowledging its creation.

The [late join deployable fixture](../fixtures/behavior/late-join-deployables-v1.json) joins a room with an existing pet and impact deployable after their original creates were consumed. It checks that current transforms and health survive the join, health waits for create acknowledgement, and retirement reaches the same observer.

The Rust-only [stock bot script isolation fixture](../fixtures/behavior/stock-bot-script-isolation-v1.json) checks that a zeroed owner selector is valid and that an unsupported public selector suspends only the affected bot's script projection. Both physical bots remain in the room. The [mode presentation variables fixture](../fixtures/behavior/mode-presentation-variables-v1.json) checks mode selection and preservation of typed values in the mode bootstrap.

The prepared Practice Range return probe applies a room impulse and steps the real map collision and stock body VM. It verifies that the bot actually moves away, requests a return, and settles near its starting position before ending that request.

The Rust-only [combat ray geometry fixture](../fixtures/behavior/map-combat-ray-geometry-v1.json) compares a closed movement proxy with detailed geometry that has an opening. Hitscan and narrow projectiles pass through the opening. Wide projectiles and shots aimed at solid bars still collide. The layered case includes a solid mover face and a separate weapon mesh with a gap. Hitscan and projectile sweeps share the category declared in the expanded cache, while the mover probe still hits the solid face.

The same fixture supplies separate movement and expanded-ray model indexes. Runtime generation classifies the authored static roots of client placements by their shape categories and records a shared placement ordinal before filtering. The prepared Kanezaka Deathmatch regression checks a ray-only breakable, the movement view, and the placement's authored fracture bit.

The Rust-only [combat hurt volumes fixture](../fixtures/behavior/combat-hurt-volumes-v1.json) checks head and body classification, lateral contact, open space, and wall occlusion. Hitscan and projectiles use the same combat shape. Projectile direct hits carry the head result into damage settlement when the hit definition supplies a critical multiplier above one. Bodies without an optional hurt profile keep the compatibility proxy.

The hitscan contact, projectile falloff and glancing blast tests verify the geometry kept with the settled damage. Direct contacts carry the point and incoming direction from the collision query. Blast damage carries the explosion origin.

The Rust-only [NPC weapon targeting fixture](../fixtures/behavior/npc-projectile-targeting-v1.json) checks that both NPC hitscan and flight use the live room's body-specific combat volumes. It covers an exposed head above the movement capsule, empty space, and same-team admission in team and free-for-all modes. The firing body's own contact is excluded in both modes.

The Rust-only [projectile self-splash fixture](../fixtures/behavior/projectile-self-splash-v1.json) covers the authored scale, visibility checks, and absent configuration. The owner can take splash without blocking their own projectile. A room regression covers health and death feedback.

The Rust-only [combat knockback fixture](../fixtures/behavior/combat-knockback-v1.json) exercises authored ring order, an exclusive outer radius, and the horizontal and upward channels independently of damage. Companion tests cover the authored self-impulse switch and scale, occluded and zero-damage self impulses, a stationary bot's movement, and owner correction with and without an active script. The remaining ring field and original-client movement are still unverified.

The prepared knockback probe evaluates the stock Helix and Particle Cannon profiles with the active mode's actor rules. Some projectile coefficients reference mode rules instead of storing literal values. A pack missing those rules can resolve the coefficients to zero. Use the [mode and actor rules preparation guide](STATESCRIPT_DEVELOPMENT.md#set-mode-and-actor-rules) when preparing the local graph data. The profile probe exercises expression evaluation independently of stock body admission and client movement.

The Rust-only [contact combat fixture](../fixtures/behavior/script-contact-combat-v1.json) runs a linked target volume and damage state at two synthetic graph placements. It checks one settlement per activation and confirms that the same force ring evaluator used by projectiles can reject an impulse without suppressing damage. The room regression checks teammate exclusion, static occlusion, and generation-bound damage and impulse admission. The prepared quick-melee regression checks two hits on the same target, a miss after moving that target out of range, and a hit notice carrying the original StateScript contact frame for each hit. The [grounded NPC impulse fixture](../fixtures/behavior/bot-grounded-impulse-v1.json) verifies bounded motion on each of two separate impulses even when ground friction leaves zero velocity at the end of each tick. Its overlap case checks that a vertical impulse can separate two overlapping capsules without adding lateral momentum on the following tick.

The Rust-only [projectile delivery fixture](../fixtures/behavior/projectile-alias-release-v1.json) covers staggered acknowledgments for two predictions of one shot. A confirmed prediction is released when the authoritative impact is due. An introduction still in flight can create another confirmation after the original release. Its own acknowledgment permits retirement without repeating the original release. A lost introduction admits no alias. The [projectile expiry fixture](../fixtures/behavior/projectile-expiry-v1.json) drives the authored gravity and detonation switch through the production parser. It checks additive gravity, conditional disable, distance-limited flight, occlusion, and single retirement. Range and lifetime have independent budgets. The final sweep runs only as far as the remaining distance permits. The [direct-hit falloff fixture](../fixtures/behavior/projectile-direct-falloff-v1.json) uses the same accumulated distance across ticks and checks both ends of the curve, the interpolation, and base damage with an incomplete curve. [Pinned sweep reference](https://github.com/leafall903/ORPHEUS/blob/a9096f5d5d5ef0d5fe5b48660d9737d26a2029f5/src/ow174/game/combat.py#L9028-L9049).

The [direct weapon cone fixture](../fixtures/behavior/direct-weapon-cone-v1.json) compares synthetic round directions against the pinned Python reference. The seed uses the wire body, instance, raw state slot, activation and round ordinal. The VM regression checks normalized spread at the due time of each round. The prepared Cassidy test reads the actual alternate-fire graph through the owner runtime and checks the cone and the near, middle and far values of the damage curve. [Python reference by leafall903](https://github.com/leafall903/ORPHEUS/blob/9ed63eed1dc5f82f333bd227a5e97b252f91ca8a/src/ow174/game/weapon_spread.py).

The [observed projectile delivery fixture](../fixtures/behavior/observed-projectile-delivery-v1.json) follows a two-projectile volley through ordered creation, an acknowledged source snapshot and a launch retry. With the launch acknowledged, the second projectile completes first, so the observer retires it independently and retries only its lost destroy. A loss report after the flight would have ended still retries the exact launch while its source is live. The entities remain available through the delivery grace period, then both retire if the launch is still unacknowledged. A projectile whose source retired keeps its existing visual flight deadline. The prepared encrypted replay checks that a viewer receives launches from both teams after their source baselines. Original-client firing animation still needs playtesting.

The direct projectile launch regression checks that an NPC resolves the authored vertical bias through its shot context and passes the resulting normalized heading to the room sweep. Player and NPC direct launches share the same bias evaluator. An absent input preserves the base heading. An expression error prevents launch.

The Rust-only [posed projectile aim fixture](../fixtures/behavior/projectile-posed-aim-v1.json) runs a single predicted shot through the owner VM with absent aim or either of two literal direct-launch slots. It checks that the supported configurations use the sampled command direction. Unresolved aim channels and spread configs do not fall back to a straight flight. This follows the [pinned Python command-aim path](https://github.com/leafall903/ORPHEUS/blob/a9096f5d5d5ef0d5fe5b48660d9737d26a2029f5/src/ow174/game/combat.py#L6699-L6710). The contract covers server launch direction. Native muzzle and additional aim-channel semantics remain open.

The prepared encrypted ground-shot regression applies the same assertions to the stock Helix and Particle Cannon shots. It follows a confirmed projectile ID through impact retirement, reads all owner health pools from the update, and checks a movement correction in the first eight commands after impact. Room snapshots confirm upward motion. The test does not run the original client.

The Rust-only [creator body fixture](../fixtures/behavior/statescript-creator-body-v1.json) checks the default creator relation on a typed entity operand. It distinguishes explicit absence from an unavailable relation and rejects other relation modes and invalid entity references. The expression passes the selected entity to the host for authoritative lookup. [Pinned source relation reference](https://github.com/leafall903/ORPHEUS/blob/a9096f5d5d5ef0d5fe5b48660d9737d26a2029f5/src/ow174/game/ball_mines.py#L190-L197).

The [player pellet ring fixture](../fixtures/behavior/player-pellet-rings-v1.json) drives one body VM shot through the same concentric-ring parser used by NPC weapons. It checks the individual ray count, cone, shot frame, direct damage and rejection of a count inconsistent with the authored rings. The prepared Reaper replay exercises the retail 20-pellet primary volley.

The [direct cone fixture](../fixtures/behavior/direct-weapon-cone-v1.json) checks the first two pellet directions bit for bit across four shot ordinals and spread values. The uniform launch uses the authored state slot and a separate seed offset for each pellet. A synthetic body VM test checks that both rays come from the same shot report and carry independent damage and directions. [Python spread reference](https://github.com/leafall903/ORPHEUS/blob/9ed63eed1dc5f82f333bd227a5e97b252f91ca8a/src/ow174/game/weapon_spread.py).

The [alternate-fire falloff fixture](../fixtures/behavior/cassidy-fan-falloff-v1.json) settles all six authored Cassidy rounds against a fresh 200 HP target through the room hitscan path. The replay translates each ray onto the torso at the requested contact distance while retaining its direction. This isolates falloff from the chance of missing due to spread. The burst consumes 200 HP at 15 and 20 m and leaves 5 HP at 30 m and 110 HP at 40 and 55 m. No production damage values were changed.

The [glancing wall fixture](../fixtures/behavior/projectile-glancing-wall-v1.json) sweeps a projectile against both sides of a synthetic triangle. The real map query supplies the surface normal for blast visibility. The exposed target receives damage and impulse, and the wall blocks both for the far target. The collision point still determines range and falloff. [Pinned blast visibility reference](https://github.com/leafall903/ORPHEUS/blob/a9096f5d5d5ef0d5fe5b48660d9737d26a2029f5/src/ow174/game/combat.py#L9212-L9220).

The Rust-only [terrain hull fixture](../fixtures/behavior/projectile-terrain-hull-v1.json) routes an authored projectile radius through the room's movement contact world. Contact occurs in the first tick for the sphere and in the second tick with the radius absent. Splash still uses a point ray and reaches only the exposed target. Actor hit radius remains independent. Rooms without contact geometry retain the centreline ray. [Pinned reference sweep](https://github.com/leafall903/ORPHEUS/blob/a9096f5d5d5ef0d5fe5b48660d9737d26a2029f5/src/ow174/game/junkrat_projectile.py#L79-L105).

The Rust-only [terrain rebound fixture](../fixtures/behavior/projectile-terrain-rebound-v1.json) evaluates the authored enable expression, count, and normal and tangential velocity coefficients. It sweeps two synthetic walls through the map index and checks that a nearer actor wins, that the remainder of the tick continues after a rebound, and that rebound travel counts toward the same range limit. A rebound does not terminate the projectile. Missing count or normal restitution retain the existing terminal-contact behavior until their native defaults are established. Native collision hulls, additional surface response fields, and original-client rendering remain open. [Pinned terrain response reference](https://github.com/leafall903/ORPHEUS/blob/a9096f5d5d5ef0d5fe5b48660d9737d26a2029f5/src/ow174/game/junkrat_projectile.py#L91-L137).

The Rust-only [impact-spawn fixture](../fixtures/behavior/projectile-impact-spawn-v1.json) reads the landed entity definition and optional graph from the volley. It moves the existing canister and field configuration to another graph and a different player body. The legacy projection handles its declared resources. A separately attached actor graph remains outside that projection. [Pinned impact-spawn reference](https://github.com/leafall903/ORPHEUS/blob/a9096f5d5d5ef0d5fe5b48660d9737d26a2029f5/src/ow174/game/steel_trap.py#L49-L57).

The impact-spawn fixture checks the landed projectile create on both teams and the health sent to a player who joins after damage. In the prepared client Minefield test the caster receives 15 airborne entities, launch events naming all 15, their retirement, and 15 separate landed creates with armed snapshots. A second observer joins after arming and recovers all 15 after losing a create packet. The original client's model and effects still need visual verification. [Prepared Minefield test](../rust/src/game_service/tests/same_schedule/minefield.rs) · [Python mine delivery](https://github.com/leafall903/ORPHEUS/blob/cedec602c41ee14f158ea9fdd9f16d60e4f51f3d/src/ow174/game/projectiles.py#L687-L720).

The landed projectile's component bindings and connected graph nodes supply its health, arming wait, lifetime, two target radii, damage and impulse rings. The Practice Range check observes 50 health, 130 damage, two 1.5 m ranges and an impulse of `[5, 5, 0]` for a target along +X inside the ring. A separate synthetic projectile has unequal trigger and damage ranges. The server uses its deterministic component random stream for the authored lifetime expression. The landed contact orientation, collision shape and complete target-filter behavior still need independent evidence.

The Rust-only [unposed owner volley fixture](../fixtures/behavior/owner-unposed-volley-v1.json) checks that a due round with no pose is skipped at its authored time and a later posed round in the same volley still fires and spends ammunition.

The Rust-only [staged nameplate fixture](../fixtures/behavior/npc-nameplate-staged-admission-v1.json) checks admission after the mode and bot body acknowledgments and exact retries. A settled bot death drops an unsent introduction or removes the acknowledged nameplate subtree in the next observer delta. The parent and its remaining states stay available to the death presentation.

The Rust-only [combat feedback fixture](../fixtures/behavior/combat-feedback-owner-body-v1.json) checks reliable hit and elimination admission after shooter possession, replacement of the shooter before acknowledgment, and independent target health delivery.

The Rust-only [gameplay defaults fixture](../fixtures/behavior/profile-gameplay-defaults-v1.json) checks login settings with an unsaved, null, or explicitly saved gameplay block. The shared profile fixture continues to exercise the pinned Python baseline.

The Rust-only [NPC script packet fixture](../fixtures/behavior/npc-script-packet-isolation-v1.json) checks that a peer sends reliable messages and NPC script chunks separately, retries a lost chunk, and retains its pending turn after a transport error. Other scene-script chunks can still share a datagram with reliable messages. The scheduling rule follows the [Python implementation and client observation](https://github.com/leafall903/ORPHEUS/commit/858e54dfa43e0e19abd59b07efa548b8270038f0).

The Rust-only [ordinary health pool placement fixture](../fixtures/behavior/script-base-health-pool-placement-v1.json) exercises the same health pool shape at two positions through the VM and Vitals. It covers registration, remaining health on exit, cleanup, and rejection of an unsupported shape.

The Rust-only [health query target fixture](../fixtures/behavior/script-health-target-v1.json) checks current and maximum queries for ordinary health and selected pools. An unbound target yields zero without a host read, including an integer-zero reset in a direct target slot. Missing or malformed operands and bound targets with unavailable vitals retain their diagnostics.
[Pinned selected-pool reference](https://github.com/leafall903/ORPHEUS/blob/c73e5a499ec73d499c97eaae46357af30c9e4b39/src/ow174/game/script/scene.py#L2714-L2724), [pinned ordinary reference](https://github.com/leafall903/ORPHEUS/blob/c73e5a499ec73d499c97eaae46357af30c9e4b39/src/ow174/game/script/scene.py#L2778-L2793)

The Rust-only [button lock fixture](../fixtures/behavior/script-button-lock-v1.json) exercises scoped input suppression and release through the production VM. The native room integration also starts a timed lock through a directed message.

The Rust-only [movement scale fixture](../fixtures/behavior/script-movement-scale-v1.json) checks overlapping movement modifiers, timing and cleanup through the production VM. Native room coverage checks when a message-triggered modifier enters and exits the receiver's movement timeline.

The [horizontal cap fixture](../fixtures/behavior/flashbang-horizontal-cap-v1.json) covers the one-row selector, integer and floating bounds, and unrelated graph placements. Native tests verify that admitted effects are queued for the next movement frame.

The [vertical impulse fixture](../fixtures/behavior/script-vertical-velocity-impulse-v1.json) covers an ordered vertical reset followed by a world-space velocity addition. The VM admits the complete edit before following its continuation. The native mover consumes it at the next pose, lets positive lift leave supported ground, and runs ordinary collision and gravity. The authored row shape was checked against the project's Python reference at `b0e0f09f`.

The [degree trigonometry fixture](../fixtures/behavior/script-degree-trigonometry-v1.json) covers single-precision results, null coercion and vector composition through the expression evaluator. A companion test checks empty stacks and infinite operands. The operator meanings come from the project's Python evaluator at `b0e0f09f`.

The Rust-only [movement edge fixture](../fixtures/behavior/script-movement-edges-v1.json) checks flag writes before takeoff and landing, landing before a renewed takeoff, and event deduplication when the VM samples a retained pose. A renewed takeoff in the air requires a new source movement frame. Unknown movement samples retain a diagnostic.

The Rust-only [stack claim fixture](../fixtures/behavior/script-stack-claim-v1.json) checks priority, ties, scope, dependent values and release through the production VM. The native room regression combines stack admission with a tag filter and verifies the lifetime of the input and movement effects.

The [hardpoint membership fixture](../fixtures/behavior/statescript-hardpoint-membership-v1.json) checks a true or false model fact, an unavailable model, and malformed operands through the StateScript condition. The [owner model fixture](../fixtures/behavior/owner-model-hardpoints-v1.json) checks the same condition on queued selection and skin replacement through the native owner factory. An unavailable model leaves the preceding body and runtime active.

The [tagged target pair fixture](../fixtures/behavior/script-tagged-target-pair-v1.json) exercises literal include and exclude tags, output ordering, and a missing scene query at a synthetic placement.

The paired required-tag case in the [placement collection fixture](../fixtures/behavior/script-tagged-placement-collection-v1.json) runs an active selector through primary and required tag changes. It checks the ordered intersection, null inputs, an available empty inventory, and preservation of the previous result when an inventory query is unavailable.

The [room spawn placement tags fixture](../fixtures/behavior/room-spawn-placement-tags-v1.json) checks that the room host exposes tagged spawn markers admitted by the selected mode. Collection queries return stable placement identities, while the area query continues to return its original targets. A prepared-room test runs the authored respawn selector with the original client tags in Control and Escort. Live respawn and client acceptance are tracked separately.

The [tagged placement radius fixture](../fixtures/behavior/statescript-tagged-placement-radius-v1.json) checks an owner-centred radius query against the static room index, including the boundary and an empty result. The isolated subscription test checks the point's publication source, recipient, lock input, and withdrawal. The normal room test advances Hanamura and King's Row into setup, checks the selected outline VM and its source point, then verifies placement acknowledgement, first frame retry, late join, and withdrawal when battle starts. Original-client rendering is pending.

Timed capture rooms bind each outline presenter from the outline placement's own script attachments. The [timed objective fixture](../fixtures/behavior/timed-objective-registration-v1.json) identifies the provider subscription and lock field used by the prepared room checks. These checks cover rejection of a mismatched attachment, the acknowledged outline frame at setup, and the new point's outline after a switch or late join.

The [timed body phase fixture](../fixtures/behavior/timed-body-phase-v1.json) covers the mode publication and the private body subscription in Escort, Hybrid, and Assault. Waiting, initial preparation, and battle each have an authored provider. The original section guard controls the preparation branch. Assembly and results withdraw the provider. The prepared room checks cover both teams, a body created during battle, and the reliable mode baseline, delta, retry, and late join.

The same fixture checks the final result's separate authored publication at timeout. Both teams and a body created in the result phase bind the same mode source. The mode stream carries the active result state for each team's retry and for a late full frame. In these rooms the result parameter reads the VM's unset instance input.

The [Control respawn candidate contract](../fixtures/behavior/control-spawn-candidates-v1.json) checks the mode's shared two-team result in a prepared Control room. It covers the placement acknowledgement barrier, submap rotation, reliable retry, and the current baseline for a late spectator.

The [timed respawn candidate contract](../fixtures/behavior/timed-respawn-candidates-v1.json) checks the shared two-team output in prepared Assault, Escort, and Hybrid rooms. It covers the authored ordered tag intersection, placement acknowledgement before the initial and updated lists, reliable retry, and a late spectator's current list.

The same contract exercises ordinary deaths after an objective change. At the existing respawn deadline, the room asks its mode VM to select a placement for the dead player's controller. The replacement pose must match a current marker for that team. Where the pose identifies a single marker, two same-slot requests per team must use different markers within the recent-spawn window. The body lifecycle retires the corpse once and preserves the existing deadline. Prepared Playtest and original-client acceptance for the death path are pending.

The [directed spawn selection contract](../fixtures/behavior/statescript-directed-spawn-selection-v1.json) gives the authored selector synthetic placement lists and interleaves requests for both teams. The subgraph must return one reply to each requested controller, preserve the transition parameter, and choose distinct placements per team within the authored history window.

The [voice projection fixture](../fixtures/behavior/statescript-voice-empty-projection-v1.json) checks lifecycle, owner and observer projection, and rejection of missing host facts or an incompatible codec.

The [linked state fixture](../fixtures/behavior/script-linked-state-lifecycle-v1.json)
covers cross-instance link order, server-only entries, retirement, and invalid types. The animation blend-tree state STU_A875CA49 uses the same registry writer and reader (1B72A80 and 1B71D80). The Rust VM follows its authored subgraph and publishes the typed state link with its own class registry. The fixture exercises overlapping states with different blend levels, then checks relinking after state and graph retirement. The prepared wheel replay checks the equipped blend-tree variable and the authored animation branch output.
The [static model protection fixture](../fixtures/behavior/script-static-model-protection-v1.json)
covers authored slot validation, host admission, and restoration after the last state retires.
The [self shield recharge fixture](../fixtures/behavior/script-self-shield-recharge-v1.json)
covers field-based admission, ticking, rate changes, and retirement.
The [named shield fixture](../fixtures/behavior/script-named-shield-v1.json)
exercises the owner query, lifecycle cleanup, exhaustion of a played
grant and periodic decay with a changing authored rate. Native Vitals
and charge tests compare pool-row aggregation and distinguish decay
from damage that contributes a named-pool loss.

The [shared shield fixture](../fixtures/behavior/script-shared-named-shield-v1.json)
checks overlapping nonstacking registrations through the VM and native
Vitals. Both holders see one balance. The first exit keeps the remaining
amount, and the last exit clears the shield slot.

The [immediate self-damage fixture](../fixtures/behavior/script-immediate-self-damage-v1.json)
checks admission at invented positions, native integer rounding, one-shot
execution, the different death rules, and rejection of unreviewed modifiers.
The [mode entity fixture](../fixtures/behavior/script-mode-entity-query-v1.json)
covers available, absent, and unknown mode script context through the owner VM.

The Rust-only [server root allocation fixture](../fixtures/behavior/script-server-root-ids-v1.json) checks root identity, installation order and exhaustion at the boundary of the public and private ranges. Native projection coverage compares owner and observer wire bytes with an active private meter and a public child.

The Rust-only [authored resource meter fixture](../fixtures/behavior/script-authored-meter-v1.json) checks body-specific settings on one shared graph. It exercises settled health events, affiliation filtering, passive gains and saturation in the production loader and VM. The [authored charge route](../fixtures/behavior/script-authored-charge-route-v1.json) checks private mount validation, deferred health events, and owner and observer projection.

The Rust-only charge compatibility contract covers an opt-in mode list,
an ordinary damage receiver mounted as a public root or an existing
native child, an optional ability inhibit, and rejection of conflicting
authored charge configuration. Integration validation is pending.
[Synthetic charge compatibility fixture](../fixtures/behavior/script-charge-compatibility-v1.json)

The Rust-only [local health outcomes fixture](../fixtures/behavior/script-local-health-outcomes-v1.json) checks actual damage from AI callbacks and capped field healing. The field queues settled bot and ally health for room delivery. A pulse that heals nothing leaves any existing update pending, and a replaced player body drops updates addressed to its old generation.
The Rust-only [directed charge sender fixture](../fixtures/behavior/script-directed-charge-sender-v1.json) checks that both supported server-only target operands use the same finite numeric delivery route and bind on the receiver's next VM frame.

The [settled bonus fixture](../fixtures/behavior/script-settled-bonus-v1.json) follows actual room healing through a configured directed numeric message and an authored recipient meter. It checks frame order, recipients, capping, same-wire replacement on both sides of request admission, a stale reply to an already replaced source, and awards from fresh events after replacement.

The Rust-only [host health event fixture](../fixtures/behavior/script-host-health-events-v1.json) checks authenticated delivery through the ordinary VM event timeline, typed receipt parameters, and separation from script-sent messages. It distinguishes ordered hit tags, actual named shield losses, explicitly empty lists, and clearing either binding when data is unavailable. The same contract tests the immediate compatibility damage message alongside ordinary messages on the same VM clock. The [settled hit fixture](../fixtures/behavior/script-settled-hit-tags-v1.json) exercises native player and bot impact settlement and the captured tag list. It also checks which target facts survive settlement and how the room handles source and target replacement. Portable coverage checks native queries and direct `EntityMatches` filters with the original target's tags, affiliation and liveness. Native coverage checks delivery after target retirement and distinguishes team modes, free-for-all and unavailable room state. The portable relay cases compare typed source and target parameters, numeric aliases, and independent same-frame messages after replacement. The native tests also capture the targets of healing and damage without impact metadata when the source is a distinct room body. They check capped amounts, unavailable hit tags and source delivery after a scripted death. Named shield coverage compares the actual loss from a weapon impact, the remainder drained by direct damage, an absent list on healing, and a known empty list on ordinary damage.

The Rust-only [mode ruleset fixture](../fixtures/behavior/script-mode-rulesets-v1.json) checks mode isolation, actor overrides, typed values, and explicit null results through the production StateScript loader. The same fixture covers the separate engine settings table, including an omitted table, an empty table, and an absent key. The owner host reads these values through its bound mode.

The Rust-only [radial health fixture](../fixtures/behavior/script-radial-health-v1.json) checks the shared spatial filters, distance falloff, and action continuation. Native room tests cover atomic batch admission and generation checks.

The Rust-only [interval and health fixture](../fixtures/behavior/script-interval-health-v1.json) composes the authored interval and health action. It exercises scheduling, skipped frames, live operands, cancellation and reactivation through the component VM.

The [elapsed wait fixture](../fixtures/behavior/script-elapsed-wait-v1.json) covers duration changes, optional restart, abort and restart, and rejected operands. The [cinematic boundary fixture](../fixtures/behavior/script-cinematic-boundary-v1.json) checks the entry and release frame in owner and observer payloads at a synthetic placement.

The Rust-only [target child fixture](../fixtures/behavior/script-target-children-v1.json) checks target ordering, duplicate removal, child reuse, invalid and unavailable samples, and cleanup on target removal, abort and teardown. A fatal work-budget case also checks that a halted component releases the child's host effect once and discards an already-due timer. The room-actor cases exercise replacement under the same entity ID, cancellation of due timers and queued messages, and recovery after an unavailable identity.

The Rust-only [entity spatial fixture](../fixtures/behavior/statescript-entity-spatial-v1.json) checks authored position and direction reads at two host snapshots. An in-memory VM test also exercises these operands through the ordinary component message queue.

The Rust-only [bound body angle fixture](../fixtures/behavior/script-bound-body-angle-v1.json) checks owner and NPC host reads across modes using the same packed pose samples. It distinguishes an unbound target, an unavailable foreign body, and an out-of-range angle.

The Rust-only [room actor pose fixture](../fixtures/behavior/script-room-actor-pose-v1.json) checks frozen movement, aim, and eye anchors across movement, retirement, death, and generation changes. It also covers the scoped view installed on consecutive replacements in the same room frame.

The [native eye position fixture](../fixtures/behavior/statescript-native-eye-position-v1.json) checks a finite anchor read and unavailable-host diagnostics. The [pose demand fixture](../fixtures/behavior/script-native-pose-demand-v1.json) checks when the loader requests room poses for native expressions.

The Rust-only [owner startup spatial fixture](../fixtures/behavior/script-owner-startup-spatial-v1.json) checks a one-shot query through scene admission before body publication. It covers unavailable context, an available empty room, and another actor's frozen pose with a separate owner command clock.

The Rust-only [owner replacement fixture](../fixtures/behavior/owner-admission-transaction-v1.json) drives the room input queue through a factory error, an invalid runtime identity, an initial snapshot packing error, an observer-only link error, and a successful retry. The observer-only candidate has a valid owner baseline that fits the datagram. The fixture checks the current body and script, controller counters, replication records, and room events while input continues.

The Rust-only [owner fault hitscan fixture](../fixtures/behavior/owner-script-fault-hitscan-v1.json) compares split and batched input across a VM fault and queued replacement. Only completed hitscan steps reach room settlement. The [owner fault vitals fixture](../fixtures/behavior/owner-script-fault-vitals-v1.json) checks cumulative health updates, later healing and death, and body identity after script retirement. Bodies without modeled vitals still leave health queries unavailable.

The Rust-only [hitscan order fixture](../fixtures/behavior/owner-hitscan-before-switch-v1.json) checks that an acknowledged shot settles once before a queued hero or skin replacement, under split and shared input budgets. The [owner death notice fixture](../fixtures/behavior/owner-death-notice-v1.json) checks that a waiting notice stays with the victim generation and that a current death can still enter the reliable queue after mode UI readiness. The room regression uses the shipped respawn rule and verifies a fresh body with full health at the original spawn point. The player delivery regression verifies that dead bodies ignore movement input while still consuming commands.

The Rust-only [Practice Range selection fixture](../fixtures/behavior/practice-owner-selector-v1.json) starts two distinct catalog definitions through the ordinary scene selector and checks their graph roots. It distinguishes an invalid authored definition from an identity absent from the selector.

The Rust-only [Practice Range owner content fixture](../fixtures/behavior/practice-owner-content-v1.json) covers a scene with no owner script inputs. It also verifies explicit startup errors for a partial catalog, including misplaced and malformed owner body declarations.

The Rust-only [reentrant button lock fixture](../fixtures/behavior/script-reentrant-button-lock-v1.json) has a press callback acquire a lock on its own button. The queued lock can take effect before the next branch runs. The nested release leaves the locked listener up and discards its superseded down branch. A same-frame input pulse still runs both branches in sequence when no lock applies.

The Rust-only [buffered button readiness fixture](../fixtures/behavior/script-buffered-button-readiness-v1.json) starts a dormant input listener within its authored buffer. The press can queue a readiness change in time for the down branch to see it. The same queue lets an input lock invalidate that branch.

The Rust-only [clock-driven readiness fixture](../fixtures/behavior/script-clock-driven-readiness-v1.json) checks a BooleanSwitch reading a linked countdown. The ready branch runs when the clock brings the value to zero, even in the absence of an authored variable write.

The Rust-only [static map explosion fixture](../fixtures/behavior/script-static-map-explosion-v1.json) checks the native state lifecycle in a host that confirms the absence of dynamic map rigid bodies. It covers relocated states, authored transitions and unsupported contexts through the production VM.

The [local combat accumulator fixture](../fixtures/behavior/script-local-combat-accumulator-v1.json) checks that the VM keeps the state lifecycle and skips tick operands when the host confirms the context is absent. Available and unknown contexts remain diagnostic.

The Rust-only [player host facts fixture](../fixtures/behavior/script-player-host-facts-v1.json) checks known body and controller presence, unknown entities, the team slot assigned at spawn, and membership counts from the admitted player roster.

The Rust-only [owned entity count fixture](../fixtures/behavior/statescript-owned-entity-count-v1.json) distinguishes an explicitly unbound owner, an unavailable ownership registry, and a known count. The native startup regression uses the production human owner selector and verifies the assignment completes without an AI controller.

The Rust-only [radius query fixture](../fixtures/behavior/statescript-entities-in-radius-v1.json) checks the inclusive boundary, sorting, deduplication, and optional team, directional, and static visibility filtering. Room coverage checks shared per-frame samples in team and free-for-all modes.

The Rust-only [local command fixture](../fixtures/behavior/statescript-local-command-v1.json) checks that a known missing process-local input remains absent across remote owner commands. Unknown host context and malformed operands still yield diagnostics.

The Rust-only [segment query fixture](../fixtures/behavior/statescript-segment-clear-v1.json) checks endpoint validation, evaluation order, work limits, and the distinction between a blocked segment and unavailable geometry.

The Rust-only [static ray fixture](../fixtures/behavior/statescript-ray-cast-v1.json) checks geometry query order and budget, direction normalization, and distinct results for a hit, a miss, and unavailable geometry. Native room coverage uses the existing scene collision query for endpoint hits and bounded traversal.

The Rust-only [actor ray fixture](../fixtures/behavior/statescript-entity-ray-cast-v1.json) checks team and tag selection, stable candidate IDs, budget exhaustion, a zero-distance hit, and unavailable geometry. Native room tests exercise frozen capsules and static occlusion. The Inspector rows verify room and VM frames, source node, actor and wall outcomes, and a temporary outage during held targeting.

The [capsule entry surface fixture](../fixtures/behavior/actor-capsule-entry-surface-v1.json) checks side and cap normals, contained starts, bounded misses and exact endpoint hits. The room actor query carries the selected contact normal from that kernel. The existing expression contract still returns entity, distance and point.

The Rust-only observation sample contract checks repeated successful values,
unavailable geometry, known misses, failure callbacks, and retirement before
callback dispatch.
[Synthetic observation sample fixture](../fixtures/behavior/statescript-observation-sample-v1.json)

The deferred facing cases check that two rays can share one output while
each queued claim initializes from its own sample. They cover direct and
forwarded action links, ordinary reads after the callback, and
cancellation of starts by the source activation or destination state.

The Rust-only held input lifecycle contract verifies automatic listener
registration, branch ownership, and cancellation of sibling restarts
queued during release. It also covers late entry, lock release, owner death
during a timer-only update, and early press ownership after a binding
change. Native room coverage exercises both listener forms with the same
actor ray, movement scope, owner projection and body replacement scenario.
[Synthetic logical input fixture](../fixtures/behavior/script-logical-input-owner-lifecycle-v1.json)

The Rust-only owner instance visibility contract verifies owner and observer
wire frames, resolved stack claims, and child instances.
[Synthetic instance visibility fixture](../fixtures/behavior/script-owner-instance-visibility-v1.json)

The Rust-only [facing claim fixture](../fixtures/behavior/statescript-facing-claim-v1.json) checks live direction updates, exact claim release on finish or abort, and teardown after a VM work-budget fault. Its native NPC scenario checks the ray sampled while a claim is active and the navigation pose published when the claim ends.

The Rust-only [assignment fallback fixture](../fixtures/behavior/script-assignment-client-fallback-v1.json) checks config group selection and flattening through authored client-only wrappers, including opaque client values and scalar defaults.

The Rust-only [room entity filter fixture](../fixtures/behavior/statescript-room-entity-filter-v1.json) checks affiliation, liveness, and tag presence for individual and spatial predicates. Component and room tests cover snapshot recovery and use of shared actor metadata.

The Rust-only [direct actor tag fixture](../fixtures/behavior/actor-direct-target-tags-v1.json) checks that a server predicate with a foreign selector requests tag facts without enabling actor rays. The native room regression covers authored tags, live grants and suppressions, missing actors, and tag facts captured before and after body replacement.

The Rust-only [observation fixture](../fixtures/behavior/script-observe-radius-v1.json) exercises the radius query in an authored state across VM frames and through state activation and abort.

Public synthetic fixtures must never contain game binaries, raw captures, signing keys, or private credentials.

For the proposed private, per-tick Python/Rust gameplay comparison and its evidence limits, see [Golden gameplay traces](GOLDEN_TRACE.md).

The Rust [Control round fixture](../fixtures/behavior/control-round-v1.json) covers the unlock clock, contest and ownership, stage settings, and the authored overtime fuse. The point registration case mounts placements out of order and checks the authored mode table before the acknowledged mode baseline. Removing a sender's submap tag makes the room reject the incomplete table. The score cases check all four authored publishers, variable scopes, fractional scores and overtime, and the final 100 percent value. Both playing teams get their own win ordering and spectators use the authored default ordering. Rotation clears the percentages and preserves the wins across a reliable retry and late join. The other prepared Control cases exercise six map variants and slow-motion release.

The prepared Control phase replay checks the original mode phase stack and its instance and shared values throughout the round. The locked point and open battle share phase 3. The continuing-round result uses phase 4 while the active HUD flag remains set. The match result uses phase 5. Both teams and late observers read the same phase from the reliable mode stream.

The [Control body phase fixture](../fixtures/behavior/control-body-phase-v1.json) checks the source, lifetime and parameter of the authored registration in the prepared Nepal room. Both teams and a body created during battle run the original server-capable receiver. The mode stream carries the corresponding registration at entry, during the point lock and battle, and withdraws it at the ordinary or final result.

The fixture also checks the round-ended registration at intermission and match completion. The mode reads the parameter from its startup assignment. Existing and newly spawned bodies bind the actual mode entity through the private listener. The next submap's setup withdraws the source and runs the receiver's absent branch. The mode stream carries the authored publisher across retry and observer entry at intermission, setup and match completion.

The same fixture checks the authored phase publisher and the active receiver's flag stack. The prepared room replays distinguish the battle and round-result sources, verify the phase change on the retried submap frame, and exercise the current setup and final results for late spectators.

The same fixture checks the mode's zero-based round number and its synchronized stack against the prepared client graph. The round-end wait increments the number before submap rotation. The replay checks the millisecond before the deadline, the resulting reliable delta and retry, and the current value for a late spectator. The six-map result case keeps the last played round number when the match ends.

The ownership case checks the instance and shared owner, the authored stack, and the effect action's team input in both directions. The normal mode stream acknowledges the point state before a live owner change, retries the same mode record after loss, and starts late spectators at the current owner. The six-map case checks that both round and match results withdraw the point's contribution.

The [alternate body fixture](../fixtures/behavior/alternate-body-mover-v1.json)
checks the prepared Practice Range room's movement capsule after the owner
acknowledges possession. A separate catalog test checks the tutorial body's
authored mover, a critical head ray, and a ray outside its model that would
intersect the generic mover capsule.

## Opt-in Soldier wire reader check

The Sprint HUD and rifle ammo/reload variable check reads Rust-produced prepared Soldier chunks with the Python client-reader model at the same pinned commit as `shared-behavior-contracts`. Supply a clean Python `main` checkout at `b28139d4fa230480c0cea147d369724f97569c30` explicitly; the scripts verify its contents before import and do not download it. These commands use isolated Python and do not require changes to CI:

```sh
# From an existing Python repository containing the pinned commit:
git -C /path/to/python-repository worktree add --detach \
  /path/to/pinned-python-checkout b28139d4fa230480c0cea147d369724f97569c30

# Invented frames only; no prepared runtime needed.
ORPHEUS_PYTHON_REFERENCE=/path/to/pinned-python-checkout \
  python3 -I -S -B -m unittest discover -s scripts/tests -p test_sprint_wire.py -v

# Separately prepared target-tagged client Practice Range runtime required.
python3 -I -S -B scripts/check_sprint_wire.py \
  --python-reference /path/to/pinned-python-checkout --runtime /path/to/runtime
```

Without `ORPHEUS_PYTHON_REFERENCE`, the reader-dependent synthetic tests are explicitly skipped; the standalone validator tests still run. A checkout at the wrong revision or with modified reference sources fails. The prepared check writes private chunks only to a fresh temporary directory, which it removes. It checks the direct owner `BodyStream` rather than queued transport, and does not establish original-client behavior or state-link coverage.

In the prepared schedule, the independent reader finds one parentless rifle graph `0x0254`. Variable `53` is an unbound integer: baseline 30, repeated 30 at tick 188, 29 at tick 189, 16 at tick 278, 30 at tick 347, and 20 at tick 634. Variable `51` is absent until unbound boolean `true` at tick 300, then `false` at tick 393. The check asserts every write and cumulative value across all chunks, including later firing and repeated values; these wire ticks need not coincide with the Rust projection transitions. The pinned `src/ow174/game/script/decode.py` reads full presence and delta mask/named variables in `_instance_vars`, decodes types and bindings in `read_value`/`read_var`, and persists values in `ClientBody.apply`; `graph.py` defines the graph sync-variable entries. In the prepared graph, `53` is an instance sync variable while `51` is read from the named list. A control flips a real encoded ammo payload bit and must fail specifically on `53 writes`; existing Sprint and framing controls remain in place. This is evidence for this owner stream and prepared runtime only, not transport, game behavior, or cross-OS acceptance.

### Synthetic two-instance state-link wire check

The retired legacy Python reader test (`test_state_link_wire.py`, removed in v4.0) was superseded by the native Rust unit test `synthetic_two_instance_registered_state_link_encodes_for_owner_and_observer`:

```sh
# Python reader synthetic frames and Rust-to-Python state-link chunks (no runtime pack needed):
ORPHEUS_PYTHON_REFERENCE=/path/to/pinned-python-checkout ORPHEUS_STATE_LINK_WIRE_RUST=1 \
  python3 -I -S -B -m unittest discover -s scripts/tests -p test_state_link_wire.py -v

# Without ORPHEUS_PYTHON_REFERENCE (or without ORPHEUS_STATE_LINK_WIRE_RUST=1 for Rust->Python), checks skip cleanly:
env -u ORPHEUS_PYTHON_REFERENCE \
  python3 -I -S -B -m unittest discover -s scripts/tests -p test_state_link_wire.py -v
```

The graphs (`0x0CE0` -> `0x0D03` model) and codec table are synthetic, so no runtime pack is required. Default CI runs only the Rust unit test (`synthetic_two_instance_registered_state_link_encodes_for_owner_and_observer`), while the Python and Rust-to-Python checks are opt-in and skipped without those environment variables. The `ClientCrash` (`0x7FF78AA8385A`) assertions reflect the pinned Python reader model, not a proven original-client crash; the original client was not run.

---

## Cross-Language CI (`shared-behavior-contracts`)

In [`.github/workflows/public-checks.yml`](../.github/workflows/public-checks.yml), the `shared-behavior-contracts` job checks the pinned Python reference against **`rust`'s own `fixtures/behavior/` files**. The Windows default workspace job runs the Rust consumers and checks their reported results. To run the consumers directly:

```powershell
# Python consumer side (run from a main checkout with ORPHEUS_BEHAVIOR_FIXTURES pointed at rust)
python -S -B -m unittest tests.public.test_behavior_contracts tests.public.test_world_query_contracts tests.public.test_profile_settings_contracts -v

# Rust consumer side
cargo test --locked -p orpheus-wire jam_framing::tests::shared_framing_contract_survives_every_fragmentation -- --exact
cargo test --locked -p orpheus --test world_queries
cargo test --locked -p orpheus --test profile_settings
```

### Standard Fixture Schema

| Field | Purpose |
| --- | --- |
| `schema_version` | Contract schema version (`1`) |
| `case_id` | Stable semantic case identifier |
| `target_build` | Client build (the client) |
| `source` | Pinned source commit and code paths establishing expected results |
| `evidence` | Evidence category (e.g. `synthetic-reference`) |
| `client_acceptance` | Live client status (`pending` or recorded session notes) |
| `input` | Explicit inputs (hex strings for byte slices) |
| `expected` | Expected output bytes, decoded frames, errors, or state snapshots |

---

## Contract Inventory

The [GM event publication contract](../fixtures/behavior/gm-event-publication-v1.json)
covers same-origin HTTP publishing, durable single-event storage, and the leading
Arcade slot for a published event. It also identifies the client celebration and
cards to check in encrypted login before publishing, after publishing, and after
a server restart. Original-client Arcade acceptance is tracked separately.

The [lobby subtitle config contract](../fixtures/behavior/lobby-subtitle-config-v1.json)
checks that the generated login config includes the supported build and the
subtitle visibility switch once each, as text values. The prepared runtime
test reads the derived template. The encrypted login regression checks delivery.

The [placed voice binding contract](../fixtures/behavior/placed-voice-binding-v1.json)
checks that the catalog selects a voice placement by mode and preserves its index,
position, voice set, graph and variable overrides. The prepared Paris Assault
regression checks the corresponding client fields and one speaker create in the
initial world. The [placed voice playback contract](../fixtures/behavior/placed-voice-playback-v1.json)
uses the prepared Paris Assault room to check assembly withdrawal, the authored
opening delay, a distant player's silence, and reliable replay of the same
speaker, stimulus, line and ordinal.

The local Rust fixtures for [scene placement pose](../fixtures/behavior/scene-placement-pose-v1.json),
[fixed scenery collision](../fixtures/behavior/fixed-scene-collision-v1.json),
[spawn-room AREA bindings](../fixtures/behavior/spawn-room-area-bindings-v1.json),
and [StateScript AREA membership](../fixtures/behavior/statescript-placement-area-v1.json)
exercise synthetic inputs in `orpheus-sim`. The placement AREA case checks
an oriented boundary, an outside point, a second box, and an unavailable
placement through the production VM and room host. Prepared client rooms
exercise the authored input catalog separately. Original-client results
remain pending.

The [placed actor radius contract](../fixtures/behavior/statescript-placed-radius-v1.json)
exercises a synthetic `TrackTargets` graph through the live room host.
It checks the target list and count on entry, exit and re-entry, with
sight enabled and disabled against the same wall. The VM can poll the capture
through the end of its frame. Earlier evaluations cannot read a future capture,
and the next frame preserves the previous result until it receives a new capture.
A client probe executes both original
route notification tracking states with the same two actors. The unfiltered
state includes both, and the state with an authored team mask selects the
matching actor. The prepared Paris test supplies a test graph and checks an
attacker at the authored spawn against the map's collision. The route
notification placement lifecycle and voice playback have separate acceptance
criteria.

The [profiled actor radius contract](../fixtures/behavior/statescript-profiled-radius-v1.json)
exercises the original omnidirectional `TrackTargets` field layout with a
test host. The VM evaluates the authored center and radius, forwards the
sight profile, and applies the entity masks and candidate condition. A
missing sample retains the prior list. An available empty sample clears it.
The same contract verifies that CASC derivation reads the static category
of each referenced server sight profile. Non-default flag rows remain
unavailable pending confirmation of the native bit order. The prepared
Escort and Hybrid regression checks both the authored cart masks and the
contact sweep category for a profile referenced by both queries. Those
catalog checks passed against a freshly derived client pack.

The [ray receiver contract](../fixtures/behavior/statescript-ray-receiver-v1.json)
checks that the graph catalog follows an entity's receiver component and
resolves both authored result fields for each sight profile. An empty
override supplies zero flags. A profile with no override uses the default
result. The prepared room regression checks the catalog against the authored
payload sight profile and three deployed entity definitions.

The [room sight contract](../fixtures/behavior/statescript-room-profiled-sight-v1.json)
runs an omnidirectional tracker through `RoomScriptWorld`. A neutral
placement uses the sampled actor positions, the authored static mask and the
external-source receiver result on living pets and deployables. The fixture
checks the spherical range, a breakable panel, a default dynamic blocker and an
explicit empty override. When a sample has already been captured, damage to
the panel or retirement of a receiver applies to the next sample. An
unavailable sample preserves the VM output. Playtest and live payload graph
mounting are pending.

The [breakable scenery contract](../fixtures/behavior/map-breakable-placement-v1.json)
uses different cache rows for the same map placement. It checks that weapon
hits clear the matching movement shape, that both ground probe paths fall
through to intact terrain, and that fracture bits preserve other zones even
across a byte boundary. The egress regression checks world channel 5, transport
failure, retry, acknowledgement and a new connection's current mask. A prepared
Paris Assault regression uses the same queries and projection for a retail fence.

The [ground support contract](../fixtures/behavior/ground-support-v1.json)
compares the centre ray and mesh edge sweep on one sloped face. It checks
stable standing, rejection of a raised surface and recovery from actual
capsule support. The prepared Practice Range regression pins the height,
normal and plane offset across 1,536 probe poses.

The [room layer support contract](../fixtures/behavior/room-layer-support-v1.json)
checks support from a pitched room layer over static terrain, category and
surface filtering, and agreement between the centre ray and an edge sweep
on the authored convex face. It also checks accumulated platform carry
through movement quantisation. The prepared Dorado room replay requires
both a centre rider and an edge rider to stay grounded within 3 mm of their
cart-local anchors for 240 frames as the cart moves more than 5 m.

The Rust [health-pack placement fixture](../fixtures/behavior/health-pack-placement-v1.json)
checks that mirrored identity, position and script bindings travel together
when placement order differs from mirror order. Duplicate placement IDs are
invalid. Prepared client rooms exercise contact and health settlement at the
selected placement in Practice Range and Hybrid. The direct Practice Range
loopback checks the placeable acknowledgement before its script baseline.
The [pickup fixture](../fixtures/behavior/health-pack-pickup-v1.json) drives
synthetic damage, Hack targeting and delivery loss against the prepared room.
The pending Playtest checks healing, active chase, authored remote actions,
recovery, retry of the original delta and a cooling pack's late-join baseline.

The [persistent room publication](../fixtures/behavior/statescript-room-publication-v1.json)
contract exercises `orpheus-statescript` with a synthetic source, a
changing directed set and a room-wide selector. It checks active
payload sampling, duplicate recipients, an empty recipient set and
state exit, including a directed state with subscriber notification.
Repeated writes of the same literal float bind a single room-publication
parameter. Conflicting literals and duplicate dynamic operands are rejected by
the publication shape check. The prepared Assault and Hybrid probe runs the
original setup publisher with its duplicate slot and checks the addressed point's
locked outline publication and withdrawal.

The [room subscription contract](../fixtures/behavior/statescript-room-subscription-v1.json)
covers competing sources, target changes, omitted parameters, and cleanup
on withdrawal or receiver exit. The [filtered subscription contract](../fixtures/behavior/statescript-filtered-room-subscription-v1.json)
checks receiver-local predicates on message parameters before provider
selection, fallback to the next eligible provider, and restoration of the
receiver's defaults. The prepared cart activation probe exercises the authored
publisher and receiver with both timed mode bindings.

The [sender-change subscription contract](../fixtures/behavior/statescript-room-subscription-sender-v1.json)
checks that a flagged receiver updates its bindings while preserving the active
branch across parameter and publisher-state changes by the same sender.
A different sender entity re-enters the branch, and withdrawal restores the
receiver's defaults. Route doors author this flag on their command subscription.

The prepared [spawn-room membership contract](../fixtures/behavior/spawn-room-membership-v1.json)
runs through five normal room preparations, real owned body health,
entry and departure, and reliable picker deltas. Control also checks
opposing bodies, late entry and withdrawal on submap rotation.

The [Control round contract](../fixtures/behavior/control-round-v1.json)
also supplies scores and owner changes for the authored HUD stack. The
prepared room checks whole-percent progress, the fixed goal, mode state on
entry, and the overtime value through retry and late join.

The same contract specifies current-point publication from the mode's
authored selection stack. Prepared-room coverage checks the instance inputs
and shared entity reference on first entry and after submap rotation, with
descriptor admission, reliable retry, and a late observer.

The Control stage HUD case checks the display names registered by the point
placements and the active mode stack that selects the current name. It also
checks the authored label and lock expressions across opening phases and
submap rotation, including a retried mode delta and a late spectator's baseline.

The Control phase case also checks the scoreboard publication nested in each
authored branch. It expects one active publisher through waiting, assembly,
setup, battle, and intermission, and withdrawal at match completion. Mode
retries and late viewers use the same publication lifecycle.

### 1. Cross-Language Contracts Executed in Hosted CI

| Fixture | Scope | Consumers |
| --- | --- | --- |
| `jam-framing-v1.json` | JAM stream cipher framing across all byte splits and 1-byte feeding | Python `test_behavior_contracts` + Rust `orpheus-wire` |
| `world-queries-v1.json` | Strict World query semantics (`origin`, `position`, foreign vars, missing vs. null vs. unavailable service) | Python `test_world_query_contracts` + Rust `--test world_queries` |
| `profile-settings-v1.json` | Settings packets (`22200`–`22204`), `+0x130` int32/int64 bounds, save/reload & `20802` wire output | Python `test_profile_settings_contracts` + Rust `--test profile_settings` |

### 2. Synced Python Reference Fixtures from `main`

Mirrored under `fixtures/behavior/` so `rust` maintains a strict superset of `main`:
- **Verified by Python CI in `shared-behavior-contracts`** (Rust consumers tracked in [#61](https://github.com/leafall903/ORPHEUS/issues/61)):
  - `seismic-slam-wave-v1.json` (shockwave reach sampling & candidate dedup)
  - `seismic-slam-placement-v1.json` (airborne selector states & MoveTo handoff)
  - `body-short-action-retry-v1.json` (short frame-action stamps, loss and ACK retirement, captured entity and instance variables after a later callout, and late observer admission)
  - `server-only-movement-v1.json` (channel-2 throttle mods & owner record tail window)
- **Runtime-backed Python fixtures** (verified on `main` via `tests/runtime/`):
  - `player-voice-v1.json`, `wheel-emote-presentation-v1.json`, `wheel-emote-weapon-v1.json`

### 3. Native C++, Room Policy & Preview Contracts

| Fixture | Scope & Consumer |
| --- | --- |
| `owner-first-command-anchor-v1.json` | First command admission with no body, a new initialized body, retransmissions and continuing input history. The native room regression uses the same fallback rule as the frozen Python command queue. |
| `gallery-preview-policy-v1.json` | C++ client relay NPC preview resource fallback & 64-node tree pruning (`python3 -B scripts/check_gallery_preview_policy.py`) |
| `room-isolation-v1.json` | Encrypted worker room fault/panic retirement while sibling rooms stay live (`encrypted_worker_satisfies_room_recovery_contract`) |
| `junkenstein-validation-v1.json` | Normal Cassidy validation overrides (`--junkenstein-validation`) & post-AI immunity damage routing |

### 4. StateScript VM, Combat & Junkenstein Contracts

The [custom encounter fixture](../fixtures/behavior/custom-encounter-start-v1.json)
pins the ordinary and Endless presets, a saved difficulty override, and the
two-defender ready roster. The prepared worker test exercises the authored
gate and encounter, both encrypted mode baselines, and the countdown
after both defenders select a hero.

`native-owner-move-to-v1.json` exercises an input-authored point destination and a networked grapple trace through the authored filter, launch hardpoint, hit flag, distance gate, and ternary destination into the player command path and capsule sweep, ending at ordinary StateScript finish/abort plugs. It does not validate the retail airborne landing selector or original-client behavior.

The Rust-only [room swap embedded owner fixture](../fixtures/behavior/room-swap-embedded-owner-v1.json) checks that `swap_player_body` updates the embedded `DeployableWorld` owner on transferred `RoomPet` and `RoomDeployable` entities alongside their room owner while rejecting stale generations, preserving unrelated owners, and retiring transferred entities on `retire_player_owner`. Wire re-attachment updates and original-client behavior are not verified by this contract.

`timed-position-state-v1.json` covers the `STU_1F5ED928` duration: normal completion runs the end plug once, and abort removes the old deadline before reactivation. The full-kit client regression checks phase-2 stop, line attachment removal from both projected views, an unchanged armed cooldown across a ground jump, and a fresh cast after expiry. This supersedes the earlier conclusion below that the graph exposes no stop path for the second pull: phase 2 ends through node 50's timer and node 92's stop action. Miss-side bone-relative retract and original-client acceptance are still open.

`native-owner-move-takeoff-v1.json` pins the takeoff rule for upward scripted pulls: once the drive's committed feet — checked after actor depenetration and without the standing step-down band that can reseat on the departure floor — leave walkable support, the pose launches instead of reseating, while support still reaching the feet from a standing-on actor (crown support) keeps the pose grounded. The lanes `owner_move_takeoff_keeps_the_first_two_swept_poses` and `owner_move_up_a_supported_slope_stays_standing` consume it, and the prepared full-kit lane `full_kit_falling_hook_then_resolved_miss_has_no_second_drive` shows a descending press that drives exactly once with the resolved miss leaving the same activation without a second drive. The companion VM pin `prepared_hook_unavailable_recast_does_not_reuse_a_hit` covers the trace side: the static trace's end plugs run when the World query is unavailable — invalidating the prior attachment (hit flag, attached entity, show flag) before the early finish without inventing a point — so a recast lands as a miss instead of reusing the stale hit, with the test world answering the `STU_40AC5AE4` body-angle queries by type. Original-client acceptance of the takeoff lane is still open.

`owner_static_trace_drives_the_authored_hit_gate`, `owner_static_trace_releases_on_scope_exit_and_recasts`, `owner_move_to_arrival_and_obstructions_use_the_production_pose`, `owner_move_to_gap_exit_cancels_before_next_pose_and_inherits_velocity`, `owner_move_to_retired_body_cannot_drive_replacement_generation`, and `owner_move_to_rejects_real_completion_after_scope_release` extend that headless command harness with the networked trace: it casts from the posed owner through the authored filter with the owner's mover collision category and launch hardpoint, gates the travel on the hit flag and authored minimum distance, releases the scope on button-up without touching physics, re-arms on a fresh press, and hands arrival, mid-sweep release, and retired-generation results to the owning activation only. Ten separately ignored prepared tests cover the authorized client data: the hook graph and the VERIFIED start-layout codec initialize and project with zero diagnostics (pinned under the strict reconstruction view, whose eight support-graph entries are enumerated with their sites and stay free of the hook graph); the full kit is measured on both sides of the reference component policy — strict reports the eight entries and stops the owner stream at the first commanded step, while the normal policy (the reference production default: typed-null natives, plain base lifecycle for unmodeled classes, and writerless remote states omitted from projection instead of serialized with an unverified payload) runs a sixty-frame commanded press window with no report at all; and the isolated-hook lane under the normal policy pins four real-data scenarios — the far hit runs trace→movement→terminal against the spliced wall, the near hit is blocked by the graph's own 2 m watcher into the authored physics explosion (the earlier guess that the trace's 2.5 m class parameter vetoes the launch is retracted; the parameter has no recoverable consumer in the current inputs), an out-of-range wall records the miss and leaves the owner in place, and the terminal retires the listener with the movement's own subgraph. Fresh press cycles while the button is held restart nothing (no authored hold button, no early-press window — the reference's stop latch), and after the terminal a fresh press inside the stop latch is refused (no authored hold button and no early-press window — the reference's latch), and once the button is released the running hook Ability cannot be stopped by presses at all: its authored stop operand (third of the start/hold/stop triple m_A5F1A77B/m_A368407D/m_8CBD15DA) is null; 110 of the pack's 111 abilities hold the stop operand null; the single exception (graph 0x0255 node 4) is a computed expression (constant 0, logical button 35, entity-scope var 7644) - authored-present, not evaluated here. No ability wires a stop input (m_stopAbility / m_3B7BED2E: 0 linked pack-wide) and no generic subgraph-terminal release exists in the reference (the base child_stopped hook is a no-op; only child-script states override it), so no kit in this build exposes a press-driven relaunch entry in the exported gameplay data - a statement about the extracted graphs, not proof about retail client behaviourpy`). Scripted-drive endings use the reference quantisation thresholds (STEP = 1/1024; graze keeps driving, a pose closing under half a step ends Blocked, a sub-step drive drops without an ending), with the wall fixture a solid box so a sustained press seats and terminals instead of tunnelling a bare plate. A ground jump on the retired listener is inert (no cooldown move, no trace re-begin — pinned). Retraction of the previous entry's cooldown line, measured clean: the crate arms the countdown at scope begin (begin -> restart: link + snapshot + tick, mirroring `on_begin`/`restart`), the kit's arrival write re-arms through that link (hook payload current 12.0 at 2095 ms, rate 1/s),  and the earlier zero readings sampled a support kit's zero-armed cell, not the hook's (her countdown stayed positive across the whole window). The fresh-press refusal rides the running-state gate with the still-positive countdown behind it (indistinguishable on this route, both gates refuse); a ground jump cannot re-arm the armed cell (payload byte-identical across the jump). The full lifecycle is pinned by the renumbered crate scenario `ability_cooldown_links_at_activation_and_rearms_on_written_value`. Driving the unspliced kit on the authored clock shows the first pull does run under the production policy: the Ability admits because the start/continue conditions (the instance-scoped stack variable 9570) read true from the graph's own init-armed Stack, the cooldown reads zero, the stack gate is absent — the earlier 'infrastructure gates even the first pull' reading was a batch-window artifact and is retracted. The earlier “missing box begin edge” reading is likewise retracted: the exported container elements carry only editor grouping fields (the member list feeds the reference exit_subgraph teardown and nothing else; no plug API exists on them), so the relaunch entry is the ability press path itself (whose start plug carries the relaunch chain's two begin edges, pinned data-level), and both her data flows have STUStatescriptStateDataFlowMapping providers as their only users, strict-only in the reference, so no flow answer feeds this path. The production lifecycle begin re-arms the listener as a fresh activation — entry evidence for the future box edge, explicitly not a substitute recast, since the movement activations stay untouched through it. The state-group boxes stay bare class tags because this build’s export carries no transition-plug edges for them (the launch does not need them here). The crate contracts in `script_init::tests::subgraph_boxes::*` run the same authored chain (Wait finish → box → trace → BooleanSwitch subgraph branches → MoveTo) with renumbered positions, state slots, variables, instances and container items: the extended schema (a container object with begin links) launches the trace and gates MoveTo on the hit flag, a tag-only box keeps the loud missing-node report without launching, and a state-group reference without a declared container appears in the dangling-link report. This does not validate the retail hook graph end to end, its reel and release policy, or its networked presentation.

The Windows default CI job requires these named contracts to pass in the full workspace run. The `main`-compatible subset moved to `tests/public/test_statescript_*.py` under [#61](https://github.com/leafall903/ORPHEUS/issues/61), retiring 19 standalone verifiers. The body-field and spatial-owner-absence Python helpers remain available for the pinned research revision.

- **Portable VM core (`-p orpheus-statescript`, `script_init::tests::*`):** `shared_unkeyed_array_contract`, `shared_corpse_retirement_contract`, `shared_contains_condition_contract`, `shared_voice_lifecycle_contract`, `shared_nested_destination_contract`, `shared_unbound_loadout_action_contract`, `shared_foreign_notification_contract`, `shared_spatial_owner_absence_contract`, `shared_ability_press_window_contract`, `shared_stack_admission_contract`.
- **Portable expressions & foreign reads (`-p orpheus-statescript`, `script_expr::tests::*`, `script_entity_state::tests::*`):** `shared_engine_setting_contract`, `shared_foreign_component_contract`, `shared_velocity_contract`, `shared_total_health_contract`, `shared_hostile_filter_contract`, `shared_combat_target_contract`, `shared_ally_filter_contract`, `shared_native_filter_tag_clauses`, `shared_body_field_contract`, `shared_body_angle_contract`, `shared_flashbang_filter_admission_contract`, `shared_absent_target_filter_contract`.
- **Host/Combat/Junkenstein integrations (`-p orpheus`, `script_init_host_tests::tests::*`, `script_enemy::tests::*`, `linked_aim::tests::*`, `game_bots::tests::*`, `script_player::tests::*`, `junkenstein_voice::tests::*`, `junkenstein_validation::tests::*`):** `shared_charge_contract`, `shared_flashbang_base_state_contract`, `shared_victory_view_route_contract`, `shared_boss_speech_contract`, `shared_captured_aim_numeric_contract`, `shared_captured_aim_lifecycle_contract`, `shared_retired_entity_contract`, `shared_self_damage_clock_contract`, `shared_flashbang_effect_dispatch_contract`, `shared_flashbang_entry_guard_contract`, `shared_flashbang_exclusion_guard_contract`, `shared_flashbang_targeted_message_contract`, `shared_flashbang_velocity_action_contract`, `shared_flashbang_horizontal_motion_contract`, `shared_deadeye_aim_ray_visibility_contract`, `shared_junkenstein_validation_contract`.

*(Note: when running the remaining helper verifier scripts under `scripts/check_*_contract.py` with `--python-reference`, they expect the pinned research revision `e1128509` where their fixtures originated.)*
